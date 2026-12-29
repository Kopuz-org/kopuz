//! Android provider authentication through the app's own login activity.

use config::MusicService;

fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|pair| {
        let (key, value) = pair.trim().split_once('=')?;
        (key == name && !value.is_empty()).then_some(value)
    })
}

fn credential(service: MusicService, header: &str) -> Option<String> {
    match service {
        MusicService::YtMusic => (cookie_value(header, "SAPISID").is_some()
            && cookie_value(header, "SID").is_some())
        .then(|| header.to_string()),
        MusicService::SoundCloud => cookie_value(header, "oauth_token").map(str::to_string),
        MusicService::AppleMusic => cookie_value(header, "media-user-token").map(str::to_string),
        _ => None,
    }
}

#[cfg(target_os = "android")]
static SIGNIN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(target_os = "android")]
struct CloseOnDrop;

#[cfg(target_os = "android")]
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        player::systemint::login_close();
    }
}

#[cfg(target_os = "android")]
pub async fn sign_in(
    service: MusicService,
    url: String,
    device_id: &str,
) -> Result<(String, Option<String>), String> {
    let _lock = SIGNIN
        .try_lock()
        .map_err(|_| "Finish the open sign-in window first")?;
    let _close = CloseOnDrop;

    if service == MusicService::Spotify {
        let opened = std::sync::Arc::new(tokio::sync::Notify::new());
        let mark = opened.clone();
        let closed = async {
            opened.notified().await;
            wait_for_close().await
        };
        let auth = tokio::select! {
            result = server::spotify::auth::authorize_with(url, move |url| {
                player::systemint::login_open(url)?;
                mark.notify_one();
                Ok(())
            }) => result?,
            error = closed => return Err(error),
        };
        return Ok((
            server::spotify::auth::pack_token(&auth.access_token, &auth.refresh_token),
            Some(auth.user_id),
        ));
    }

    if service == MusicService::Plex {
        let token = tokio::select! {
            result = server::plex::signin::authorize_with(&url, device_id, std::time::Duration::from_secs(300), player::systemint::login_open) => result?,
            error = wait_for_close() => return Err(error),
        };
        return Ok((token, None));
    }

    let (sign_in_url, cookie_url) = match service {
        MusicService::YtMusic => (
            server::ytmusic::isolated_profile::SIGNIN_URL,
            "https://music.youtube.com",
        ),
        MusicService::SoundCloud => ("https://soundcloud.com/signin", "https://m.soundcloud.com"),
        MusicService::AppleMusic => (
            server::applemusic::signin::SIGNIN_URL,
            "https://music.apple.com",
        ),
        _ => return Err("This source signs in with a username and password".into()),
    };
    player::systemint::login_open(sign_in_url)?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);
    let secret = tokio::select! {
        result = tokio::time::timeout_at(deadline, async {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;


                if player::systemint::login_is_open()
                    && let Some(header) = player::systemint::login_cookies(cookie_url)
                    && let Some(secret) = credential(service, &header)
                {
                    return secret;
                }
            }
        }) => result.map_err(|_| "Sign-in timed out")?,
        error = wait_for_close() => return Err(error),
    };
    let validate = async {
        match service {
            MusicService::YtMusic => {
                if !server::provider::check_ytmusic_session(&secret)
                    .await
                    .is_usable()
                {
                    return Err(
                        "Sign-in completed but YouTube Music did not accept the session"
                            .to_string(),
                    );
                }
                Ok(server::ytmusic::derive_user_id(&secret))
            }
            MusicService::SoundCloud => Ok(Some(
                server::soundcloud::derive_user_id(&secret)
                    .await
                    .ok_or_else(|| "SoundCloud did not accept the sign-in session".to_string())?,
            )),
            MusicService::AppleMusic => {
                server::applemusic::AppleMusicApi::new(Some(secret.clone()), "us", "en-US")
                    .validate()
                    .await
                    .map_err(|error| {
                        format!("Apple Music did not accept the sign-in session: {error}")
                    })?;
                Ok(Some("me".to_string()))
            }
            _ => Ok(Some("me".to_string())),
        }
    };
    let user = tokio::select! {
        result = tokio::time::timeout_at(deadline, validate) => {
            result.map_err(|_| "Sign-in timed out".to_string())??
        }
        error = wait_for_close() => return Err(error),
    };
    Ok((secret, user))
}

