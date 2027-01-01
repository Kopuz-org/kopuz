//! SponsorBlock follows the audible track, including while its successor preloads.
use super::*;
use api::SponsorSegment;
use futures_util::future::BoxFuture;

/// Floor for wake scheduling so normal tracking stays crisp without spinning.
const MIN_WAKE_MS: u64 = 25;
/// Initial and maximum backoff when playback position lags behind `start_ms`.
const LAG_BACKOFF_MIN_MS: u64 = 100;
const LAG_BACKOFF_MAX_MS: u64 = 500;

#[derive(Default)]
pub(super) struct Sponsors {
    token: u64,
    lookup: Option<BoxFuture<'static, Result<Vec<SponsorSegment>, ApiError>>>,
    segments: Vec<SponsorSegment>,
    duration_ms: u64,
    wake: Option<tokio::time::Instant>,
    /// Position where a scheduled wake fired before reaching `start_ms` (e.g. AirPlay
    /// latency); backs off until position advances so we don't spin at 100 Hz.
    lag_ms: Option<u64>,
    lag_backoff_ms: u64,
}

fn merge_segments(mut segments: Vec<SponsorSegment>, duration_ms: u64) -> Vec<SponsorSegment> {
    let max_end = duration_ms.saturating_add(500);
    segments.retain(|s| s.end_ms > s.start_ms && s.end_ms <= max_end);
    segments.sort_unstable_by_key(|s| (s.start_ms, s.end_ms));
    let mut merged: Vec<SponsorSegment> = Vec::with_capacity(segments.len());
    for seg in segments {
        if let Some(last) = merged.last_mut()
            && seg.start_ms <= last.end_ms
        {
            last.end_ms = last.end_ms.max(seg.end_ms);
        } else {
            merged.push(seg);
        }
    }
    merged
}

impl Sponsors {
    pub(super) fn is_active(&self) -> bool {
        self.lookup.is_some() || self.wake.is_some()
    }

    pub(super) fn follow(&mut self, session: &Session) {
        let token = if session.settings.playback.skip_sponsors
            && session.external.is_none()
            && !session.offline.offline_mode()
            && (!session.intent.is_loading() || session.pending_transition.is_some())
        {
            session.visible_token()
        } else {
            0
        };
        if token != self.token {
            // Dropping the future cancels a stale lookup, including on opt-out.
            *self = Self {
                token,
                ..Self::default()
            };
            if token != 0
                && let Some(track) = session.model.current_track()
                && track.id.service() == Some(config::MusicService::YtMusic)
                && track.duration != 0
                && track.duration != u64::MAX
            {
                self.duration_ms = track.duration.saturating_mul(1000);
                let id = track.id.key().into_owned();
                self.lookup = Some(Box::pin(async move {
                    crate::sponsorblock::lookup_video(&id).await
                }));
            }
        }
        self.wake = None;
        if session.phase == ApiPhase::Playing
            && session.stalled != Some(self.token)
            && session.player.is_seekable()
            && !self.segments.is_empty()
            && session.player.session_token() == self.token
        {
            let ms = session.displayed_position().as_millis() as u64;
            if self.lag_ms.is_some_and(|lag| lag != ms) {
                self.lag_ms = None;
                self.lag_backoff_ms = 0;
            }
            self.wake = self
                .next_wake_delay(ms, session.speed)
                .map(|delay| tokio::time::Instant::now() + Duration::from_millis(delay));
        }
    }

    fn next_wake_delay(&self, ms: u64, speed: f32) -> Option<u64> {
        let seg = self.segments.iter().find(|s| {
            s.end_ms > ms.saturating_add(150) && s.end_ms <= self.duration_ms.saturating_add(500)
        })?;
        let raw_delay = (seg.start_ms.saturating_sub(ms) as f64 / f64::from(speed.max(0.5))) as u64;
        let floor = if self.lag_ms == Some(ms) {
            self.lag_backoff_ms.max(LAG_BACKOFF_MIN_MS)
        } else {
            MIN_WAKE_MS
        };
        Some(raw_delay.max(floor))
    }

    pub(super) async fn ready(&mut self) {
        if let Some(lookup) = &mut self.lookup {
            match lookup.await {
                Ok(segments) => self.segments = merge_segments(segments, self.duration_ms),
                Err(error) => tracing::debug!(%error, "SponsorBlock lookup failed"),
            }
            self.lookup = None;
        } else if let Some(wake) = self.wake {
            tokio::time::sleep_until(wake).await;
        } else {
            std::future::pending().await
        }
    }

    pub(super) fn skip(&mut self, session: &mut Session, state_tx: &watch::Sender<PlayerState>) {
        if session.player.session_token() != self.token
            || session.offline.offline_mode()
            || !session.player.is_seekable()
        {
            return;
        }
        let position_ms = session.displayed_position().as_millis() as u64;
        if let Some(end_ms) = self.take_target(position_ms) {
            self.lag_ms = None;
            self.lag_backoff_ms = 0;
            // The engine can switch tracks between reading the position and applying the seek.
            session.revert_transition();
            session
                .player
                .seek_for_session(Duration::from_millis(end_ms), self.token);
            session.armed_transition = None;
            session.publish_position_anchor(
                state_tx,
                Some(self.token),
                Some(Duration::from_millis(end_ms)),
                true,
            );
        } else if !self.segments.is_empty() {
            self.record_lag(position_ms);
        }
    }

