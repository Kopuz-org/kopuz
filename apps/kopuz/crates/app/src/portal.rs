//! xdg-desktop-portal requests: a call answers with a handle, and the outcome follows as its `Response` signal.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use zbus::blocking::{Connection, Proxy, connection};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
/// A service that stops answering must not hold its caller for good.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);

type Outcome = (u32, HashMap<String, OwnedValue>);

pub fn session() -> zbus::Result<Connection> {
    connection::Builder::session()?
        .method_timeout(CALL_TIMEOUT)
        .build()
}

pub fn is_sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

/// Call `method`, whose arguments `body` builds around the options, and wait up to `patience`
/// for the outcome; `None` when the portal has not said by then.
pub fn request<B>(
    conn: &Connection,
    interface: &str,
    method: &str,
    mut options: HashMap<&'static str, Value<'static>>,
    body: impl FnOnce(HashMap<&'static str, Value<'static>>) -> B,
    patience: Duration,
) -> zbus::Result<(OwnedObjectPath, Option<Outcome>)>
where
    B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
{
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let token = format!(
        "kopuz_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let sender = conn
        .unique_name()
        .map(|name| request_sender(name.as_str()))
        .unwrap_or_default();
    // Subscribed before the call, since the answer can beat its reply.
    let expected = format!("{PATH}/request/{sender}/{token}");
    let proxy = Proxy::new(
        conn,
        DESTINATION,
        expected,
        "org.freedesktop.portal.Request",
    )?;
    let mut responses = proxy.receive_signal("Response")?;
    options.insert("handle_token", Value::from(token));
    let handle = conn
        .call_method(
            Some(DESTINATION),
            PATH,
            Some(interface),
            method,
            &body(options),
        )?
        .body()
        .deserialize::<OwnedObjectPath>()?;

    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("kopuz-portal".into())
        .spawn(move || {
            if let Some(message) = responses.next()
                && let Ok(outcome) = message.body().deserialize::<Outcome>()
            {
                let _ = tx.send(outcome);
            }
        })?;
    Ok((handle, rx.recv_timeout(patience).ok()))
}

/// The bus name as a request path spells it: `:1.42` is `1_42`.
fn request_sender(unique_name: &str) -> String {
    unique_name.trim_start_matches(':').replace('.', "_")
}

#[cfg(test)]
mod tests {
    use super::request_sender;

    #[test]
    fn a_bus_name_becomes_a_request_path_element() {
        assert_eq!(request_sender(":1.42"), "1_42");
    }
}
