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
use std::borrow::Cow;
#[cfg(not(target_os = "android"))]
use std::time::{Duration, Instant};
#[cfg(not(target_os = "android"))]
use tokio::sync::mpsc;

#[cfg(not(target_os = "android"))]
const RECONNECT_INTERVAL: Duration = Duration::from_secs(10);

/// The IPC opcode Discord answers with a pong.
#[cfg(not(target_os = "android"))]
const PING: u8 = 3;

/// The most characters Discord takes in one line of a card; it takes no fewer than two.
pub const MAX_TEXT_CHARS: usize = 128;

/// All fields of a Discord Listening activity update.
#[derive(Debug, Clone, Default)]
pub struct ActivityUpdate<'a> {
    pub details: &'a str,
    pub state: &'a str,
    pub name: Option<&'a str>,
    /// The member list shows `name` instead of `state`, the artist.
    pub name_in_status: bool,
    pub timestamps: Option<(i64, Option<i64>)>,
    pub large_image: Option<&'a str>,
    pub large_text: Option<&'a str>,
    pub small_image: Option<&'a str>,
    pub small_text: Option<&'a str>,
    /// Up to 2 clickable buttons `(label, url)`.
    pub buttons: Vec<(&'a str, &'a str)>,
}

/// `text` within Discord's limits, a one-character title or name in quotes, or `None` when blank.
#[cfg(not(target_os = "android"))]
fn fit(text: &str) -> Option<Cow<'_, str>> {
    let text = text.trim();
    match text.chars().count() {
        0 => None,
        1 => Some(Cow::Owned(format!("“{text}”"))),
        _ => {
            let end = text
                .char_indices()
                .nth(MAX_TEXT_CHARS)
                .map_or(text.len(), |(idx, _)| idx);
            Some(Cow::Borrowed(&text[..end]))
        }
    }
}

#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredActivity {
    details: String,
    state: String,
    name: Option<String>,
    name_in_status: bool,
    timestamps: Option<(i64, Option<i64>)>,
    large_image: Option<String>,
    large_text: Option<String>,
    small_image: Option<String>,
    small_text: Option<String>,
    buttons: Vec<(String, String)>,
}

#[cfg(not(target_os = "android"))]
impl StoredActivity {
    fn as_activity(&self) -> activity::Activity<'_> {
        let details = fit(&self.details).unwrap_or("Listening to music".into());
        let state = fit(&self.state).unwrap_or("Kopuz".into());
        let name = self.name.as_deref().and_then(fit);
        let display_type = if self.name_in_status && name.is_some() {
            activity::StatusDisplayType::Name
        } else {
            activity::StatusDisplayType::State
        };
        let mut act = activity::Activity::new()
            .details(details)
            .state(state)
            .status_display_type(display_type)
            .activity_type(activity::ActivityType::Listening);

        if let Some((start, end)) = self.timestamps {
            let mut timestamps = Timestamps::new().start(start);
            if let Some(end) = end {
                timestamps = timestamps.end(end);
            }
            act = act.timestamps(timestamps);
        }

        if let Some(name) = name {
            act = act.name(name);
        }

        if !self.buttons.is_empty() {
            let buttons: Vec<Button<'_>> = self
                .buttons
                .iter()
                .take(2)
                .map(|(label, url)| Button::new(label.as_str(), url.as_str()))
                .collect();
            act = act.buttons(buttons);
        }

        if self.large_image.is_some() || self.small_image.is_some() {
            let mut assets = Assets::new();
            if let Some(ref image) = self.large_image {
                assets = assets.large_image(image);
            }
            if let Some(text) = self.large_text.as_deref().and_then(fit) {
                assets = assets.large_text(text);
            }
            if let Some(ref image) = self.small_image {
                assets = assets.small_image(image);
            }
            if let Some(text) = self.small_text.as_deref().and_then(fit) {
                assets = assets.small_text(text);
            }
            act = act.assets(assets);
        }

        act
    }
}

#[cfg(not(target_os = "android"))]
enum IpcCommand {
    Connect,
    SetActivity(Box<StoredActivity>),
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
        if let Some(client) = self.client.as_mut() {
            match client.send(serde_json::json!({}), PING) {
                Ok(()) => return,
                Err(error) => tracing::debug!("Discord IPC connection lost: {error}"),
            }
            self.client = None;
        }
        if self.last_activity.is_none() {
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
                IpcCommand::SetActivity(stored) => self.set_and_deliver(*stored),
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

    pub fn set_activity(
        &self,
        update: ActivityUpdate<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.send(IpcCommand::SetActivity(Box::new(StoredActivity {
            details: update.details.to_owned(),
            state: update.state.to_owned(),
            name: update.name.map(str::to_owned),
            name_in_status: update.name_in_status,
            timestamps: update.timestamps,
            large_image: update.large_image.map(str::to_owned),
            large_text: update.large_text.map(str::to_owned),
            small_image: update.small_image.map(str::to_owned),
            small_text: update.small_text.map(str::to_owned),
            buttons: update
                .buttons
                .into_iter()
                .take(2)
                .map(|(label, url)| (label.to_owned(), url.to_owned()))
                .collect(),
        })))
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

    pub fn set_activity(
        &self,
        _update: ActivityUpdate<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }

    pub fn clear_activity(&self) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod text_tests {
    use super::*;

    #[test]
    fn a_one_character_title_is_kept_and_a_long_one_is_cut() {
        assert_eq!(fit(" V ").as_deref(), Some("“V”"));
        assert_eq!(fit("糸").as_deref(), Some("“糸”"));
        assert_eq!(fit("OK").as_deref(), Some("OK"));
        assert_eq!(fit("  "), None);
        let long = "é".repeat(MAX_TEXT_CHARS + 1);
        assert_eq!(fit(&long).as_deref(), Some(&*"é".repeat(MAX_TEXT_CHARS)));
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

        let listener = UnixListener::bind(dir.join("discord-ipc-0")).expect("bind fake IPC");
        presence
            .set_activity(ActivityUpdate {
                details: "First Song",
                state: "Artist",
                ..Default::default()
            })
            .expect("queued");
        let snap = inspect(&presence);
        assert!(
            !snap.connected,
            "set_and_deliver must respect next_retry backoff"
        );
        assert!(snap.has_activity);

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

        let server = serve_one(listener.try_clone().expect("clone listener"), tx.clone());
        presence
            .set_activity(ActivityUpdate {
                details: "Second Song",
                state: "Artist",
                buttons: vec![("Listen on Kopuz", "https://kopuz.moe/j#1/ytmusic/p0/abc")],
                ..Default::default()
            })
            .expect("update resent over new connection");
        let payload = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("activity resent after reconnect");
        assert!(payload.contains("Second Song"));
        assert!(payload.contains("Listen on Kopuz"));
        server.join().expect("server thread");

        let server = serve_one(listener, tx);
        presence.tick();
        let payload = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("activity restored once Discord is back");
        assert!(payload.contains("Second Song"));
        server.join().expect("server thread");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
