use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use reader::Track;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

const ADDRESS: &str = "127.0.0.1:9090";
const SETUP: &str = "Could not start Soloist. Check your Soloist API key or choose browser playback in Spotify settings.";
const PAIR: &str = "Soloist is not paired. Open Spotify and select Kopuz in the device picker.";
const EXPIRED: &str = "Spotify Soloist expired. Install the latest version.";
/// How Soloist exits once its build is 90 days old.
const EXPIRED_CODE: i32 = 10;
/// How long after a track ends another one starting is Spotify's autoplay, not someone's choice.
const AUTOPLAY_GUARD: Duration = Duration::from_secs(10);
/// How early Spotify may move on to a track of its own, the longest crossfade it offers.
const CROSSFADE_LIMIT: Duration = Duration::from_secs(12);
const CLOSED: &str = "Lost the connection to Spotify Soloist. Try playing again.";

type Socket = WebSocketStream<TcpStream>;

#[derive(Clone)]
pub struct Soloist {
    commands: mpsc::Sender<Value>,
    picks: Picks,
}

/// What Spotify would play once kopuz's track ends, in its order.
type Picks = Arc<Mutex<Vec<Track>>>;

pub struct Updates {
    socket: Socket,
    commands: mpsc::Receiver<Value>,
    playback: Option<Playback>,
    /// The track that just ended, and when. Spotify follows it with one of its own choosing.
    ended: Option<(String, Instant)>,
    /// A track has ended here, so one that plays unasked was picked in Spotify and is worth showing.
    finished: bool,
    picks: Picks,
    pub paired: bool,
}

#[derive(Default)]
struct Playback {
    requested: Option<(String, Instant)>,
    current: Option<Track>,
    end: Option<Instant>,
}

pub struct Update {
    pub track: Track,
    pub position_ms: u64,
    pub playing: bool,
    pub completed: bool,
}

#[derive(Default)]
pub struct Launcher {
    child: Option<([u8; 32], Child)>,
}

fn profile(source: &str) -> std::path::PathBuf {
    db::config_dir()
        .join("soloist")
        .join(hex::encode(Sha256::digest(source.as_bytes())))
}

