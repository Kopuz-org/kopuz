//! Live NDJSON event stream (`kopuzctl watch [--position]`) for status bars
//! such as Waybar, Polybar, Eww, and SketchyBar.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use api::{ApiError, ApiEvent, KopuzApi, LoopMode, PlayerState};
use futures_util::StreamExt as _;
use serde_json::{Value, json};

pub fn loop_mode_label(mode: LoopMode) -> &'static str {
    match mode {
        LoopMode::None => "off",
        LoopMode::Queue => "queue",
        LoopMode::Track => "track",
    }
}

/// Interpolate the current playback position from `state.position` using
/// `state.now_ms - anchor.at_ms` scaled by `state.rate()`.
pub fn interpolated_position_ms(state: &PlayerState) -> u64 {
    let Some(p) = state.position else {
        return 0;
    };
    let pos = if p.playing {
        let elapsed = state.now_ms.saturating_sub(p.at_ms) as f64 * f64::from(state.rate());
        p.ms.saturating_add(elapsed as u64)
    } else {
        p.ms
    };
    match state.track.as_ref().and_then(|t| t.duration_ms) {
        Some(dur) if dur > 0 => pos.min(dur),
        _ => pos,
    }
}

pub fn player_state_json(state: &PlayerState) -> Value {
    json!({
        "event": "player_state",
        "phase": format!("{:?}", state.phase).to_lowercase(),
        "volume_percent": (state.volume * 100.0).round(),
        "muted": state.muted,
        "speed": state.rate(),
        "shuffle": state.queue.shuffle,
        "repeat": loop_mode_label(state.queue.loop_mode),
        "queue_length": state.queue.length,
        "queue_index": state.queue.index,
        "position_ms": interpolated_position_ms(state),
        "duration_ms": state.track.as_ref().and_then(|t| t.duration_ms),
        "track": state.track.as_ref().map(|t| json!({
            "key": t.key,
            "title": t.title,
            "artist": t.artist,
            "album": t.album,
            "duration_ms": t.duration_ms,
        })),
        "output": state.output.as_ref().map(|o| json!({
            "name": o.name,
            "kind": format!("{:?}", o.kind).to_lowercase(),
            "system_default": o.system_default,
        })),
        "signal_path": state.signal_path.as_ref().map(|sp| json!({
            "bit_perfect": sp.bit_perfect,
            "source_codec": sp.source_codec,
            "source_sample_rate": sp.source_sample_rate,
            "source_bit_depth": sp.source_bit_depth,
            "output_sample_rate": sp.output_sample_rate,
            "output_bit_depth": sp.output_bit_depth,
            "output_mode": format!("{:?}", sp.output_mode).to_lowercase(),
        })),
    })
}

pub fn event_json(event: &ApiEvent, include_position: bool) -> Option<Value> {
    match event {
        ApiEvent::PlayerState(state) => Some(player_state_json(state)),
        ApiEvent::PlayerPosition {
            token,
            position_ms,
            playing,
            ..
        } if include_position => Some(json!({
            "event": "player_position",
            "token": token,
            "position_ms": position_ms,
            "playing": playing,
        })),
        ApiEvent::QueueChanged { rev, length, index } => Some(json!({
            "event": "queue_changed",
            "revision": rev,
            "queue_length": length,
            "queue_index": index,
        })),
        ApiEvent::LibraryInvalidated { table } => Some(json!({
            "event": "library_invalidated",
            "table": format!("{table:?}").to_lowercase(),
        })),
        ApiEvent::JobProgress(job) => Some(json!({
            "event": "job_progress",
            "id": job.id,
            "kind": format!("{:?}", job.kind).to_lowercase(),
            "phase": job.phase,
            "current": job.current,
            "total": job.total,
        })),
        ApiEvent::JobFinished {
            id,
            kind,
            ok,
            error,
            ..
        } => Some(json!({
            "event": "job_finished",
            "id": id,
            "kind": format!("{kind:?}").to_lowercase(),
            "ok": ok,
            "error": error.as_ref().map(|e| e.message.clone()),
        })),
        _ => None,
    }
}

fn write_line(out: &mut impl Write, value: &Value) -> io::Result<bool> {
    match writeln!(out, "{value}").and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(err) => Err(err),
    }
}

struct PositionTracker {
    token: Option<u64>,
    anchor_ms: u64,
    anchor_instant: Instant,
    playing: bool,
    speed: f32,
    duration_ms: Option<u64>,
}

impl PositionTracker {
    fn from_state(state: &PlayerState) -> Self {
        let token = match state.intent {
            api::Intent::Committed { token } => Some(token),
            _ => None,
        };
        Self {
            token,
            anchor_ms: interpolated_position_ms(state),
            anchor_instant: Instant::now(),
            playing: state.position.is_some_and(|p| p.playing),
            speed: state.rate(),
            duration_ms: state.track.as_ref().and_then(|t| t.duration_ms),
        }
    }

    fn update_state(&mut self, state: &PlayerState) {
        self.token = match state.intent {
            api::Intent::Committed { token } => Some(token),
            _ => None,
        };
        self.anchor_ms = interpolated_position_ms(state);
        self.anchor_instant = Instant::now();
        self.playing = state.position.is_some_and(|p| p.playing);
        self.speed = state.rate();
        self.duration_ms = state.track.as_ref().and_then(|t| t.duration_ms);
    }

    fn update_position(&mut self, token: u64, position_ms: u64, playing: bool) {
        self.token = Some(token);
        self.anchor_ms = position_ms;
        self.anchor_instant = Instant::now();
        self.playing = playing;
    }

