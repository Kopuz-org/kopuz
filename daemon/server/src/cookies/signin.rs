use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use config::Browser;
use tokio::process::Child;
use tokio::sync::{OwnedMutexGuard, watch};

use super::browser::{
    BrowserBin, browser_candidates, find_browser_bin, in_flatpak, prepare_profile, signin_command,
    spawn_browser, stop_browser,
};
use super::profile::profile_dir;
use super::store::{Cookie, read_cookies};

/// How long the cookies may stay undecryptable before the sign-in gives up.
const UNREADABLE_GRACE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Slot {
    newest: watch::Sender<u64>,
    running: Arc<tokio::sync::Mutex<()>>,
}

/// The right to use a profile. A newer sign-in on the same profile takes it over,
/// so two browsers never share a folder that one of them just wiped.
struct Turn {
    number: u64,
    newest: watch::Receiver<u64>,
    _running: OwnedMutexGuard<()>,
}

impl Turn {
    async fn take(profile: &Path) -> Self {
        static SLOTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Slot>>>> = LazyLock::new(Mutex::default);
        let slot = SLOTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(profile.to_path_buf())
            .or_default()
            .clone();
        let mut number = 0;
        slot.newest.send_modify(|newest| {
            *newest += 1;
            number = *newest;
        });
        Self {
            number,
            newest: slot.newest.subscribe(),
            _running: slot.running.clone().lock_owned().await,
        }
    }

    async fn replaced(&mut self) {
        let number = self.number;
        if self
            .newest
            .wait_for(|newest| *newest > number)
            .await
            .is_err()
        {
            std::future::pending::<()>().await;
        }
    }
}

/// The store has the cookies, but their values do not decrypt.
fn undecryptable(read: &Result<Vec<Cookie>, String>) -> bool {
    match read {
        Ok(cookies) => !cookies.is_empty() && cookies.iter().all(|c| c.value.is_empty()),
        Err(error) => error.contains("decrypt"),
    }
}

/// Wipe the `<prefix>-<server_id>` profile, launch `browser` at `signin_url`,
/// then hand the profile's `domain` cookies to `extract` until it yields the
/// signed-in result. The browser is always stopped before returning.
pub(crate) async fn launch_signin_and_extract<F>(
    browser: Browser,
    server_id: &str,
    prefix: &str,
    signin_url: &str,
    domain: &str,
    signin_timeout: Duration,
    extract: F,
) -> Result<String, String>
where
    F: Fn(&[Cookie]) -> Option<String>,
{
    let profile = profile_dir(prefix, server_id);
    let mut turn = Turn::take(&profile).await;
    tracing::debug!(prefix, url = signin_url, profile = %profile.display(), timeout_s = signin_timeout.as_secs(), "preparing isolated sign-in profile");
    match tokio::fs::remove_dir_all(&profile).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("wipe {prefix}: {e}")),
    }
    tokio::fs::create_dir_all(&profile)
        .await
        .map_err(|e| format!("mkdir {prefix}: {e}"))?;

    for name in ["SingletonLock", "SingletonCookie", "SingletonSocket"] {
        let _ = tokio::fs::remove_file(profile.join(name)).await;
    }

    prepare_profile(browser, &profile);

    let bin = if let Ok(v) = std::env::var("KOPUZ_BROWSER_COMMAND")
        && !v.trim().is_empty()
    {
        tracing::info!("$KOPUZ_BROWSER_COMMAND used to override browser command");
        BrowserBin::from_command_line(&v)
    } else {
        let error = if in_flatpak() {
            format!(
                "{browser} not found on the host (looked for: {}). Install it on the host system, or set $KOPUZ_{}_BIN.",
                browser_candidates(browser).join(", "),
                browser.id().to_uppercase().replace('-', "_")
            )
        } else {
            format!(
                "{browser} not found in PATH (looked for: {}). Install it, or set $KOPUZ_{}_BIN.",
                browser_candidates(browser).join(", "),
                browser.id().to_uppercase().replace('-', "_")
            )
        };
        find_browser_bin(browser, Some(profile.as_path()))
            .await
            .ok_or(error)?
    };
    tracing::info!(%bin, profile = %profile.display(), "launching sign-in browser");
    // No DevTools pipe here: it sets navigator.webdriver, and Google refuses to sign in an automated browser.
    let mut command = signin_command(browser, &bin, &profile, signin_url);
    let mut child = spawn_browser(&mut command).map_err(|e| format!("spawn {bin}: {e}"))?;
    tracing::debug!(%bin, pid = ?child.id(), "browser spawned, waiting for sign-in");

    let wait = SigninWait {
        browser,
        profile: &profile,
        bin: &bin,
        domain,
        timeout: signin_timeout,
    };
    let outcome = tokio::select! {
        outcome = wait_for_signin(&wait, &mut child, &extract) => outcome,
        () = turn.replaced() => Err("A newer sign-in replaced this one.".to_string()),
    };
    stop_browser(&mut child).await;
    outcome
}

