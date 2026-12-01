//! Keeping a source signed in without anyone asking.

use std::sync::Arc;
use std::time::Duration;

use api::CredentialProvision;

use super::{SIGNIN_TIMEOUT, SourceService};

impl SourceService {
    /// Keep a source signed in without anyone asking. YouTube rotates its
    /// cookies and Spotify's tokens expire, and a frontend that had to do
    /// this was a frontend that had to hold the credential.
    pub fn spawn_credential_upkeep(self: &Arc<Self>) {
        let service = self.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(300));
            let mut since_spotify = 0u32;
            let mut since_client_version = 0u32;
            loop {
                ticker.tick().await;
                if service.session.offline().offline_mode() {
                    continue;
                }
                if since_client_version == 0 {
                    service.refresh_ytmusic_client_version().await;
                }
                since_client_version = (since_client_version + 1) % 12;
                service.rotate_ytmusic().await;
                since_spotify += 1;
                if since_spotify >= 6 {
                    since_spotify = 0;
                    service.refresh_spotify().await;
                }
            }
        });
    }

    async fn refresh_ytmusic_client_version(&self) {
        if self.snapshot().await.active_service() != Some(config::MusicService::YtMusic) {
            return;
        }
        if let Err(error) = server::ytmusic::clients::refresh_live_version().await {
            tracing::warn!(%error, "reading the live YouTube Music client version failed; keeping the last one");
        }
    }

    async fn rotate_ytmusic(&self) {
        let Some((cookies, id)) = ytmusic_rotation(&*self.snapshot().await) else {
            return;
        };
        match server::ytmusic::verify_session_keepalive::tick(&cookies).await {
            Ok(Some(rotated)) => {
                let user = server::ytmusic::derive_user_id(&rotated);
                if let Err(error) = self
                    .provision_credentials(CredentialProvision {
                        server_id: id,
                        secret: rotated,
                        user_id: user,
                        browser: None,
                    })
                    .await
                {
                    tracing::warn!(%error, "storing rotated YouTube Music cookies failed");
                }
            }
            Ok(None) => {}
            Err(error) => tracing::debug!(%error, "YouTube Music keepalive failed"),
        }
    }

    async fn refresh_spotify(&self) {
        let sources = self.snapshot().await;
        let Some(server) = sources
            .server
            .as_ref()
            .filter(|server| server.service == config::MusicService::Spotify)
        else {
            return;
        };
        let (Some(packed), Some(id)) = (
            server.access_token.clone(),
            sources.active.server_id().map(str::to_string),
        ) else {
            return;
        };
        match server::spotify::auth::refresh_packed(&packed, server.url.clone()).await {
            Ok(refreshed) if refreshed != packed => {
                if let Err(error) = self
                    .provision_credentials(CredentialProvision {
                        server_id: id,
                        secret: refreshed,
                        user_id: server.user_id.clone(),
                        browser: None,
                    })
                    .await
                {
                    tracing::warn!(%error, "storing the refreshed Spotify token failed");
                }
            }
            Ok(_) => {}
            Err(error) => tracing::debug!(%error, "Spotify token refresh failed"),
        }
    }
}

pub(super) fn ytmusic_rotation(sources: &server::sources::Sources) -> Option<(String, String)> {
    let cookies = sources.server.as_ref()?.ytmusic_cookies()?.to_string();
    let id = sources.active.server_id()?.to_string();
    Some((cookies, id))
}

/// Accept cookies YouTube does not call signed out, else try one keepalive
/// rotation before giving up on them.
pub(super) async fn try_resume_ytmusic(seed: Option<String>) -> Option<String> {
    use server::ytmusic::SessionCheck;
    let cookies = seed?;
    match server::provider::check_ytmusic_session(&cookies).await {
        SessionCheck::Valid => return Some(cookies),
        SessionCheck::Unknown(error) => {
            tracing::warn!(%error, "YouTube Music gave no verdict on the stored session; keeping it");
            return Some(cookies);
        }
        SessionCheck::SignedOut => {}
    }
    let rotated = server::ytmusic::verify_session_keepalive::tick(&cookies)
        .await
        .ok()??;
    server::provider::check_ytmusic_session(&rotated)
        .await
        .is_usable()
        .then_some(rotated)
}

/// Resume from stored cookies, then from the isolated browser profile, and
/// only then force a full sign-in -- which must validate before it is
/// trusted. Skipping the resume steps would demand a password and 2FA on
/// every transient network error. The flag is true when a new sign-in ran.
#[cfg(not(target_os = "android"))]
pub(super) async fn ensure_ytmusic_signed_in(
    stored: Option<String>,
    browser: config::Browser,
    server_id: &str,
    imported: Option<&str>,
) -> Result<(String, bool), String> {
    if let Some(cookies) = try_resume_ytmusic(stored).await {
        return Ok((cookies, false));
    }
    if let Some(cookies) = resume_from_profiles(browser, server_id, imported).await {
        return Ok((cookies, false));
    }
    let cookies = server::ytmusic::isolated_profile::launch_signin_and_extract(
        browser,
        server_id,
        SIGNIN_TIMEOUT,
    )
    .await?;
    match server::provider::check_ytmusic_session(&cookies).await {
        server::ytmusic::SessionCheck::SignedOut => {
            return Err(
                "sign-in finished but YouTube Music still answers as signed out".to_string(),
            );
        }
        server::ytmusic::SessionCheck::Unknown(error) => {
            tracing::warn!(%error, "YouTube Music gave no verdict on the new session; keeping it");
        }
        server::ytmusic::SessionCheck::Valid => {}
    }
    Ok((cookies, true))
}

/// The isolated sign-in profile first, else the imported browser profile.
#[cfg(not(target_os = "android"))]
pub(super) async fn resume_from_profiles(
    browser: config::Browser,
    server_id: &str,
    imported: Option<&str>,
) -> Option<String> {
    let isolated = server::ytmusic::isolated_profile::profile_dir(server_id);
    if isolated.is_dir() {
        let from_profile = server::ytmusic::cookies::extract_from(browser, &isolated)
            .await
            .ok();
        if let Some(cookies) = try_resume_ytmusic(from_profile).await {
            return Some(cookies);
        }
    }
    let scratch = server::cookies::scratch_dir();
    let (_, cookies) = server::ytmusic::browser_sessions::import(imported?, &scratch)
        .await
        .ok()?;
    try_resume_ytmusic(Some(cookies)).await
}
