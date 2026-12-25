//! The scrobbling and metadata accounts' credentials, and the AirPlay pairings, which only
//! the daemon ever holds.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, PoisonError, RwLock};

const MUSICBRAINZ_TOKEN: &str = "musicbrainz_token";
const LIBREFM_SESSION_KEY: &str = "librefm_session_key";
/// An integration plugin's answers are stored as `plugin/<id>/<field>`.
const PLUGIN_PREFIX: &str = "plugin/";
/// An AirPlay receiver's pairing is stored as `airplay/<receiver id>`.
const AIRPLAY_PREFIX: &str = "airplay/";
const HUB_ACCESS_TOKEN: &str = "hub/access_token";
const HUB_REFRESH_TOKEN: &str = "hub/refresh_token";
const HUB_ACCESS_EXPIRES_AT: &str = "hub/access_expires_at";
const HUB_USER_ID: &str = "hub/user_id";
const HUB_EMAIL: &str = "hub/email";
const HUB_DISPLAY_NAME: &str = "hub/display_name";
const HUB_DEVICE_ID: &str = "hub/device_id";
const HUB_DEVICE_PUBLIC_KEY: &str = "hub/device_public_key";
const HUB_DEVICE_SECRET_KEY: &str = "hub/device_secret_key";
const HUB_URL: &str = "hub/url";
const HUB_ACCOUNT_KEY: &str = "hub/account_key";
const HUB_ACCOUNT_KEY_USER_ID: &str = "hub/account_key_user_id";

/// One integration plugin's answers, by field key.
pub type PluginAnswers = BTreeMap<String, String>;

/// Kopuzer hub session tokens and persistent device keys; never printed in `Debug`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HubCredentials {
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_at_unix: i64,
    pub user_id: String,
    pub email: String,
    pub display_name: String,
    pub device_id: String,
    pub device_public_key: String,
    pub device_secret_key: String,
    pub url: String,
    /// The end-to-end key, base64url. Kept across sign-out so signing back in
    /// to the same account does not ask for the recovery code again.
    pub account_key: String,
    pub account_key_user_id: String,
}

impl HubCredentials {
    pub fn clear_session(&mut self) {
        self.access_token.clear();
        self.refresh_token.clear();
        self.access_expires_at_unix = 0;
        self.user_id.clear();
        self.email.clear();
        self.display_name.clear();
        self.url.clear();
    }
}

/// Each value is empty while it is unset.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    /// The ListenBrainz user token.
    pub musicbrainz_token: String,
    pub librefm_session_key: String,
    /// Kopuzer hub account session and device key material.
    pub hub: HubCredentials,
    /// Every answer an integration plugin was given, secret or not, by plugin id.
    /// None of it belongs in a settings file, since a secret may sit beside it.
    pub plugins: BTreeMap<String, PluginAnswers>,
    /// The pairing with each AirPlay receiver that asked for a code, as `airplay::Credentials`
    /// text, by receiver id.
    pub airplay: BTreeMap<String, String>,
}

impl Credentials {
    fn from_rows(mut rows: HashMap<String, String>) -> Self {
        let mut take = |key: &str| rows.remove(key).unwrap_or_default();
        let musicbrainz_token = take(MUSICBRAINZ_TOKEN);
        let librefm_session_key = take(LIBREFM_SESSION_KEY);
        let hub = HubCredentials {
            access_token: take(HUB_ACCESS_TOKEN),
            refresh_token: take(HUB_REFRESH_TOKEN),
            access_expires_at_unix: take(HUB_ACCESS_EXPIRES_AT).parse().unwrap_or(0),
            user_id: take(HUB_USER_ID),
            email: take(HUB_EMAIL),
            display_name: take(HUB_DISPLAY_NAME),
            device_id: take(HUB_DEVICE_ID),
            device_public_key: take(HUB_DEVICE_PUBLIC_KEY),
            device_secret_key: take(HUB_DEVICE_SECRET_KEY),
            url: take(HUB_URL),
            account_key: take(HUB_ACCOUNT_KEY),
            account_key_user_id: take(HUB_ACCOUNT_KEY_USER_ID),
        };
        let mut plugins: BTreeMap<String, PluginAnswers> = BTreeMap::new();
        let mut airplay = BTreeMap::new();
        for (key, value) in rows {
            if let Some(receiver) = key.strip_prefix(AIRPLAY_PREFIX) {
                airplay.insert(receiver.to_string(), value);
                continue;
            }
            let Some((id, field)) = key
                .strip_prefix(PLUGIN_PREFIX)
                .and_then(|rest| rest.split_once('/'))
            else {
                continue;
            };
            plugins
                .entry(id.to_string())
                .or_default()
                .insert(field.to_string(), value);
        }
        Self {
            musicbrainz_token,
            librefm_session_key,
            hub,
            plugins,
            airplay,
        }
    }