/// Run a plugin's loopback browser sign-in through the in-app WebView, closing it on exit.
#[cfg(target_os = "android")]
pub async fn run_browser<F, Fut, T>(flow: F) -> Result<T, api::ApiError>
where
    F: FnOnce(plugin_host::Opener) -> Fut,
    Fut: std::future::Future<Output = Result<T, api::ApiError>>,
{
    let _lock = SIGNIN.try_lock().map_err(|_| {
        api::ApiError::new(
            api::ErrorCode::Conflict,
            "Finish the open sign-in window first",
        )
    })?;
    let _close = CloseOnDrop;
    run_browser_with(open_on_os_thread, wait_for_close, flow).await
}

/// The plugin asks from its wasm fiber stack, and ART kills the process for JNI made off a real thread's stack.
#[cfg(target_os = "android")]
fn open_on_os_thread(url: &str) -> Result<(), String> {
    let url = url.to_owned();
    std::thread::Builder::new()
        .name("kopuz-signin".into())
        .spawn(move || player::systemint::login_open(&url))
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| "Could not open the sign-in WebView".to_string())?
}

#[cfg(any(target_os = "android", test))]
async fn run_browser_with<F, Fut, T, Open, Wait, WaitFut>(
    open: Open,
    wait: Wait,
    flow: F,
) -> Result<T, api::ApiError>
where
    Open: Fn(&str) -> Result<(), String> + Send + Sync + 'static,
    Wait: FnOnce() -> WaitFut,
    WaitFut: std::future::Future<Output = String>,
    F: FnOnce(plugin_host::Opener) -> Fut,
    Fut: std::future::Future<Output = Result<T, api::ApiError>>,
{
    let opened = std::sync::Arc::new(tokio::sync::Notify::new());
    let mark = opened.clone();
    let opener: plugin_host::Opener = std::sync::Arc::new(move |url: &str| {
        open(url)?;
        mark.notify_one();
        Ok(())
    });
    let closed = async {
        opened.notified().await;
        wait().await
    };
    tokio::select! {
        result = flow(opener) => result,
        error = closed => Err(api::ApiError::new(api::ErrorCode::SourceAuthExpired, error)),
    }
}

#[cfg(target_os = "android")]
async fn wait_for_close() -> String {
    let started = tokio::time::Instant::now();
    let mut seen_open = false;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if player::systemint::login_is_open() {
            seen_open = true;
        } else if seen_open {
            return "The sign-in window was closed".into();
        } else if started.elapsed() >= std::time::Duration::from_secs(10) {
            return "Could not open the sign-in WebView".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_requires_a_complete_session_and_keeps_its_cookie_header() {
        for partial in [
            "SAPISID=one",
            "SID=two",
            "SAPISID=; SID=two",
            "SAPISID=one; SID=",
        ] {
            assert!(credential(MusicService::YtMusic, partial).is_none());
        }
        let header = "SAPISID=one; SID=two; other=three";
        assert_eq!(
            credential(MusicService::YtMusic, header).as_deref(),
            Some(header)
        );
    }

    #[test]
    fn cookie_providers_extract_only_their_own_nonempty_token() {
        let header = "other=ignored; oauth_token=sc=token; media-user-token=am-token";
        assert_eq!(
            credential(MusicService::SoundCloud, header).as_deref(),
            Some("sc=token")
        );
        assert_eq!(
            credential(MusicService::AppleMusic, header).as_deref(),
            Some("am-token")
        );
        assert!(credential(MusicService::AppleMusic, "media-user-token=").is_none());
        assert!(credential(MusicService::SoundCloud, "not_oauth_token=other").is_none());
        assert!(credential(MusicService::Spotify, header).is_none());
    }

    #[tokio::test]
    async fn browser_flow_completes_and_only_cancels_after_opening_webview() {
        let ok = run_browser_with(
            |_| Ok(()),
            || async { std::future::pending::<String>().await },
            |open| async move {
                open("https://accounts.spotify.com/authorize").expect("open");
                Ok::<_, api::ApiError>("stored-cred")
            },
        )
        .await
        .expect("sign-in succeeds");
        assert_eq!(ok, "stored-cred");

        let pre_open = run_browser_with(
            |_| Ok(()),
            || async { "The sign-in window was closed".to_string() },
            |_open| async { Ok::<_, api::ApiError>("no-webview-needed") },
        )
        .await
        .expect("wait_for_close does not fire before open");
        assert_eq!(pre_open, "no-webview-needed");

        let closed = run_browser_with(
            |_| Ok(()),
            || async { "The sign-in window was closed".to_string() },
            |open| async move {
                open("https://accounts.spotify.com/authorize").expect("open");
                std::future::pending::<Result<(), api::ApiError>>().await
            },
        )
        .await
        .expect_err("closing the WebView cancels sign-in");
        assert!(closed.message.contains("closed"), "got: {}", closed.message);
    }
}