    fn record_lag(&mut self, position_ms: u64) {
        self.lag_ms = Some(position_ms);
        self.lag_backoff_ms = if self.lag_backoff_ms == 0 {
            LAG_BACKOFF_MIN_MS
        } else {
            self.lag_backoff_ms
                .saturating_mul(2)
                .min(LAG_BACKOFF_MAX_MS)
        };
    }

    fn take_target(&mut self, ms: u64) -> Option<u64> {
        let max_end = self.duration_ms.saturating_add(500);
        let i = self.segments.iter().position(|s| {
            s.start_ms <= ms && ms.saturating_add(150) < s.end_ms && s.end_ms <= max_end
        })?;
        let removed = self.segments.remove(i);
        let mut start_ms = removed.start_ms;
        let mut end_ms = removed.end_ms;
        while let Some(j) = self
            .segments
            .iter()
            .position(|s| s.start_ms <= end_ms && s.end_ms >= start_ms && s.end_ms <= max_end)
        {
            let seg = self.segments.remove(j);
            start_ms = start_ms.min(seg.start_ms);
            end_ms = end_ms.max(seg.end_ms);
        }
        Some(end_ms.min(self.duration_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sponsor_lookup_survives_other_session_events() {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut sponsors = Sponsors {
            duration_ms: 10_000,
            lookup: Some(Box::pin(async move { Ok(rx.await.unwrap()) })),
            ..Default::default()
        };
        assert!(sponsors.is_active());
        assert!(futures_util::poll!(Box::pin(sponsors.ready())).is_pending());
        tx.send(vec![SponsorSegment {
            start_ms: 0,
            end_ms: 1500,
        }])
        .unwrap();
        sponsors.ready().await;
        assert_eq!(sponsors.take_target(50), Some(1500));
    }

    #[test]
    fn sponsor_skip_is_bounded_and_only_fires_once() {
        let mut sponsors = Sponsors {
            duration_ms: 20_000,
            segments: vec![
                SponsorSegment {
                    start_ms: 5_000,
                    end_ms: 8_000,
                },
                SponsorSegment {
                    start_ms: 9_000,
                    end_ms: 21_000,
                },
                SponsorSegment {
                    start_ms: 19_000,
                    end_ms: 20_350,
                },
            ],
            ..Default::default()
        };
        assert_eq!(sponsors.take_target(4999), None);
        assert_eq!(sponsors.take_target(7900), None);
        assert_eq!(sponsors.take_target(5000), Some(8000));
        assert_eq!(sponsors.take_target(6000), None);
        assert_eq!(sponsors.take_target(9000), None);
        assert_eq!(sponsors.take_target(19_000), Some(20_000));
    }

    #[test]
    fn overlapping_segments_merge_into_a_single_skip() {
        let merged = merge_segments(
            vec![
                SponsorSegment {
                    start_ms: 11_000,
                    end_ms: 25_000,
                },
                SponsorSegment {
                    start_ms: 10_000,
                    end_ms: 12_000,
                },
                SponsorSegment {
                    start_ms: 25_000,
                    end_ms: 27_000,
                },
                SponsorSegment {
                    start_ms: 26_000,
                    end_ms: 90_000,
                },
                SponsorSegment {
                    start_ms: 40_000,
                    end_ms: 45_000,
                },
            ],
            60_000,
        );
        assert_eq!(
            merged,
            vec![
                SponsorSegment {
                    start_ms: 10_000,
                    end_ms: 27_000,
                },
                SponsorSegment {
                    start_ms: 40_000,
                    end_ms: 45_000,
                },
            ]
        );
        let mut sponsors = Sponsors {
            duration_ms: 60_000,
            segments: merged,
            ..Default::default()
        };
        assert_eq!(sponsors.take_target(10_000), Some(27_000));
        assert_eq!(sponsors.take_target(12_000), None);
        assert_eq!(sponsors.take_target(40_000), Some(45_000));
    }

    #[test]
    fn lagging_position_backs_off_instead_of_spinning() {
        let mut sponsors = Sponsors {
            duration_ms: 60_000,
            segments: vec![SponsorSegment {
                start_ms: 10_000,
                end_ms: 15_000,
            }],
            ..Default::default()
        };
        assert_eq!(sponsors.next_wake_delay(9_990, 1.0), Some(MIN_WAKE_MS));
        sponsors.record_lag(9_990);
        assert_eq!(
            sponsors.next_wake_delay(9_990, 1.0),
            Some(LAG_BACKOFF_MIN_MS)
        );
        sponsors.record_lag(9_990);
        assert_eq!(sponsors.next_wake_delay(9_990, 1.0), Some(200));
        sponsors.record_lag(9_990);
        assert_eq!(sponsors.next_wake_delay(9_990, 1.0), Some(400));
        sponsors.record_lag(9_990);
        assert_eq!(
            sponsors.next_wake_delay(9_990, 1.0),
            Some(LAG_BACKOFF_MAX_MS)
        );
    }
}
