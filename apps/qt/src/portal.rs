use std::time::Duration;

use ashpd::desktop::settings::{APPEARANCE_NAMESPACE, Settings};
use ashpd::zvariant::OwnedValue;
use futures_util::StreamExt;
use serde_json::{Map, Value, json};

const INTERFACE: &str = "org.gnome.desktop.interface";
const WM: &str = "org.gnome.desktop.wm.preferences";

// Some GNOME backends only export the named accent. Keep the two keys
// separate so the standard RGB preference wins regardless of ReadAll order.
fn field<'a>(namespace: &str, key: &'a str) -> &'a str {
    match (namespace, key) {
        (INTERFACE, "accent-color") => "gnome-accent",
        _ => key,
    }
}

fn setting(namespace: &str, key: &str, value: &OwnedValue) -> Option<Value> {
    Some(match (namespace, key) {
        (APPEARANCE_NAMESPACE, "color-scheme" | "reduced-motion") => {
            json!(u32::try_from(value).ok()?)
        }
        (APPEARANCE_NAMESPACE, "accent-color") => {
            let (r, g, b) = <(f64, f64, f64)>::try_from(value.try_clone().ok()?).ok()?;
            // Out-of-range triples mean the portal has no accent preference.
            if [r, g, b].iter().all(|v| (0.0..=1.0).contains(v)) {
                json!([r, g, b])
            } else {
                Value::Null
            }
        }
        (INTERFACE, "font-name" | "accent-color" | "icon-theme")
        | (
            WM,
            "button-layout"
            | "action-double-click-titlebar"
            | "action-right-click-titlebar"
            | "action-middle-click-titlebar",
        ) => {
            json!(<&str>::try_from(value).ok()?)
        }
        (INTERFACE, "enable-animations" | "overlay-scrolling") => {
            json!(bool::try_from(value).ok()?)
        }
        (INTERFACE, "text-scaling-factor") => json!(f64::try_from(value).ok()?),
        _ => return None,
    })
}

async fn follow_once(
    last_sent: &mut Option<String>,
    update: &impl Fn(String) -> bool,
) -> ashpd::Result<bool> {
    let portal = Settings::new().await?;
    let mut changes = portal.receive_setting_changed().await?;
    let mut values = Map::new();
    for (group, settings) in portal
        .read_all(&[APPEARANCE_NAMESPACE, INTERFACE, WM])
        .await?
    {
        for (key, value) in settings {
            if let Some(value) = setting(&group, &key, &value) {
                values.insert(field(&group, &key).to_owned(), value);
            }
        }
    }
    let mut state = Value::Object(values);
    let encoded = state.to_string();
    if last_sent.as_deref() != Some(encoded.as_str()) {
        *last_sent = Some(encoded.clone());
        if !update(encoded) {
            return Ok(false);
        }
    }
    while let Some(change) = changes.next().await {
        let key = field(change.namespace(), change.key());
        if let Some(value) = setting(change.namespace(), change.key(), change.value())
            && state[key] != value
        {
            state[key] = value;
            let encoded = state.to_string();
            *last_sent = Some(encoded.clone());
            if !update(encoded) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub async fn follow(update: impl Fn(String) -> bool) {
    const INITIAL_BACKOFF: Duration = Duration::from_secs(2);
    const MAX_BACKOFF: Duration = Duration::from_secs(30);
    let mut backoff = INITIAL_BACKOFF;
    let mut last_sent = None;
    loop {
        match follow_once(&mut last_sent, &update).await {
            Ok(false) => return,
            Ok(true) => {
                backoff = INITIAL_BACKOFF;
                tracing::debug!("desktop settings portal stream closed, reconnecting");
                tokio::time::sleep(backoff).await;
            }
            Err(error) => {
                tracing::debug!(%error, "desktop settings portal unavailable");
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ashpd::zvariant;

    #[test]
    fn portal_types_and_unset_accent() {
        let accent = |rgb| {
            let color = OwnedValue::try_from(zvariant::Value::from(rgb)).unwrap();
            setting(APPEARANCE_NAMESPACE, "accent-color", &color)
        };
        assert_eq!(accent((0.2, 0.6, 1.0)), Some(json!([0.2, 0.6, 1.0])));
        assert_eq!(accent((-1.0, -1.0, -1.0)), Some(Value::Null));
        assert_eq!(
            setting(APPEARANCE_NAMESPACE, "color-scheme", &1u32.into()),
            Some(json!(1))
        );
        assert_eq!(
            setting(INTERFACE, "enable-animations", &false.into()),
            Some(json!(false))
        );
        assert_eq!(setting(WM, "font-name", &false.into()), None);
        let yellow = OwnedValue::try_from(zvariant::Value::from("yellow")).unwrap();
        assert_eq!(
            setting(INTERFACE, "accent-color", &yellow),
            Some(json!("yellow"))
        );
        assert_ne!(
            field(INTERFACE, "accent-color"),
            field(APPEARANCE_NAMESPACE, "accent-color")
        );
    }
}
