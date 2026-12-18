use std::collections::HashMap;
use std::sync::OnceLock;

use ashpd::zbus;
use ashpd::zvariant::Value;
use tokio::sync::{OnceCell, watch};

// GNOME Shell drops an app's notifications as soon as the bus connection that sent the first
// one closes, so every notification goes out on one connection kept for the whole process.
static CONNECTION: OnceCell<zbus::Connection> = OnceCell::const_new();

type Track = (String, String);

pub fn enqueue(runtime: &tokio::runtime::Runtime, title: String, artist: String) {
    // Publish in UI order. Spawning once per skip can reorder even mutex-protected calls.
    static TRACKS: OnceLock<watch::Sender<Track>> = OnceLock::new();
    let tracks = TRACKS.get_or_init(|| {
        let (tx, rx) = watch::channel(Track::default());
        runtime.spawn(deliver(rx, show));
        tx
    });
    tracks.send_replace((title, artist));
}

async fn deliver(
    mut tracks: watch::Receiver<Track>,
    mut notify: impl AsyncFnMut(u32, Track) -> zbus::Result<u32>,
) {
    let mut last = 0;
    while tracks.changed().await.is_ok() {
        let track = tracks.borrow_and_update().clone();
        match notify(last, track).await {
            Ok(id) => last = id,
            Err(error) => tracing::warn!(%error, "could not show track notification"),
        }
    }
}

async fn show(last: u32, (summary, body): Track) -> zbus::Result<u32> {
    let connection = CONNECTION
        .get_or_try_init(zbus::Connection::session)
        .await?;
    let flavor = config::flavor::Flavor::current();
    let desktop = format!("{}.qt", flavor.app_id());
    let hints = HashMap::from([("desktop-entry", Value::from(desktop.as_str()))]);
    let reply = connection
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                flavor.display_name(),
                last,
                "audio-x-generic",
                summary,
                body,
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )
        .await?;
    reply.body().deserialize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn skips_during_notify_replace_only_with_the_latest_track() {
        let (tx, rx) = watch::channel(Track::default());
        let mut sent = Vec::new();
        let track = |name: &str| (name.to_owned(), String::new());
        tx.send_replace(track("first"));
        let mut sender = Some(tx);
        deliver(rx, async |id, song| {
            sent.push((id, song));
            if let Some(tx) = sender.take() {
                for title in ["second", "third", "fourth"] {
                    tx.send_replace(track(title));
                    tokio::task::yield_now().await;
                }
            }
            Ok(42)
        })
        .await;
        assert_eq!(sent, [(0, track("first")), (42, track("fourth"))]);
    }
}
