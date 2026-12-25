//! Discord Rich Presence integration for Kopuz: publishes now-playing state
//! (track, artist, album art) to the Discord client via RPC.

pub mod cover_art;
pub mod cover_upload;

#[cfg(not(target_os = "android"))]
use discord_rich_presence::{
    DiscordIpc, DiscordIpcClient,
    activity::{self, Assets, Button, Timestamps},
};
#[cfg(not(target_os = "android"))]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(not(target_os = "android"))]
use tokio::sync::mpsc;

#[cfg(not(target_os = "android"))]
const RECONNECT_INTERVAL: Duration = Duration::from_secs(10);

#[cfg(not(target_os = "android"))]
const LISTEN_LABEL: &str = "Listen on Kopuz";

/// Clamp a Discord RPC text field to Discord's required `[2, 128]` char range.
/// Empty or whitespace-only strings return `None` so the field is omitted.
/// Single-char values are padded with a zero-width space to meet the 2-char
/// minimum without changing visible rendering.
#[cfg(not(target_os = "android"))]
fn normalize_rpc_text(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let char_count = trimmed.chars().count();
    if char_count < 2 {
        let mut padded = String::with_capacity(trimmed.len() + 3);
        padded.push_str(trimmed);
        padded.push('\u{200B}');
        Some(padded)
    } else if char_count > 128 {
        let end = trimmed
            .char_indices()
            .nth(128)
            .map_or(trimmed.len(), |(idx, _)| idx);
        Some(trimmed[..end].to_owned())
    } else {
        Some(trimmed.to_owned())
    }
}

#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredActivity {
    details: Option<String>,
    state: Option<String>,
    name: Option<String>,
    timestamps: Option<(i64, Option<i64>)>,
    /// Cover URL and the album it belongs to. Discord wants `large_text`
    /// between 2 and 128 characters, and rejects the whole assets object over
    /// an empty one, so a track with no album (a YouTube video, say) carries
    /// the image alone.
    assets: Option<(String, Option<String>)>,
    /// A "Listen on Kopuz" link for anyone watching the card.
    listen_url: Option<String>,
}

#[cfg(not(target_os = "android"))]
impl StoredActivity {
    fn as_activity(&self) -> activity::Activity<'_> {
        let mut act = activity::Activity::new()
            .status_display_type(activity::StatusDisplayType::State)
            .activity_type(activity::ActivityType::Listening);

        if let Some(ref details) = self.details {
            act = act.details(details);
        }

        if let Some(ref state) = self.state {
            act = act.state(state);
        }

        if let Some((start, end)) = self.timestamps {
            let mut timestamps = Timestamps::new().start(start);
            if let Some(end) = end {
                timestamps = timestamps.end(end);
            }
            act = act.timestamps(timestamps);
        }

        if let Some(ref name) = self.name {
            act = act.name(name);
        }

        if let Some(ref url) = self.listen_url {
            act = act.buttons(vec![Button::new(LISTEN_LABEL, url)]);
        }

        if let Some((ref image, ref text)) = self.assets {
            let mut assets = Assets::new().large_image(image);
            if let Some(text) = text {
                assets = assets.large_text(text);
            }
            act = act.assets(assets);
        }

        act
    }
}

#[cfg(not(target_os = "android"))]
enum IpcCommand {
    Connect,
    SetActivity(StoredActivity),
    ClearActivity,
    Tick,
    Disconnect,
    Shutdown,
    #[cfg(all(test, target_family = "unix"))]
    ResetRetry(std::sync::mpsc::Sender<()>),
    #[cfg(all(test, target_family = "unix"))]
    Inspect(std::sync::mpsc::Sender<WorkerSnapshot>),
}

#[cfg(all(test, not(target_os = "android"), target_family = "unix"))]
#[derive(Debug)]
struct WorkerSnapshot {
    connected: bool,
    has_activity: bool,
    has_retry: bool,
}

#[cfg(not(target_os = "android"))]
struct IpcWorker {
    client_id: String,
    client: Option<DiscordIpcClient>,
    last_activity: Option<StoredActivity>,
    next_retry: Option<Instant>,
}

#[cfg(not(target_os = "android"))]
impl IpcWorker {
    fn new(client_id: String) -> Self {
        Self {
            client_id,
            client: None,
            last_activity: None,
            next_retry: None,
        }
    }