    fn current_ms(&self) -> u64 {
        if !self.playing {
            return self.anchor_ms;
        }
        let elapsed = (self.anchor_instant.elapsed().as_millis() as f64) * f64::from(self.speed);
        let pos = self.anchor_ms.saturating_add(elapsed as u64);
        match self.duration_ms {
            Some(dur) if dur > 0 => pos.min(dur),
            _ => pos,
        }
    }
}

/// Answers within `limit`, or an error; the event stream has no such limit.
async fn within<T>(
    limit: Duration,
    call: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, ApiError> {
    tokio::time::timeout(limit, call)
        .await
        .map_err(|_| ApiError::new(api::ErrorCode::DaemonGone, "daemon request timed out"))?
}

fn daemon_gone() -> ApiError {
    ApiError::new(
        api::ErrorCode::DaemonGone,
        "the daemon stopped or restarted; run watch again to follow it",
    )
}

/// Whether an uptime of `now_secs`, `elapsed` after one of `then_secs`, belongs to a newer daemon.
fn restarted(then_secs: u64, elapsed: Duration, now_secs: u64) -> bool {
    // Both uptimes are rounded down, so the same daemon can read a second short.
    now_secs + 1 < then_secs + elapsed.as_secs()
}

/// Whether nothing reads `out` any more, which a write would only notice at the next event.
#[cfg(unix)]
fn reader_gone(out: impl std::os::fd::AsFd) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut fds = [PollFd::new(&out, PollFlags::empty())];
    poll(&mut fds, Some(&Timespec::default())).is_ok()
        && fds[0].revents().intersects(PollFlags::ERR | PollFlags::HUP)
}

#[cfg(unix)]
pub fn stdout_closed() -> bool {
    reader_gone(io::stdout())
}

#[cfg(not(unix))]
pub fn stdout_closed() -> bool {
    false
}

/// Write events to `out` until the daemon goes or `closed` says nobody reads them; `limit` bounds each request.
pub async fn run_watch(
    api: &dyn KopuzApi,
    include_position: bool,
    limit: Duration,
    mut out: impl Write,
    closed: impl Fn() -> bool,
) -> Result<(), ApiError> {
    let uptime_secs = match within(limit, api.handshake()).await? {
        api::Handshake::Ready(status) => status.uptime_secs,
        api::Handshake::Mismatched { daemon, client } => {
            return Err(ApiError::unsupported(format!(
                "protocol mismatch: daemon {daemon}, client {client}; install matching Kopuz versions"
            )));
        }
    };
    let attached = Instant::now();

    let initial = within(limit, api.player_state()).await?;
    let mut tracker = PositionTracker::from_state(&initial);
    if !write_line(&mut out, &player_state_json(&initial))
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        return Ok(());
    }

    let mut stream = api.events();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Consume the immediate first tick so we wait 1s after the initial snapshot.
    tick.tick().await;
    let mut saw_initial_resync = false;

    loop {
        tokio::select! {
            maybe_event = stream.next() => {
                let Some(event) = maybe_event else {
                    return Err(daemon_gone());
                };
                match &event {
                    ApiEvent::Resync => {
                        if !saw_initial_resync {
                            saw_initial_resync = true;
                            continue;
                        }
                        // One that restarted quickly has already taken the stream back.
                        let fresh = within(limit, async {
                            match api.handshake().await? {
                                api::Handshake::Ready(status)
                                    if !restarted(
                                        uptime_secs,
                                        attached.elapsed(),
                                        status.uptime_secs,
                                    ) =>
                                {
                                    api.player_state().await
                                }
                                _ => Err(daemon_gone()),
                            }
                        })
                        .await
                        .map_err(|error| match error.code {
                            api::ErrorCode::DaemonGone => daemon_gone(),
                            _ => error,
                        })?;
                        tracker.update_state(&fresh);
                        let keep = write_line(&mut out, &player_state_json(&fresh))
                            .map_err(|e| ApiError::internal(e.to_string()))?;
                        if !keep {
                            break;
                        }
                        continue;
                    }
                    ApiEvent::PlayerState(state) => tracker.update_state(state),
                    ApiEvent::PlayerPosition { token, position_ms, playing, .. } => {
                        tracker.update_position(*token, *position_ms, *playing);
                    }
                    _ => {}
                }
                if let Some(payload) = event_json(&event, include_position) {
                    let keep = write_line(&mut out, &payload)
                        .map_err(|e| ApiError::internal(e.to_string()))?;
                    if !keep {
                        break;
                    }
                }
            }
            _ = tick.tick() => {
                if closed() {
                    break;
                }
                if !include_position || !tracker.playing {
                    continue;
                }
                let payload = json!({
                    "event": "player_position",
                    "token": tracker.token,
                    "position_ms": tracker.current_ms(),
                    "duration_ms": tracker.duration_ms,
                    "playing": true,
                });
                let keep = write_line(&mut out, &payload)
                    .map_err(|e| ApiError::internal(e.to_string()))?;
                if !keep {
                    break;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_closed_pipe_shows_without_a_write() {
        let (reader, writer) = io::pipe().expect("pipe");
        assert!(!reader_gone(&writer));
        drop(reader);
        assert!(reader_gone(&writer));
    }

    #[test]
    fn a_shorter_uptime_than_expected_is_another_daemon() {
        let elapsed = Duration::from_millis(10_900);
        assert!(!restarted(5, elapsed, 15));
        assert!(!restarted(5, elapsed, 14));
        assert!(restarted(5, elapsed, 0));
        assert!(!restarted(0, Duration::ZERO, 0));
    }

    #[tokio::test]
    async fn a_silent_daemon_is_given_up_on() {
        let silent = std::future::pending::<Result<(), ApiError>>();
        let error = within(Duration::from_millis(10), silent)
            .await
            .expect_err("timeout");
        assert_eq!(error.message, "daemon request timed out");
    }
}
