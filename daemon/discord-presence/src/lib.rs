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
use std::sync::{Mutex, MutexGuard};
#[cfg(not(target_os = "android"))]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(not(target_os = "android"))]
const RECONNECT_INTERVAL: Duration = Duration::from_secs(10);

#[cfg(not(target_os = "android"))]
const LISTEN_LABEL: &str = "Listen on Kopuz";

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

#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone)]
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

/// The most characters Discord takes in one line of a card; it takes no fewer than two.
pub const MAX_TEXT_CHARS: usize = 128;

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
#[derive(Debug)]
struct Inner {
    client: Option<DiscordIpcClient>,
    last_activity: Option<StoredActivity>,
    next_retry: Option<Instant>,
}

#[cfg(not(target_os = "android"))]
#[derive(Debug)]
pub struct Presence {
    client_id: String,
    inner: Mutex<Inner>,
}

#[cfg(not(target_os = "android"))]
impl Presence {
    pub fn new(client_id: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let presence = Self {
            client_id: client_id.to_owned(),
            inner: Mutex::new(Inner {
                client: None,
                last_activity: None,
                next_retry: None,
            }),
        };

        {
            let mut inner = presence.lock();
            if presence.try_connect(&mut inner) {
                tracing::info!("Discord presence connected");
            } else {
                tracing::info!("Discord IPC unavailable at startup; will retry in the background");
            }
        }

        Ok(presence)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn try_connect(&self, inner: &mut Inner) -> bool {
        let mut client = DiscordIpcClient::new(&self.client_id);
        match client.connect() {
            Ok(()) => {
                inner.client = Some(client);
                inner.next_retry = None;
                true
            }
            Err(e) => {
                tracing::debug!("Discord IPC connect failed: {e}");
                inner.client = None;
                inner.next_retry = Some(Instant::now() + RECONNECT_INTERVAL);
                false
            }
        }
    }

    fn send_current(&self, inner: &mut Inner) -> Result<(), Box<dyn std::error::Error>> {
        let Some(client) = inner.client.as_mut() else {
            return Err("Discord IPC is not connected".into());
        };
        let result = match inner.last_activity {
            Some(ref act) => client.set_activity(act.as_activity()),
            None => client.clear_activity(),
        };
        if result.is_err() {
            inner.client = None;
            inner.next_retry = Some(Instant::now() + RECONNECT_INTERVAL);
        }
        result.map_err(Into::into)
    }

    fn set_and_deliver(&self, stored: StoredActivity) -> Result<(), Box<dyn std::error::Error>> {
        let mut inner = self.lock();
        inner.last_activity = Some(stored);

        if inner.client.is_none() {
            if inner
                .next_retry
                .is_some_and(|retry_at| Instant::now() < retry_at)
            {
                return Err("Discord IPC reconnect cooling down".into());
            }
            if !self.try_connect(&mut inner) {
                return Err("Discord IPC unavailable".into());
            }
            tracing::info!("Discord presence connected");
            return self.send_current(&mut inner);
        }

        match self.send_current(&mut inner) {
            Ok(()) => Ok(()),
            Err(e) => {
                tracing::debug!("Discord activity update failed ({e}); reconnecting");
                if self.try_connect(&mut inner) {
                    tracing::info!("Discord presence reconnected");
                    self.send_current(&mut inner)
                } else {
                    Err(e)
                }
            }
        }
    }

    pub fn tick(&self) {
        let mut inner = self.lock();
        if inner.client.is_some() || inner.last_activity.is_none() {
            return;
        }
        if let Some(at) = inner.next_retry
            && Instant::now() < at
        {
            return;
        }
        if self.try_connect(&mut inner) {
            tracing::info!("Discord presence connected; restoring activity");
            if let Err(e) = self.send_current(&mut inner) {
                tracing::debug!("Failed to restore Discord activity: {e}");
            }
        }
    }

    pub fn disconnect(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut inner = self.lock();
        inner.last_activity = None;
        inner.next_retry = None;
        if let Some(mut client) = inner.client.take() {
            client.close()?;
        }
        Ok(())
    }

    pub fn set_activity(
        &self,
        update: ActivityUpdate<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.set_and_deliver(StoredActivity {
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
        })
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

        let name = source.map(|s| format!("Kopuz - on {s}"));
        let buttons = listen_url
            .map(|url| vec![(LISTEN_LABEL, url)])
            .unwrap_or_default();
        self.set_activity(ActivityUpdate {
            details: title,
            state: artist,
            name: name.as_deref(),
            name_in_status: false,
            timestamps: Some(timestamps),
            large_image: cover_url,
            large_text: cover_url.map(|_| album),
            small_image: None,
            small_text: None,
            buttons,
        })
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
        let state = format!("{artist} • Paused");
        let name = source.map(|s| format!("Kopuz - on {s}"));
        let buttons = listen_url
            .map(|url| vec![(LISTEN_LABEL, url)])
            .unwrap_or_default();
        self.set_activity(ActivityUpdate {
            details: title,
            state: &state,
            name: name.as_deref(),
            name_in_status: false,
            timestamps: None,
            large_image: cover_url,
            large_text: cover_url.map(|_| album),
            small_image: None,
            small_text: None,
            buttons,
        })
    }

    pub fn clear_activity(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut inner = self.lock();
        inner.last_activity = None;
        if inner.client.is_some() {
            self.send_current(&mut inner)?;
        }
        Ok(())
    }
}

#[cfg(not(target_os = "android"))]
impl Drop for Presence {
    fn drop(&mut self) {
        let mut inner = self.lock();
        if let Some(mut client) = inner.client.take() {
            let _ = client.close();
        }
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
    use std::sync::mpsc;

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

    fn serve_one(listener: UnixListener, tx: mpsc::Sender<String>) -> std::thread::JoinHandle<()> {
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

    #[test]
    fn reconnects_and_restores_activity() {
        let dir = std::env::temp_dir().join(format!("kopuz-drpc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create socket dir");
        unsafe {
            std::env::remove_var("SNAP");
            for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
                std::env::set_var(key, &dir);
            }
        }

        let presence = Presence::new("test-client-id").expect("offline construction succeeds");
        assert!(presence.lock().client.is_none());
        assert!(
            presence
                .set_now_playing("First Song", "Artist", "Album", 30, 180, None, None, None)
                .is_err()
        );
        assert!(presence.lock().last_activity.is_some());

        let listener = UnixListener::bind(dir.join("discord-ipc-0")).expect("bind fake IPC");
        let (tx, rx) = mpsc::channel();
        let server = serve_one(listener.try_clone().expect("clone listener"), tx.clone());
        presence.lock().next_retry = None;
        presence.tick();
        let payload = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("activity restored after tick");
        assert!(payload.contains("SET_ACTIVITY"));
        assert!(payload.contains("First Song"));
        server.join().expect("server thread");
        assert!(presence.lock().client.is_some());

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