    fn try_connect(&mut self) -> bool {
        let mut client = DiscordIpcClient::new(&self.client_id);
        match client.connect() {
            Ok(()) => {
                self.client = Some(client);
                self.next_retry = None;
                true
            }
            Err(e) => {
                tracing::debug!("Discord IPC connect failed: {e}");
                self.client = None;
                self.next_retry = Some(Instant::now() + RECONNECT_INTERVAL);
                false
            }
        }
    }

    fn send_current(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Some(client) = self.client.as_mut() else {
            return Err("Discord IPC is not connected".into());
        };
        let result = match self.last_activity {
            Some(ref act) => client.set_activity(act.as_activity()),
            None => client.clear_activity(),
        };
        if result.is_err() {
            self.client = None;
            self.next_retry = Some(Instant::now() + RECONNECT_INTERVAL);
        }
        result.map_err(Into::into)
    }

    fn set_and_deliver(&mut self, stored: StoredActivity) {
        self.last_activity = Some(stored);

        if self.client.is_none() {
            if let Some(at) = self.next_retry
                && Instant::now() < at
            {
                return;
            }
            if !self.try_connect() {
                return;
            }
            tracing::info!("Discord presence connected");
            if let Err(e) = self.send_current() {
                tracing::debug!("Discord activity update failed: {e}");
            }
            return;
        }

        if let Err(e) = self.send_current() {
            tracing::debug!("Discord activity update failed ({e}); reconnecting");
            if self.try_connect() {
                tracing::info!("Discord presence reconnected");
                if let Err(e) = self.send_current() {
                    tracing::debug!("Discord activity resend failed: {e}");
                }
            }
        }
    }

    fn clear_activity(&mut self) {
        self.last_activity = None;
        if self.client.is_some()
            && let Err(e) = self.send_current()
        {
            tracing::debug!("Discord clear activity failed: {e}");
        }
    }

    fn tick(&mut self) {
        if self.client.is_some() || self.last_activity.is_none() {
            return;
        }
        if let Some(at) = self.next_retry
            && Instant::now() < at
        {
            return;
        }
        if self.try_connect() {
            tracing::info!("Discord presence connected; restoring activity");
            if let Err(e) = self.send_current() {
                tracing::debug!("Failed to restore Discord activity: {e}");
            }
        }
    }

    fn disconnect(&mut self) {
        self.last_activity = None;
        self.next_retry = None;
        if let Some(mut client) = self.client.take()
            && let Err(e) = client.close()
        {
            tracing::debug!("Discord IPC close failed: {e}");
        }
    }

    fn run(mut self, mut rx: mpsc::UnboundedReceiver<IpcCommand>) {
        while let Some(cmd) = rx.blocking_recv() {
            match cmd {
                IpcCommand::Connect => {
                    if self.try_connect() {
                        tracing::info!("Discord presence connected");
                    } else {
                        tracing::info!(
                            "Discord IPC unavailable at startup; will retry in the background"
                        );
                    }
                }
                IpcCommand::SetActivity(stored) => self.set_and_deliver(stored),
                IpcCommand::ClearActivity => self.clear_activity(),
                IpcCommand::Tick => self.tick(),
                IpcCommand::Disconnect => self.disconnect(),
                IpcCommand::Shutdown => {
                    self.disconnect();
                    return;
                }
                #[cfg(all(test, target_family = "unix"))]
                IpcCommand::ResetRetry(reply) => {
                    self.next_retry = None;
                    let _ = reply.send(());
                }
                #[cfg(all(test, target_family = "unix"))]
                IpcCommand::Inspect(reply) => {
                    let _ = reply.send(WorkerSnapshot {
                        connected: self.client.is_some(),
                        has_activity: self.last_activity.is_some(),
                        has_retry: self.next_retry.is_some(),
                    });
                }
            }
        }
        self.disconnect();
    }
}

#[cfg(not(target_os = "android"))]
#[derive(Debug)]
pub struct Presence {
    tx: mpsc::UnboundedSender<IpcCommand>,
}

#[cfg(not(target_os = "android"))]
impl Presence {
    pub fn new(client_id: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let (tx, rx) = mpsc::unbounded_channel();
        let worker = IpcWorker::new(client_id.to_owned());
        std::thread::Builder::new()
            .name("kopuz-discord-ipc".to_owned())
            .spawn(move || worker.run(rx))?;
        let _ = tx.send(IpcCommand::Connect);
        Ok(Self { tx })
    }

