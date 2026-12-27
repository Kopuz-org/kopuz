//! Content PoToken minting for anonymous and free-account YouTube streaming.
//!
//! Anon googlevideo URLs 403 on deep/seek ranges without a content-bound PO
//! token (Premium sessions are exempt). On desktop it is minted headlessly by
//! `runtime`, self-starting on the first [`mint_content_pot`]. Android has no
//! V8, so its host runs BotGuard in a WebView and registers it through
//! [`hosted::start`]; without one, callers get the token-less degraded path.

use std::sync::OnceLock;

use tokio::sync::{mpsc, oneshot};

pub mod hosted;

#[cfg(not(any(
    target_os = "android",
    all(target_os = "windows", target_arch = "aarch64")
)))]
mod runtime;

/// One mint job: the `video_id` to bind the pot to, and a one-shot for the result.
pub struct MintRequest {
    pub video_id: String,
    /// Negotiate a new integrity token before minting.
    pub fresh: bool,
    pub reply: oneshot::Sender<Result<String, String>>,
}

static MINTER: OnceLock<mpsc::UnboundedSender<MintRequest>> = OnceLock::new();

/// Register the minter channel. A second call is ignored (returns the sender back).
pub fn set_minter(
    tx: mpsc::UnboundedSender<MintRequest>,
) -> Result<(), mpsc::UnboundedSender<MintRequest>> {
    MINTER.set(tx)
}

/// True when PO-token minting is available on this platform (either already
/// registered, or backed by the embedded V8 runtime that starts lazily).
pub fn is_available() -> bool {
    if MINTER.get().is_some() {
        return true;
    }
    #[cfg(not(any(
        target_os = "android",
        all(target_os = "windows", target_arch = "aarch64")
    )))]
    {
        !SPAWN_FAILED.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(any(
        target_os = "android",
        all(target_os = "windows", target_arch = "aarch64")
    ))]
    {
        false
    }
}

#[cfg(not(any(
    target_os = "android",
    all(target_os = "windows", target_arch = "aarch64")
)))]
static SPAWN_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Spawn the BotGuard runtime thread once. Only registers the minter channel
/// after the thread starts so a spawn failure never leaves a dead channel in
/// `MINTER`. No-op on targets without embedded V8.
#[cfg(not(any(
    target_os = "android",
    all(target_os = "windows", target_arch = "aarch64")
)))]
pub fn ensure_started() {
    use std::sync::Once;
    static START: Once = Once::new();
    START.call_once(|| {
        crate::ytmusic::ensure_v8_platform();
        let (tx, rx) = mpsc::unbounded_channel::<MintRequest>();
        match std::thread::Builder::new()
            .name("botguard".into())
            .spawn(move || runtime::run(rx))
        {
            Ok(_) => {
                let _ = set_minter(tx);
            }
            Err(e) => {
                SPAWN_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                tracing::error!(error = %e, "failed to spawn BotGuard runtime thread");
            }
        }
    });
}

#[cfg(any(
    target_os = "android",
    all(target_os = "windows", target_arch = "aarch64")
))]
pub fn ensure_started() {}

#[cfg(all(
    test,
    not(any(
        target_os = "android",
        all(target_os = "windows", target_arch = "aarch64")
    ))
))]
mod tests {

    #[test]
    fn desktop_reports_available_before_first_mint() {
        assert!(super::is_available());
    }

    #[tokio::test]
    #[ignore = "hits live YouTube BotGuard"]
    async fn mints_a_content_pot() {
        let pot = super::mint_content_pot("dQw4w9WgXcQ")
            .await
            .expect("mint should succeed");
        assert!(!pot.is_empty(), "pot must be non-empty");

        let pot2 = super::mint_content_pot("9bZkp7q19f0")
            .await
            .expect("second mint should succeed");
        assert!(!pot2.is_empty());
    }
}

/// Mint a content-bound PO token for `video_id`, booting the runtime on first
/// use. Errors if the minter is unavailable (Android) or the runtime failed.
#[tracing::instrument(name = "yt.mint_pot", fields(video_id = %video_id))]
pub async fn mint_content_pot(video_id: &str) -> Result<String, String> {
    mint(video_id, false).await
}

/// [`mint_content_pot`] from a newly negotiated integrity token. Some
/// negotiations yield a token whose pots googlevideo refuses every time, so a
/// pot that did not lift the gate is not worth minting again from the same one.
pub async fn remint_content_pot(video_id: &str) -> Result<String, String> {
    mint(video_id, true).await
}

async fn mint(video_id: &str, fresh: bool) -> Result<String, String> {
    ensure_started();
    let tx = MINTER
        .get()
        .ok_or_else(|| "PO token minter unavailable on this platform".to_string())?;
    let (reply, rx) = oneshot::channel();
    tx.send(MintRequest {
        video_id: video_id.to_string(),
        fresh,
        reply,
    })
    .map_err(|_| "PO token minter channel closed".to_string())?;

    match tokio::time::timeout(std::time::Duration::from_secs(20), rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("PO token minter dropped the reply".to_string()),
        Err(_) => Err("PO token mint timed out".to_string()),
    }
}
