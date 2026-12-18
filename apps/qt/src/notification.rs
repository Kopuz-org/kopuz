use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use ashpd::zbus;
use ashpd::zvariant::Value;
use tokio::sync::OnceCell;

// GNOME Shell drops an app's notifications as soon as the bus connection that sent the first
// one closes, so every notification goes out on one connection kept for the whole process.
static CONNECTION: OnceCell<zbus::Connection> = OnceCell::const_new();
static LAST: AtomicU32 = AtomicU32::new(0);

/// Shows the track notification, replacing the previous one while the server still has it.
pub async fn show(app: &str, summary: &str, body: &str) -> zbus::Result<()> {
    let connection = CONNECTION
        .get_or_try_init(zbus::Connection::session)
        .await?;
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let reply = connection
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                app,
                LAST.load(Ordering::Relaxed),
                "audio-x-generic",
                summary,
                body,
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )
        .await?;
    LAST.store(reply.body().deserialize()?, Ordering::Relaxed);
    Ok(())
}