pub async fn delete_profile(source: &str) -> std::io::Result<()> {
    match tokio::fs::remove_dir_all(profile(source)).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// The Connect device the Soloist kopuz runs for `source` appears as, once it has run.
pub async fn device_id(source: &str) -> Option<String> {
    let id = tokio::fs::read_to_string(profile(source).join(".device_id"))
        .await
        .ok()?;
    Some(id.trim().to_owned()).filter(|id| !id.is_empty())
}

impl Launcher {
    /// Stop the Soloist kopuz started. One left running holds its profile, and the next cannot start.
    pub async fn stop(&mut self) {
        if let Some((_, mut child)) = self.child.take() {
            let _ = child.kill().await;
        }
    }

    pub async fn connect(
        &mut self,
        source: &str,
        key: Option<String>,
    ) -> Result<Option<(Soloist, Updates)>, &'static str> {
        if cfg!(target_os = "android") {
            return Err("Select a Spotify Connect device for playback on Android.");
        }
        let key = key.or_else(|| std::env::var("SOLOIST_API_KEY").ok());
        let limit = Duration::from_secs(75);
        match timeout(limit, self.open(source, key.as_deref(), false))
            .await
            .map_err(|_| SETUP)?
        {
            Err(EXPIRED) => timeout(limit, self.open(source, key.as_deref(), true))
                .await
                .map_err(|_| SETUP)?,
            result => result,
        }
    }

    async fn open(
        &mut self,
        source: &str,
        key: Option<&str>,
        replace_expired: bool,
    ) -> Result<Option<(Soloist, Updates)>, &'static str> {
        let Some(key) = key.map(str::trim).filter(|s| !s.is_empty()) else {
            self.child = None;
            return match TcpStream::connect(ADDRESS).await {
                Ok(stream) => handshake(stream).await.map(Some),
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => Ok(None),
                Err(_) => Err(SETUP),
            };
        };
        let id = Sha256::digest(source.as_bytes());
        let data = profile(source);
        let identity: [u8; 32] = Sha256::new()
            .chain_update(id)
            .chain_update(key)
            .finalize()
            .into();
        if let Some((running, child)) = &mut self.child
            && (*running != identity || child.try_wait().map_err(|_| SETUP)?.is_some())
        {
            let _ = child.kill().await;
            self.child = None;
        }
        let mut spawned = None;
        if self.child.is_none() {
            tokio::fs::create_dir_all(&data).await.map_err(|_| SETUP)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    tokio::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).await;
            }
            let executable = super::install::executable(replace_expired).await?;
            let mut setup = Command::new(&executable)
                .args(["setup-api-key", "--data-dir"])
                .arg(&data)
                .env_remove("SOLOIST_API_KEY")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|_| SETUP)?;
            let mut input = setup.stdin.take().ok_or(SETUP)?;
            let written = input.write_all(format!("{key}\n").as_bytes()).await;
            drop(input);
            let status = setup.wait().await.map_err(|_| SETUP)?;
            if status.code() == Some(EXPIRED_CODE) {
                // It may have quit before it read the key.
                return Err(EXPIRED);
            }
            written.map_err(|_| SETUP)?;
            if !status.success() {
                return Err(
                    "Soloist did not accept your API key. Check the key and update Soloist if needed.",
                );
            }
            let _ = tokio::fs::remove_file(data.join("ws.port")).await;
            let child = Command::new(executable)
                .args([
                    "--device-name",
                    "Kopuz",
                    "--cache-size",
                    "512",
                    "--ws",
                    "127.0.0.1:0",
                    "--data-dir",
                ])
                .arg(&data)
                .env_remove("SOLOIST_API_KEY")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|_| SETUP)?;
            spawned = Some((identity, child));
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let result = loop {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break Err(SETUP);
            };
            let child = if let Some((_, child)) = spawned.as_mut() {
                child
            } else if let Some((_, child)) = self.child.as_mut() {
                child
            } else {
                break Err(SETUP);
            };
            match child.try_wait() {
                Err(_) => break Err(SETUP),
                Ok(Some(status)) => {
                    break Err(if status.code() == Some(EXPIRED_CODE) {
                        EXPIRED
                    } else {
                        "Spotify Soloist could not start. Check your Soloist API key and installation."
                    });
                }
                Ok(None) => {}
            }
            if let Ok(port) = tokio::fs::read_to_string(data.join("ws.port")).await
                && let Ok(port) = port.trim().parse::<u16>()
                && let Ok(Ok(stream)) =
                    timeout(remaining, TcpStream::connect(("127.0.0.1", port))).await
            {
                let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                    break Err(SETUP);
                };
                break timeout(remaining, handshake(stream))
                    .await
                    .map_err(|_| SETUP)?
                    .map(Some);
            }
            sleep(Duration::from_millis(100).min(remaining)).await;
        };
        match result {
            Ok(connected) => {
                if let Some(started) = spawned {
                    self.child = Some(started);
                }
                Ok(connected)
            }
            Err(error) => {
                if let Some((_, mut child)) = spawned.or_else(|| self.child.take()) {
                    let _ = child.kill().await;
                }
                Err(error)
            }
        }
    }
}

async fn handshake(stream: TcpStream) -> Result<(Soloist, Updates), &'static str> {
    let address = stream.peer_addr().map_err(|_| SETUP)?;
    let (mut socket, _) = tokio_tungstenite::client_async(format!("ws://{address}/"), stream)
        .await
        .map_err(|_| SETUP)?;
    let hello = receive(socket.next().await)?.ok_or(SETUP)?;
    if hello["type"] != "auth_state" {
        return Err(SETUP);
    }
    let paired = hello["logged_in"].as_bool().ok_or(SETUP)?;
    let (tx, commands) = mpsc::channel(32);
    let picks = Picks::default();
    Ok((
        Soloist {
            commands: tx,
            picks: picks.clone(),
        },
        Updates {
            socket,
            commands,
            playback: None,
            ended: None,
            finished: false,
            picks,
            paired,
        },
    ))
}

