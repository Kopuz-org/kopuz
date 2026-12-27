use std::path::PathBuf;
use std::time::Duration;

use config::Browser;

use crate::cookies;

/// Where a sign-in starts. Public because Android drives the same flow through
/// its in-app WebView rather than a spawned browser profile.
pub const SIGNIN_URL: &str = "https://music.apple.com/signin";
/// The cookie the flow is waiting for, on either platform.
pub const TOKEN_COOKIE: &str = "media-user-token";
const COOKIE_DOMAIN: &str = "music.apple.com";
const PROFILE_PREFIX: &str = "am-profile";

pub fn profile_dir(server_id: &str) -> PathBuf {
    cookies::profile_dir(PROFILE_PREFIX, server_id)
}

pub fn delete_profile(server_id: &str) -> std::io::Result<()> {
    cookies::delete_profile(PROFILE_PREFIX, server_id)
}

#[tracing::instrument(name = "am.signin", skip(server_id, signin_timeout), fields(browser = %browser))]
pub async fn launch_signin_and_extract(
    browser: Browser,
    server_id: &str,
    signin_timeout: Duration,
) -> Result<String, String> {
    cookies::launch_signin_and_extract(
        browser,
        server_id,
        PROFILE_PREFIX,
        SIGNIN_URL,
        COOKIE_DOMAIN,
        signin_timeout,
        |cookies| {
            cookies
                .iter()
                .find(|c| c.name == TOKEN_COOKIE && !c.value.is_empty())
                .map(|c| c.value.clone())
        },
    )
    .await
}