    /// Each value under the `integration_credentials` key it is stored by.
    fn rows(&self) -> HashMap<String, String> {
        let mut rows = HashMap::from([
            (
                MUSICBRAINZ_TOKEN.to_string(),
                self.musicbrainz_token.clone(),
            ),
            (
                LIBREFM_SESSION_KEY.to_string(),
                self.librefm_session_key.clone(),
            ),
            (HUB_ACCESS_TOKEN.to_string(), self.hub.access_token.clone()),
            (
                HUB_REFRESH_TOKEN.to_string(),
                self.hub.refresh_token.clone(),
            ),
            (
                HUB_ACCESS_EXPIRES_AT.to_string(),
                if self.hub.access_expires_at_unix > 0 {
                    self.hub.access_expires_at_unix.to_string()
                } else {
                    String::new()
                },
            ),
            (HUB_USER_ID.to_string(), self.hub.user_id.clone()),
            (HUB_EMAIL.to_string(), self.hub.email.clone()),
            (HUB_DISPLAY_NAME.to_string(), self.hub.display_name.clone()),
            (HUB_DEVICE_ID.to_string(), self.hub.device_id.clone()),
            (
                HUB_DEVICE_PUBLIC_KEY.to_string(),
                self.hub.device_public_key.clone(),
            ),
            (
                HUB_DEVICE_SECRET_KEY.to_string(),
                self.hub.device_secret_key.clone(),
            ),
            (HUB_URL.to_string(), self.hub.url.clone()),
            (HUB_ACCOUNT_KEY.to_string(), self.hub.account_key.clone()),
            (
                HUB_ACCOUNT_KEY_USER_ID.to_string(),
                self.hub.account_key_user_id.clone(),
            ),
        ]);
        for (id, answers) in &self.plugins {
            for (field, value) in answers {
                rows.insert(format!("{PLUGIN_PREFIX}{id}/{field}"), value.clone());
            }
        }
        for (receiver, pairing) in &self.airplay {
            rows.insert(format!("{AIRPLAY_PREFIX}{receiver}"), pairing.clone());
        }
        rows
    }

    /// What `id` was answered; empty when it never was.
    pub fn plugin(&self, id: &str) -> PluginAnswers {
        self.plugins.get(id).cloned().unwrap_or_default()
    }
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut rows: Vec<_> = self.rows().into_iter().collect();
        rows.sort();
        let mut debug = f.debug_struct("Credentials");
        for (key, value) in &rows {
            debug.field(key, &if value.is_empty() { "unset" } else { "set" });
        }
        debug.finish()
    }
}

/// A cheap handle on the held credentials; every change is stored before it is seen.
#[derive(Clone)]
pub struct CredentialStore {
    db: db::Db,
    held: Arc<RwLock<Credentials>>,
    writer: Arc<tokio::sync::Mutex<()>>,
}