fn receive(
    frame: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Result<Option<Value>, &'static str> {
    match frame {
        Some(Ok(Message::Text(text))) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|_| "Invalid response from Spotify Soloist."),
        ended @ (Some(Ok(Message::Close(_))) | Some(Err(_)) | None) => {
            tracing::warn!(?ended, "Soloist connection ended");
            Err(CLOSED)
        }
        _ => Ok(None),
    }
}

impl Soloist {
    async fn send(&self, command: Value) -> Result<(), &'static str> {
        self.commands.send(command).await.map_err(|_| CLOSED)
    }

    pub async fn play(&self, uri: &str) -> Result<(), &'static str> {
        self.send(json!({"command":"play","uri":uri})).await
    }

    pub fn picks(&self) -> Vec<Track> {
        match self.picks.lock() {
            Ok(picks) => picks.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub async fn activate(&self) -> Result<(), &'static str> {
        self.send(json!({"command":"activate"})).await
    }

    pub async fn resume(&self) -> Result<(), &'static str> {
        self.send(json!({"command":"play"})).await
    }

    pub async fn pause(&self) -> Result<(), &'static str> {
        self.send(json!({"command":"pause"})).await
    }

    pub async fn seek(&self, ms: u64) -> Result<(), &'static str> {
        self.send(json!({"command":"seek","position_ms":ms})).await
    }

    pub async fn set_volume(&self, volume: f32) -> Result<(), &'static str> {
        let percent = (volume.clamp(0., 1.) * 100.).round() as u8;
        self.send(json!({"command":"set_volume","volume":percent}))
            .await
    }
}