/// Fixed inputs for a sign-in wait, shared by both platform strategies.
struct SigninWait<'a> {
    browser: Browser,
    profile: &'a Path,
    bin: &'a BrowserBin,
    domain: &'a str,
    timeout: Duration,
}

/// The store only goes on disk when the browser closes on Windows + Chromium:
/// Chrome buffers the auth cookies in memory until then. Everywhere else the
/// store is readable while the sign-in window is still open.
#[cfg(target_os = "windows")]
fn waits_for_close(browser: Browser) -> bool {
    browser.engine() == config::BrowserEngine::Chromium
}

#[cfg(not(target_os = "windows"))]
fn waits_for_close(_browser: Browser) -> bool {
    false
}

#[cfg(target_os = "windows")]
fn store_held_open(profile: &Path) -> bool {
    super::windows_native::cookie_db_locked(profile)
}

#[cfg(not(target_os = "windows"))]
fn store_held_open(_profile: &Path) -> bool {
    false
}

/// Where the store is only written on close, polling waits until the browser has
/// opened and released it: a fresh empty profile is not "already closed".
async fn wait_for_signin<F>(
    w: &SigninWait<'_>,
    child: &mut Child,
    extract: &F,
) -> Result<String, String>
where
    F: Fn(&[Cookie]) -> Option<String>,
{
    let started = Instant::now();
    let deadline = started + w.timeout;
    let gated = waits_for_close(w.browser);
    let mut saw_browser = false;
    let mut last_extract_err: Option<String> = None;

    let mut child_exited_at: Option<Instant> = None;
    let mut unreadable_since: Option<Instant> = None;
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if Instant::now() > deadline {
            let detail = last_extract_err
                .as_deref()
                .map(|e| format!("; last extract error: {e}"))
                .unwrap_or_default();
            tracing::warn!(
                bin = %w.bin,
                timeout_s = w.timeout.as_secs(),
                exited_early = child_exited_at.is_some(),
                saw_browser,
                "sign-in timed out"
            );
            if gated {
                return Err(format!(
                    "Sign-in not detected within {}s — finish signing in, then close the browser window{detail}",
                    w.timeout.as_secs()
                ));
            }
            let exited_note = child_exited_at
                .map(|_| " — note: the browser exited early (likely detached UI); close all browser windows and try again")
                .unwrap_or_default();
            return Err(format!(
                "Sign-in not detected within {}s{exited_note}{detail}",
                w.timeout.as_secs()
            ));
        }
        if gated {
            if store_held_open(w.profile) {
                saw_browser = true;
                continue;
            }
            if !saw_browser {
                continue;
            }
        } else if child_exited_at.is_none()
            && let Ok(Some(status)) = child.try_wait()
        {
            tracing::debug!(bin = %w.bin, %status, "browser exited — still polling cookies");
            child_exited_at = Some(Instant::now());
        }
        let read = read_cookies(w.browser, w.profile, w.domain).await;
        if !undecryptable(&read) {
            unreadable_since = None;
        } else if unreadable_since.get_or_insert_with(Instant::now).elapsed() > UNREADABLE_GRACE {
            tracing::warn!(bin = %w.bin, "the sign-in cookies cannot be decrypted");
            return Err(format!(
                "Kopuz cannot read the cookies of {}. Choose another browser, such as Firefox, and sign in again.",
                w.browser.label()
            ));
        }
        match read {
            Ok(cookies) => {
                if let Some(value) = extract(&cookies) {
                    tracing::info!(
                        bin = %w.bin,
                        elapsed_ms = started.elapsed().as_millis(),
                        "sign-in detected"
                    );
                    return Ok(value);
                }
            }
            Err(e) => {
                if last_extract_err.as_deref() != Some(e.as_str()) {
                    tracing::trace!(error = %e, "cookie extract not ready yet");
                    last_extract_err = Some(e);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(value: &str) -> Cookie {
        Cookie {
            domain: ".example.test".to_string(),
            name: "token".to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn only_cookies_that_do_not_decrypt_count_as_unreadable() {
        assert!(undecryptable(&Err(
            "decrypt_encrypted_value failed".to_string()
        )));
        assert!(undecryptable(&Ok(vec![cookie("")])));
        assert!(!undecryptable(&Ok(vec![cookie(""), cookie("secret")])));
        assert!(!undecryptable(&Ok(Vec::new())));
        assert!(!undecryptable(&Err("no Cookies database".to_string())));
    }

    #[tokio::test]
    async fn a_newer_sign_in_waits_for_the_older_one_to_let_go() {
        let profile = Path::new("/kopuz-test/turn");
        let mut first = Turn::take(profile).await;
        let second = tokio::spawn(async move { Turn::take(profile).await });
        tokio::time::timeout(Duration::from_secs(5), first.replaced())
            .await
            .expect("the older sign-in hears of the newer one");
        assert!(!second.is_finished());
        drop(first);
        let mut second = second.await.expect("second turn");
        assert!(
            tokio::time::timeout(Duration::from_millis(50), second.replaced())
                .await
                .is_err()
        );
        let _other = Turn::take(Path::new("/kopuz-test/other")).await;
    }
}

/// `KOPUZ_LIVE_BROWSER` picks the browser (Helium otherwise); the profile lives under `target/`.
#[cfg(test)]
mod live {
    use std::path::PathBuf;

    use super::*;
    use crate::cookies::cdp;

    #[tokio::test]
    #[ignore = "opens a real browser"]
    #[allow(clippy::print_stderr)]
    async fn visitor_cookies_come_back_from_the_profile() {
        let id = std::env::var("KOPUZ_LIVE_BROWSER").unwrap_or_else(|_| "helium".to_string());
        let browser = Browser::from_id(&id).expect("a browser kopuz knows");
        let profile = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/live-signin")
            .join(browser.id());
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).expect("profile dir");
        let bin = find_browser_bin(browser, Some(&profile))
            .await
            .expect("browser installed");
        assert!(cdp::pipe_reaches(&bin));

        let mut command = signin_command(browser, &bin, &profile, "https://music.youtube.com/");
        let mut child = spawn_browser(&mut command).expect("spawn");
        let wait = SigninWait {
            browser,
            profile: &profile,
            bin: &bin,
            domain: "youtube.com",
            timeout: Duration::from_secs(60),
        };
        let found = wait_for_signin(&wait, &mut child, &|cookies: &[Cookie]| {
            cookies
                .iter()
                .any(|c| c.name == "VISITOR_INFO1_LIVE" || c.name == "YSC")
                .then(|| {
                    cookies
                        .iter()
                        .map(|c| c.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
        })
        .await;
        let _ = child.kill().await;
        let names = found.expect("visitor cookies");
        eprintln!(
            "live: {} cookies from the profile: {names}",
            browser.label()
        );

        let args = ["--password-store=basic".to_string()];
        let stored = crate::cookies::read_profile_cookies(browser, &profile, "youtube.com", &args)
            .await
            .expect("stored read");
        let names: Vec<_> = stored.iter().map(|c| c.name.as_str()).collect();
        eprintln!(
            "live: {} cookies read from the store: {}",
            browser.label(),
            names.join(", ")
        );
        assert!(!stored.is_empty());
        let _ = std::fs::remove_dir_all(&profile);
    }
}