    fn send(&self, cmd: IpcCommand) -> Result<(), Box<dyn std::error::Error>> {
        self.tx
            .send(cmd)
            .map_err(|_| "Discord IPC worker is not running".into())
    }

    pub fn tick(&self) {
        let _ = self.tx.send(IpcCommand::Tick);
    }

    pub fn disconnect(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.send(IpcCommand::Disconnect)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_now_playing(
        &self,
        title: &str,
        artist: &str,
        album: &str,
        elapsed_secs: u64,
        duration_secs: u64,
        cover_url: Option<&str>,
        listen_url: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;

        let start_time = now - elapsed_secs as i64;
        let end_time = start_time + duration_secs as i64;

        let timestamps = if duration_secs == u64::MAX {
            (start_time, None)
        } else {
            (start_time, Some(end_time))
        };

        let large_text = if album.trim().chars().count() >= 2 {
            normalize_rpc_text(album)
        } else {
            None
        };

        self.send(IpcCommand::SetActivity(StoredActivity {
            details: normalize_rpc_text(title),
            state: normalize_rpc_text(artist),
            name: source.and_then(|s| normalize_rpc_text(&format!("Kopuz - on {s}"))),
            timestamps: Some(timestamps),
            assets: cover_url.map(|url| (url.to_owned(), large_text)),
            listen_url: listen_url.map(str::to_owned),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_paused(
        &self,
        title: &str,
        artist: &str,
        album: &str,
        cover_url: Option<&str>,
        listen_url: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let state_raw = if artist.trim().is_empty() {
            "Paused".to_owned()
        } else {
            format!("{} • Paused", artist.trim())
        };
        let large_text = if album.trim().chars().count() >= 2 {
            normalize_rpc_text(album)
        } else {
            None
        };

        self.send(IpcCommand::SetActivity(StoredActivity {
            details: normalize_rpc_text(title),
            state: normalize_rpc_text(&state_raw),
            name: source.and_then(|s| normalize_rpc_text(&format!("Kopuz - on {s}"))),
            timestamps: None,
            assets: cover_url.map(|url| (url.to_owned(), large_text)),
            listen_url: listen_url.map(str::to_owned),
        }))
    }

    pub fn clear_activity(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.send(IpcCommand::ClearActivity)
    }
}

#[cfg(not(target_os = "android"))]
impl Drop for Presence {
    fn drop(&mut self) {
        let _ = self.tx.send(IpcCommand::Shutdown);
    }
}

#[cfg(target_os = "android")]
#[derive(Debug)]
pub struct Presence;

#[cfg(target_os = "android")]
impl Presence {
    pub fn new(_client_id: &str) -> Result<Self, Box<dyn std::error::Error>> {
        Err("Discord presence is not available on Android".into())
    }

    pub fn disconnect(&self) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }

    pub fn tick(&self) {}

    #[allow(clippy::too_many_arguments)]
    pub fn set_now_playing(
        &self,
        _title: &str,
        _artist: &str,
        _album: &str,
        _elapsed_secs: u64,
        _duration_secs: u64,
        _cover_url: Option<&str>,
        _listen_url: Option<&str>,
        _source: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_paused(
        &self,
        _title: &str,
        _artist: &str,
        _album: &str,
        _cover_url: Option<&str>,
        _listen_url: Option<&str>,
        _source: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }

    pub fn clear_activity(&self) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod field_tests {
    use super::*;

    #[test]
    fn normalizes_rpc_text_fields_to_discord_bounds() {
        assert_eq!(normalize_rpc_text(""), None);
        assert_eq!(normalize_rpc_text("   "), None);

        let one = normalize_rpc_text("X").expect("single char padded");
        assert_eq!(one.chars().count(), 2);
        assert!(one.starts_with('X'));

        assert_eq!(normalize_rpc_text("OK").as_deref(), Some("OK"));

        let long = "é".repeat(200);
        let clamped = normalize_rpc_text(&long).expect("clamped");
        assert_eq!(clamped.chars().count(), 128);
    }

    #[test]
    fn stored_activity_omits_empty_fields_and_preserves_clamped_values() {
        let act = StoredActivity {
            details: normalize_rpc_text("A"),
            state: normalize_rpc_text(&"B".repeat(150)),
            name: None,
            timestamps: None,
            assets: Some((
                "https://example.com/c.jpg".into(),
                normalize_rpc_text(&"C".repeat(150)),
            )),
            listen_url: None,
        };
        assert_eq!(act.details.as_deref().unwrap().chars().count(), 2);
        assert_eq!(act.state.as_deref().unwrap().chars().count(), 128);
        assert_eq!(
            act.assets
                .as_ref()
                .unwrap()
                .1
                .as_deref()
                .unwrap()
                .chars()
                .count(),
            128
        );
        let _built = act.as_activity();
    }
}

#[cfg(all(test, not(target_os = "android"), target_family = "unix"))]
mod reconnect_tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::mpsc as std_mpsc;

    fn read_frame(sock: &mut UnixStream) -> std::io::Result<String> {
        let mut header = [0u8; 8];
        sock.read_exact(&mut header)?;
        let len = u32::from_le_bytes(header[4..].try_into().expect("4-byte slice"));
        let mut payload = vec![0u8; len as usize];
        sock.read_exact(&mut payload)?;
        Ok(String::from_utf8(payload).expect("IPC payload is JSON"))
    }

    fn write_frame(sock: &mut UnixStream, opcode: u32, payload: &str) -> std::io::Result<()> {
        sock.write_all(&opcode.to_le_bytes())?;
        sock.write_all(&(payload.len() as u32).to_le_bytes())?;
        sock.write_all(payload.as_bytes())
    }

    fn serve_one(
        listener: UnixListener,
        tx: std_mpsc::Sender<String>,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept IPC client");
            read_frame(&mut sock).expect("read handshake");
            write_frame(&mut sock, 1, r#"{"cmd":"DISPATCH","evt":"READY"}"#)
                .expect("ack handshake");
            let payload = read_frame(&mut sock).expect("read activity frame");
            tx.send(payload).expect("forward payload");
            let _ = sock.shutdown(std::net::Shutdown::Both);
        })
    }

    fn inspect(presence: &Presence) -> WorkerSnapshot {
        let (tx, rx) = std_mpsc::channel();
        presence
            .tx
            .send(IpcCommand::Inspect(tx))
            .expect("send inspect");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("inspect reply")
    }

    fn reset_retry(presence: &Presence) {
        let (tx, rx) = std_mpsc::channel();
        presence
            .tx
            .send(IpcCommand::ResetRetry(tx))
            .expect("send reset retry");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("reset retry reply");
    }

    #[test]
    fn reconnects_and_restores_activity_while_respecting_retry_backoff() {
        let dir = std::env::temp_dir().join(format!("kopuz-drpc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create socket dir");
        unsafe {
            std::env::remove_var("SNAP");
            for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
                std::env::set_var(key, &dir);
            }
        }

        let presence = Presence::new("test-client-id").expect("offline construction succeeds");
        let snap = inspect(&presence);
        assert!(!snap.connected);
        assert!(snap.has_retry);

        // Bind socket now, but next_retry is still active, so set_now_playing
        // must NOT probe/connect synchronously during the backoff window.
        let listener = UnixListener::bind(dir.join("discord-ipc-0")).expect("bind fake IPC");
        presence
            .set_now_playing("First Song", "Artist", "Album", 30, 180, None, None, None)
            .expect("queued");
        let snap = inspect(&presence);
        assert!(
            !snap.connected,
            "set_and_deliver must respect next_retry backoff"
        );
        assert!(snap.has_activity);

        // Once backoff expires, tick() connects and restores the queued activity.
        let (tx, rx) = std_mpsc::channel();
        let server = serve_one(listener.try_clone().expect("clone listener"), tx.clone());
        reset_retry(&presence);
        presence.tick();
        let payload = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("activity restored after tick");
        assert!(payload.contains("SET_ACTIVITY"));
        assert!(payload.contains("First Song"));
        server.join().expect("server thread");
        assert!(inspect(&presence).connected);

        let server = serve_one(listener, tx);
        presence
            .set_now_playing(
                "Second Song",
                "Artist",
                "Album",
                0,
                200,
                None,
                Some("https://kopuz.moe/j#1/ytmusic/p0/abc"),
                None,
            )
            .expect("update resent over new connection");
        let payload = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("activity resent after reconnect");
        assert!(payload.contains("Second Song"));
        assert!(payload.contains("Listen on Kopuz"));
        server.join().expect("server thread");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