impl Updates {
    async fn send_frame(socket: &mut Socket, mut command: Value) -> Result<(), &'static str> {
        command["type"] = json!("command");
        timeout(
            Duration::from_secs(5),
            socket.send(Message::text(command.to_string())),
        )
        .await
        .map_err(|_| CLOSED)?
        .map_err(|_| CLOSED)
    }

    async fn send(&mut self, command: Value) -> Result<(), &'static str> {
        Self::send_frame(&mut self.socket, command).await
    }

    pub async fn wait_for_pairing(&mut self) -> Result<bool, &'static str> {
        let deadline = sleep(Duration::from_secs(180));
        tokio::pin!(deadline);
        let mut selected = None;
        let mut pending = None;
        let mut volume = None;
        while !self.paired {
            tokio::select! {
                biased;
                _ = &mut deadline => return Err(PAIR),
                command = self.commands.recv() => {
                    let Some(command) = command else { return Ok(false); };
                    match command["command"].as_str() {
                        Some("set_volume") => volume = Some(command),
                        Some("play") => {
                            if command["uri"].is_string() {
                                selected = Some(command.clone());
                                pending = Some(command);
                            } else {
                                pending = selected.clone().or(Some(command));
                            }
                        }
                        Some("activate") => pending = Some(command),
                        Some("pause") => pending = None,
                        _ => {}
                    }
                }
                frame = self.socket.next() => {
                    if let Some(event) = receive(frame)? {
                        match event["type"].as_str() {
                            Some("auth_state") if event["logged_in"] == true => self.paired = true,
                            Some("error") => return Err(PAIR),
                            _ => {}
                        }
                    }
                }
            }
        }
        loop {
            match self.commands.try_recv() {
                Ok(command) => match command["command"].as_str() {
                    Some("set_volume") => volume = Some(command),
                    Some("play") => {
                        if command["uri"].is_string() {
                            selected = Some(command.clone());
                            pending = Some(command);
                        } else {
                            pending = selected.clone().or(Some(command));
                        }
                    }
                    Some("activate") => pending = Some(command),
                    Some("pause") => pending = None,
                    _ => {}
                },
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => return Ok(false),
            }
        }
        while let Some(command) = volume.take() {
            let mut send = std::pin::pin!(Self::send_frame(&mut self.socket, command));
            loop {
                tokio::select! {
                    biased;
                    next = self.commands.recv() => {
                        let Some(command) = next else { return Ok(false); };
                        match command["command"].as_str() {
                            Some("set_volume") => volume = Some(command),
                            Some("play") => {
                                if command["uri"].is_string() {
                                    selected = Some(command.clone());
                                    pending = Some(command);
                                } else {
                                    pending = selected.clone().or(Some(command));
                                }
                            }
                            Some("activate") => pending = Some(command),
                            Some("pause") => pending = None,
                            _ => {}
                        }
                    }
                    result = &mut send => {
                        result?;
                        break;
                    }
                }
            }
        }
        if self.commands.is_closed() {
            return Ok(false);
        }
        if let Some(command) = pending {
            self.dispatch(command).await?;
        }
        Ok(true)
    }

    fn set_picks(&self, tracks: Vec<Track>) {
        match self.picks.lock() {
            Ok(mut picks) => *picks = tracks,
            Err(poisoned) => *poisoned.into_inner() = tracks,
        }
    }

    /// The pick Spotify already moved on to has left its queue, so it goes back in front.
    fn restore_first_pick(&self, event: &Value, ended: &Track) {
        let Some(first) = parse_entry(&event["item"]).filter(|track| track.id != ended.id) else {
            return;
        };
        match self.picks.lock() {
            Ok(mut picks) => picks.insert(0, first),
            Err(poisoned) => poisoned.into_inner().insert(0, first),
        }
    }

    async fn dispatch(&mut self, command: Value) -> Result<(), &'static str> {
        if command["command"] == "activate" || command["command"] == "play" {
            self.ended = None;
        }
        if let Some(uri) = command["uri"].as_str() {
            self.set_picks(Vec::new());
            self.playback = Some(Playback {
                requested: Some((uri.to_string(), Instant::now())),
                ..Default::default()
            });
        } else if command["command"] == "activate" || command["command"] == "play" {
            self.playback.get_or_insert_default();
        }
        self.send(command).await
    }

    /// The queue is kopuz's, so what Spotify plays after its track is paused, however it announces it.
    async fn stop_autoplay(&mut self, event: &Value) -> Result<(), &'static str> {
        let Some((ended, at)) = &self.ended else {
            return Ok(());
        };
        if at.elapsed() > AUTOPLAY_GUARD {
            self.ended = None;
            return Ok(());
        }
        // Idle means Spotify has nothing of its own to follow with.
        if event["status"] == "idle" || event["is_active"] == false {
            self.ended = None;
            return Ok(());
        }
        if event["item"]["uri"] == ended.as_str() {
            return Ok(());
        }
        match event["status"].as_str() {
            Some("playing" | "buffering") => self.send(json!({"command":"pause"})).await,
            Some("paused") => {
                self.ended = None;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub async fn next(&mut self) -> Result<Option<Update>, &'static str> {
        loop {
            tokio::select! {
                command = self.commands.recv() => {
                    let Some(command) = command else { return Ok(None) };
                    self.dispatch(command).await?;
                }
                frame = self.socket.next() => {
                    let Some(event) = receive(frame)? else { continue };
                    match event["type"].as_str() {
                        Some("auth_state") if event["logged_in"] == false => return Err(PAIR),
                        Some("error") => return Err("Spotify Soloist rejected the playback command. Check your Spotify Connect session."),
                        Some("playback_changed" | "track_changed" | "position_sync" | "device_changed") => {
                            self.send(json!({"command":"get_state"})).await?;
                        }
                        Some("queue_changed") => {
                            self.set_picks(autoplay_picks(&event));
                            // The report this brings is what tells the session to look at them.
                            self.send(json!({"command":"get_state"})).await?;
                        }
                        Some("playback_state") => {
                            if self.finished
                                && self.playback.is_none()
                                && self.ended.is_none()
                                && event["status"] == "playing"
                            {
                                self.playback = Some(Playback::default());
                            }
                            if let Some(update) = self.playback.as_mut().and_then(|playback| playback.snapshot(&event)) {
                                if update.completed {
                                    self.playback = None;
                                    self.finished = true;
                                    self.restore_first_pick(&event, &update.track);
                                    self.ended = Some((
                                        format!("spotify:track:{}", update.track.id.key()),
                                        Instant::now(),
                                    ));
                                    // The queue moves on whether or not the pause arrives.
                                    let _ = self.stop_autoplay(&event).await;
                                }
                                return Ok(Some(update));
                            }
                            self.stop_autoplay(&event).await?;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

impl Playback {
    fn snapshot(&mut self, event: &Value) -> Option<Update> {
        let item = &event["item"];
        let uri = item["uri"].as_str().unwrap_or_default();
        if let Some((expected, start)) = &self.requested {
            if expected != uri && start.elapsed() < Duration::from_secs(5) {
                return None;
            }
            self.requested = None;
        }
        let status = event["status"].as_str()?;
        let active = event["is_active"] != false;
        let playing = active && status == "playing";
        let pos = &event["position"];
        let mut position_ms = pos["position_ms"].as_u64().unwrap_or_default();
        if playing && let Some(timestamp) = pos["timestamp_ms"].as_u64() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis() as u64;
            position_ms = position_ms.saturating_add(now.saturating_sub(timestamp));
        }
        let id = uri.strip_prefix("spotify:track:");
        let changed = self
            .current
            .as_ref()
            .is_some_and(|t| Some(t.id.key().as_ref()) != id);
        // Kopuz asks for one track at a time, so a change it did not ask for this late is Spotify moving on.
        let margin = match changed {
            true => CROSSFADE_LIMIT,
            false => Duration::from_millis(700),
        };
        let near_end = self.end.is_some_and(|end| end <= Instant::now() + margin);
        let duration = item["decorations"]["playback"]["duration_ms"]
            .as_u64()
            .unwrap_or_default();
        let at_boundary = position_ms == 0 || (duration > 0 && position_ms >= duration);
        if near_end
            && (status == "idle" || (active && (changed || (status == "paused" && at_boundary))))
        {
            self.end = None;
            let track = self.current.take()?;
            return Some(Update {
                position_ms: track.duration.saturating_mul(1000),
                track,
                playing: false,
                completed: true,
            });
        }
        let track = if status == "idle" || !active {
            self.current.clone()?
        } else {
            parse_item(item, id?)?
        };
        self.end = if playing && duration > 0 {
            Instant::now().checked_add(Duration::from_millis(duration.saturating_sub(position_ms)))
        } else {
            None
        };
        self.current = Some(track.clone());
        Some(Update {
            track,
            position_ms,
            playing,
            completed: false,
        })
    }
}

fn autoplay_picks(event: &Value) -> Vec<Track> {
    event["upcoming"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["source"] == "autoplay")
        .filter_map(|entry| parse_entry(&entry["item"]))
        .collect()
}

fn parse_entry(item: &Value) -> Option<Track> {
    parse_item(item, item["uri"].as_str()?.strip_prefix("spotify:track:")?)
}

fn parse_item(item: &Value, id: &str) -> Option<Track> {
    let d = &item["decorations"];
    let album = &d["parent"]["entity"];
    let artists: Vec<_> = d["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|creator| {
            let artist = creator.get("entity").unwrap_or(creator);
            json!({
                "name": artist["decorations"]["identity"]["name"],
                "id": artist["uri"].as_str().and_then(|uri| uri.strip_prefix("spotify:artist:"))
            })
        })
        .collect();
    // Largest first, as the Web API lists them; Soloist goes the other way.
    let covers: Vec<_> = d["visual_identity"]["cover"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .collect();
    super::api::parse_track(&json!({
        "id":id, "name":d["identity"]["name"], "artists":artists,
        "duration_ms":d["playback"]["duration_ms"],
        "album":{"name":album["decorations"]["identity"]["name"],
            "id":album["uri"].as_str().and_then(|uri| uri.strip_prefix("spotify:album:")),
            "images":covers}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn state(id: &str, status: &str, ms: u64) -> Value {
        json!({
            "type":"playback_state", "status":status, "is_active":true,
            "item":{"uri":format!("spotify:track:{id}"), "decorations":{
                "identity":{"name":"Song"},
                "playback":{"duration_ms":10000},
                "creators":[{"entity":{"uri":"spotify:artist:a","decorations":{"identity":{"name":"Artist"}}}}],
                "parent":{"entity":{"uri":"spotify:album:b","decorations":{"identity":{"name":"Album"}}}},
                "visual_identity":{"cover":[{"url":"https://i.scdn.co/image/small"},{"url":"https://i.scdn.co/image/cover"}]}
            }},
            "position":{"position_ms":ms}
        })
    }

    #[test]
    fn ignores_stale_tracks_and_advances_only_at_the_end() {
        let mut playback = Playback {
            requested: Some(("spotify:track:new".into(), Instant::now())),
            ..Default::default()
        };
        assert!(playback.snapshot(&state("old", "playing", 9999)).is_none());
        let current = playback.snapshot(&state("new", "playing", 2000)).unwrap();
        assert!(current.playing);
        assert_eq!(current.track.id.key(), "new");
        assert_eq!(current.track.artist, "Artist");
        assert_eq!(current.track.album, "Album");
        assert_eq!(
            current.track.cover.as_deref(),
            Some("https://i.scdn.co/image/cover")
        );
        assert!(
            !playback
                .snapshot(&state("new", "paused", 2000))
                .unwrap()
                .completed
        );
        playback.snapshot(&state("new", "playing", 9999)).unwrap();
        let idle = json!({"type":"playback_state","status":"idle","is_active":false});
        let done = playback.snapshot(&idle).unwrap();
        assert!(done.completed);
        assert_eq!(done.track.id.key(), "new");
        assert!(playback.snapshot(&idle).is_none());
    }

    #[test]
    fn spotify_moving_on_during_its_crossfade_ends_the_track() {
        let mut playback = Playback::default();
        let long = |id: &str, ms: u64| {
            let mut event = state(id, "playing", ms);
            event["item"]["decorations"]["playback"]["duration_ms"] = json!(200_000);
            event
        };
        playback.snapshot(&long("asked", 192_000)).unwrap();
        let done = playback.snapshot(&long("spotifys-own", 0)).unwrap();
        assert!(done.completed);
        assert_eq!(done.track.id.key(), "asked");

        let mut playback = Playback::default();
        playback.snapshot(&long("asked", 60_000)).unwrap();
        let picked = playback.snapshot(&long("picked-elsewhere", 0)).unwrap();
        assert!(!picked.completed);
        assert_eq!(picked.track.id.key(), "picked-elsewhere");
    }

    async fn peer(logged_in: bool) -> (Socket, Result<(Soloist, Updates), &'static str>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (server, _) = listener.accept().await.unwrap();
        tokio::join!(
            async {
                let mut ws = tokio_tungstenite::accept_async(server).await.unwrap();
                ws.send(Message::text(
                    json!({"type":"auth_state","logged_in":logged_in}).to_string(),
                ))
                .await
                .unwrap();
                ws
            },
            handshake(stream)
        )
    }

    #[tokio::test]
    async fn pairing_plays_only_the_latest_request_after_login() {
        let (mut ws, connection) = peer(false).await;
        let (local, mut updates) = connection.unwrap();
        assert!(!updates.paired);
        local.play("spotify:track:old").await.unwrap();
        local.set_volume(0.4).await.unwrap();
        local.play("spotify:track:new").await.unwrap();
        let task = tokio::spawn(async move { updates.wait_for_pairing().await });
        assert!(timeout(Duration::from_millis(50), ws.next()).await.is_err());
        ws.send(Message::text(
            json!({"type":"auth_state","logged_in":true}).to_string(),
        ))
        .await
        .unwrap();
        assert!(
            timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .unwrap()
        );
        assert_eq!(receive(ws.next().await).unwrap().unwrap()["volume"], 40);
        assert_eq!(
            receive(ws.next().await).unwrap().unwrap()["uri"],
            "spotify:track:new"
        );
    }

    #[tokio::test]
    async fn leaving_the_session_cancels_pending_playback() {
        let (_ws, connection) = peer(false).await;
        let (local, mut updates) = connection.unwrap();
        local.play("spotify:track:old").await.unwrap();
        drop(local);
        assert!(!updates.wait_for_pairing().await.unwrap());
    }

    #[tokio::test]
    async fn a_song_picked_after_spotify_went_idle_is_shown_and_left_alone() {
        let (mut ws, connection) = peer(true).await;
        let (local, mut updates) = connection.unwrap();
        let task = tokio::spawn(async move {
            assert!(!updates.next().await.unwrap().unwrap().completed);
            assert!(updates.next().await.unwrap().unwrap().completed);
            let picked = updates.next().await.unwrap().unwrap();
            assert_eq!(picked.track.id.key(), "picked");
            let _ = updates.next().await;
        });
        local.play("spotify:track:last").await.unwrap();
        assert_eq!(
            receive(ws.next().await).unwrap().unwrap()["command"],
            "play"
        );
        for event in [
            state("last", "playing", 9900),
            json!({"type":"playback_state","status":"idle","is_active":true}),
            state("picked", "playing", 0),
        ] {
            ws.send(Message::text(event.to_string())).await.unwrap();
        }
        assert!(
            timeout(Duration::from_millis(100), ws.next())
                .await
                .is_err()
        );
        task.abort();
    }

    #[tokio::test]
    async fn loopback_transport_and_queue_handoff() {
        timeout(Duration::from_secs(5), async {
            let (mut ws, connection) = peer(true).await;
            let (local, mut updates) = connection.unwrap();
            let listener = local.clone();
            let task = tokio::spawn(async move {
                let first = updates.next().await.unwrap().unwrap();
                assert_eq!(first.track.id.key(), "wanted");
                assert_eq!(first.position_ms, 9900);
                let done = updates.next().await.unwrap().unwrap();
                assert!(done.completed);
                assert_eq!(done.track.id.key(), "wanted");
                let picks = listener.picks();
                let keys: Vec<_> = picks.iter().map(|track| track.id.key()).collect();
                assert_eq!(keys, ["autoplay", "second"]);
                let chosen = updates.next().await.unwrap().unwrap();
                assert_eq!(chosen.track.id.key(), "chosen");
                assert!(chosen.playing);
                assert_eq!(updates.next().await.err(), Some(CLOSED));
            });
            ws.send(Message::text(state("old", "playing", 10).to_string()))
                .await
                .unwrap();
            local.play("spotify:track:wanted").await.unwrap();
            local.pause().await.unwrap();
            local.resume().await.unwrap();
            local.seek(9900).await.unwrap();
            local.set_volume(0.42).await.unwrap();
            ws.send(Message::text(json!({"type":"position_sync"}).to_string()))
                .await
                .unwrap();
            let mut commands = Vec::new();
            for _ in 0..6 {
                let command = receive(ws.next().await).unwrap().unwrap();
                assert_eq!(command["type"], "command");
                if command["command"] != "get_state" {
                    commands.push(command);
                }
            }
            assert_eq!(commands.len(), 5);
            assert_eq!(commands[0]["uri"], "spotify:track:wanted");
            assert_eq!(commands[1]["command"], "pause");
            assert_eq!(commands[2]["command"], "play");
            assert!(commands[2].get("uri").is_none());
            assert_eq!(commands[3]["position_ms"], 9900);
            assert_eq!(commands[4]["volume"], 42);
            // Spotify announces its next track as buffering, and may play it despite the first pause.
            for event in [
                state("wanted", "playing", 9900),
                json!({"type":"queue_changed", "upcoming":[
                    {"source":"autoplay", "item":state("second", "", 0)["item"]},
                    {"source":"queue", "item":state("queued-in-spotify", "", 0)["item"]}
                ]}),
                state("autoplay", "buffering", 0),
                state("autoplay", "playing", 0),
                state("autoplay", "paused", 0),
                state("chosen", "playing", 0),
            ] {
                ws.send(Message::text(event.to_string())).await.unwrap();
            }
            for expected in ["get_state", "pause", "pause"] {
                assert_eq!(
                    receive(ws.next().await).unwrap().unwrap()["command"],
                    expected
                );
            }
            // Once it is paused, what someone picks on another device plays.
            assert!(timeout(Duration::from_millis(50), ws.next()).await.is_err());
            ws.close(None).await.unwrap();
            task.await.unwrap();
        })
        .await
        .unwrap();
    }
}