impl CredentialStore {
    pub async fn load(db: &db::Db) -> Result<Self, db::DbError> {
        let held = Credentials::from_rows(db.integration_credentials().await?);
        Ok(Self {
            db: db.clone(),
            held: Arc::new(RwLock::new(held)),
            writer: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    pub fn snapshot(&self) -> Credentials {
        self.held
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Change the credentials, store every value that moved, and hand back the result.
    pub async fn update(
        &self,
        change: impl FnOnce(&mut Credentials),
    ) -> Result<Credentials, db::DbError> {
        let _writing = self.writer.lock().await;
        let before = self.snapshot();
        let mut after = before.clone();
        change(&mut after);
        let changes = credential_changes(&before, &after);
        self.db.set_integration_credentials(&changes).await?;
        *self.held.write().unwrap_or_else(PoisonError::into_inner) = after.clone();
        Ok(after)
    }

    pub async fn clear_hub_session_if(
        &self,
        user_id: &str,
        refresh_token: &str,
    ) -> Result<bool, db::DbError> {
        let _writing = self.writer.lock().await;
        let before = self.snapshot();
        if before.hub.user_id != user_id || before.hub.refresh_token != refresh_token {
            return Ok(false);
        }
        let mut after = before.clone();
        after.hub.clear_session();
        let changes = credential_changes(&before, &after);
        self.db.set_integration_credentials(&changes).await?;
        *self.held.write().unwrap_or_else(PoisonError::into_inner) = after;
        Ok(true)
    }
}

fn credential_changes(before: &Credentials, after: &Credentials) -> Vec<(String, String)> {
    let (old, new) = (before.rows(), after.rows());
    let keys: std::collections::BTreeSet<&str> = old
        .keys()
        .chain(new.keys())
        .map(|key| key.as_ref())
        .collect();
    let mut changes = Vec::new();
    for key in keys {
        let value = new.get(key).map(String::as_str).unwrap_or_default();
        if old.get(key).map(String::as_str).unwrap_or_default() != value {
            changes.push((key.to_string(), value.to_string()));
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_change_is_stored_and_a_cleared_value_is_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("creds.db")).await.expect("db");
        database
            .set_integration_credential("librefm_api_key", "dead")
            .await
            .expect("seed");
        database
            .set_integration_credential("lastfm_session_key", "retired")
            .await
            .expect("seed retired credential");
        let store = CredentialStore::load(&database).await.expect("load");
        assert_eq!(store.snapshot(), Credentials::default());

        store
            .update(|held| {
                held.musicbrainz_token = "key".into();
                held.librefm_session_key = "session".into();
            })
            .await
            .expect("set");
        store
            .update(|held| held.librefm_session_key.clear())
            .await
            .expect("clear");

        let reloaded = CredentialStore::load(&database).await.expect("reload");
        assert_eq!(reloaded.snapshot(), store.snapshot());
        assert_eq!(reloaded.snapshot().musicbrainz_token, "key");
        assert!(reloaded.snapshot().librefm_session_key.is_empty());
        let rows = database.integration_credentials().await.expect("rows");
        assert!(!rows.contains_key("librefm_session_key"));
        assert_eq!(
            rows.get("librefm_api_key").map(String::as_str),
            Some("dead"),
            "a row nothing reads is left alone"
        );
    }

    #[tokio::test]
    async fn a_plugins_answers_are_kept_apart_and_dropped_with_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("creds.db")).await.expect("db");
        let store = CredentialStore::load(&database).await.expect("load");
        store
            .update(|held| {
                held.musicbrainz_token = "key".into();
                let lights = held.plugins.entry("lights".into()).or_default();
                lights.insert("url".into(), "ws://127.0.0.1:12345".into());
                lights.insert("token".into(), "hunter2".into());
                held.plugins
                    .entry("webhook".into())
                    .or_default()
                    .insert("url".into(), "http://hook.test".into());
            })
            .await
            .expect("set");

        let reloaded = CredentialStore::load(&database).await.expect("reload");
        assert_eq!(reloaded.snapshot(), store.snapshot());
        assert_eq!(
            reloaded
                .snapshot()
                .plugin("lights")
                .get("token")
                .map(String::as_str),
            Some("hunter2")
        );

        store
            .update(|held| {
                held.plugins.remove("lights");
            })
            .await
            .expect("clear");
        let rows = database.integration_credentials().await.expect("rows");
        assert!(
            !rows.keys().any(|key| key.starts_with("plugin/lights/")),
            "{rows:?}"
        );
        assert!(rows.contains_key("plugin/webhook/url"));
        assert_eq!(
            rows.get("musicbrainz_token").map(String::as_str),
            Some("key")
        );
    }

    #[tokio::test]
    async fn airplay_pairings_survive_a_reload_and_drop_with_their_receiver() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("creds.db")).await.expect("db");
        let store = CredentialStore::load(&database).await.expect("load");
        store
            .update(|held| {
                held.airplay
                    .insert("AA:BB:CC:00:11:22".into(), "kitchen-pairing".into());
                held.airplay
                    .insert("7E:97:5C:5B:5C:2A".into(), "office-pairing".into());
            })
            .await
            .expect("set");

        let reloaded = CredentialStore::load(&database).await.expect("reload");
        assert_eq!(reloaded.snapshot(), store.snapshot());
        assert_eq!(
            reloaded
                .snapshot()
                .airplay
                .get("AA:BB:CC:00:11:22")
                .map(String::as_str),
            Some("kitchen-pairing")
        );
        assert!(reloaded.snapshot().plugins.is_empty());

        store
            .update(|held| {
                held.airplay.remove("AA:BB:CC:00:11:22");
            })
            .await
            .expect("forget");
        let rows = database.integration_credentials().await.expect("rows");
        assert!(!rows.contains_key("airplay/AA:BB:CC:00:11:22"), "{rows:?}");
        assert!(rows.contains_key("airplay/7E:97:5C:5B:5C:2A"));
    }

    #[test]
    fn debug_never_prints_a_value() {
        let credentials = Credentials {
            musicbrainz_token: "hunter2".into(),
            ..Default::default()
        };
        let rendered = format!("{credentials:?}");
        assert!(!rendered.contains("hunter2"), "{rendered}");
        assert!(
            rendered.contains("musicbrainz_token: \"set\""),
            "{rendered}"
        );
    }
}
