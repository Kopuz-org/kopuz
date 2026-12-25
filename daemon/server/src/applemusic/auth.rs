use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use regex::Regex;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Refresh a scraped developer JWT shortly before its `exp` claim elapses so
/// in-flight requests do not race the expiry boundary.
const EXPIRY_SKEW_SECS: u64 = 60;
const SCRAPE_REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const SCRAPE_TOTAL_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
struct CachedToken {
    token: String,
    expires_at: Option<u64>,
}

struct TokenCache {
    current: RwLock<Option<CachedToken>>,
    refresh_lock: tokio::sync::Mutex<()>,
}

impl TokenCache {
    fn new() -> Self {
        Self {
            current: RwLock::new(None),
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    fn get_valid(&self, now_secs: u64) -> Option<String> {
        let guard = self.current.read().ok()?;
        let cached = guard.as_ref()?;
        (!is_expired(cached.expires_at, now_secs)).then(|| cached.token.clone())
    }

    fn get_unexpired(&self, now_secs: u64) -> Option<String> {
        let guard = self.current.read().ok()?;
        let cached = guard.as_ref()?;
        cached
            .expires_at
            .is_none_or(|exp| now_secs < exp)
            .then(|| cached.token.clone())
    }

    fn store(&self, token: String) {
        let expires_at = parse_jwt_exp(&token);
        if let Ok(mut guard) = self.current.write() {
            *guard = Some(CachedToken { token, expires_at });
        }
    }

    fn invalidate(&self, failed_token: &str) {
        if let Ok(mut guard) = self.current.write()
            && guard.as_ref().is_some_and(|c| c.token == failed_token)
        {
            *guard = None;
        }
    }
}

static TOKEN_CACHE: OnceLock<TokenCache> = OnceLock::new();

fn cache() -> &'static TokenCache {
    TOKEN_CACHE.get_or_init(TokenCache::new)
}

fn js_bundle_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/assets/index~[^/]+\.js").expect("valid JS bundle regex"))
}

fn jwt_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"eyJ[A-Za-z0-9\-_]+\.[A-Za-z0-9\-_]+\.[A-Za-z0-9\-_]+")
            .expect("valid JWT regex")
    })
}

/// Extract the numeric `exp` claim (Unix seconds) from a JWT payload, if present.
fn parse_jwt_exp(token: &str) -> Option<u64> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload = parts.next()?;
    let _sig = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let decoded = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    let exp = claims.get("exp")?;
    exp.as_u64().or_else(|| {
        exp.as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v as u64)
    })
}

fn is_expired(expires_at: Option<u64>, now_secs: u64) -> bool {
    expires_at.is_some_and(|exp| now_secs.saturating_add(EXPIRY_SKEW_SECS) >= exp)
}

/// Drop the cached developer JWT if it still matches `failed_token` (for example
/// after an HTTP 401), so the next call scrapes a fresh token without clobbering
/// a token another task already refreshed.
pub fn invalidate_bearer_token(failed_token: &str) {
    tracing::debug!("am.auth: invalidating cached bearer token");
    cache().invalidate(failed_token);
}

fn unix_now_u64() -> u64 {
    u64::try_from(utils::unix_now()).unwrap_or(0)
}

pub async fn get_bearer_token() -> Result<String, String> {
    let cache = cache();
    if let Some(token) = cache.get_valid(unix_now_u64()) {
        tracing::debug!(
            "am.auth: returning cached bearer token (len={})",
            token.len()
        );
        return Ok(token);
    }

    let _refresh = cache.refresh_lock.lock().await;
    if let Some(token) = cache.get_valid(unix_now_u64()) {
        tracing::debug!(
            "am.auth: returning freshly refreshed bearer token (len={})",
            token.len()
        );
        return Ok(token);
    }

    let scraped = tokio::time::timeout(SCRAPE_TOTAL_TIMEOUT, scrape_bearer_token())
        .await
        .map_err(|_| "scrape Apple Music bearer token timed out".to_string())
        .and_then(|res| res);
    let token = match scraped {
        Ok(token) => token,
        Err(err) => {
            // Keep using a cached token that has not yet reached its `exp` claim
            // if a proactive refresh within the skew window fails.
            return cache.get_unexpired(unix_now_u64()).ok_or(err);
        }
    };
    cache.store(token.clone());
    Ok(token)
}

async fn scrape_bearer_token() -> Result<String, String> {
    tracing::debug!("am.auth: scraping bearer token from music.apple.com");

    let client = utils::http::client();
    let resp = client
        .get("https://music.apple.com")
        .timeout(SCRAPE_REQUEST_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .map_err(|e| {
            tracing::warn!("am.auth: fetch music.apple.com failed: {e}");
            format!("fetch music.apple.com: {e}")
        })?;

    tracing::debug!("am.auth: music.apple.com → {}", resp.status());
    let resp = resp.error_for_status().map_err(|e| {
        tracing::warn!("am.auth: music.apple.com returned error status: {e}");
        format!("fetch music.apple.com: {e}")
    })?;

    let body = resp.text().await.map_err(|e| {
        tracing::warn!("am.auth: read body failed: {e}");
        format!("read music.apple.com body: {e}")
    })?;

    tracing::debug!("am.auth: body length={}", body.len());

    let js_path = match js_bundle_regex().find(&body) {
        Some(m) => m.as_str(),
        None => {
            tracing::warn!(
                "am.auth: no index~*.js found in HTML (body_len={})",
                body.len()
            );
            return Err("no index~*.js found on music.apple.com".to_string());
        }
    };

    tracing::debug!("am.auth: found JS bundle path: {js_path}");

    let js_resp = client
        .get(format!("https://music.apple.com{js_path}"))
        .timeout(SCRAPE_REQUEST_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .map_err(|e| {
            tracing::warn!("am.auth: fetch JS bundle failed: {e}");
            format!("fetch JS bundle: {e}")
        })?;

    tracing::debug!("am.auth: JS bundle → {}", js_resp.status());
    let js_resp = js_resp.error_for_status().map_err(|e| {
        tracing::warn!("am.auth: JS bundle returned error status: {e}");
        format!("fetch JS bundle: {e}")
    })?;

    let js_body = js_resp.text().await.map_err(|e| {
        tracing::warn!("am.auth: read JS body failed: {e}");
        format!("read JS bundle: {e}")
    })?;

    tracing::debug!("am.auth: JS bundle length={}", js_body.len());

    let token = match jwt_regex().find(&js_body) {
        Some(m) => m.as_str().to_string(),
        None => {
            tracing::warn!(
                "am.auth: no Bearer JWT found in JS bundle (len={})",
                js_body.len()
            );
            return Err("no Bearer JWT found in JS bundle".to_string());
        }
    };

    tracing::debug!("am.auth: scraped bearer token (len={})", token.len());
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_jwt(payload_json: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(payload_json.as_bytes());
        format!("{header}.{payload}.signature")
    }

    #[test]
    fn parses_jwt_exp_claim() {
        let token = fake_jwt(r#"{"iss":"apple","exp":1800000000}"#);
        assert_eq!(parse_jwt_exp(&token), Some(1_800_000_000));

        let no_exp = fake_jwt(r#"{"iss":"apple"}"#);
        assert_eq!(parse_jwt_exp(&no_exp), None);

        assert_eq!(parse_jwt_exp("not-a-jwt"), None);
        assert_eq!(parse_jwt_exp("a.b.c.d"), None);
        assert_eq!(parse_jwt_exp("a.!!!.c"), None);
    }

    #[test]
    fn expiry_respects_skew_window() {
        assert!(!is_expired(Some(1000), 900));
        assert!(is_expired(Some(1000), 940));
        assert!(is_expired(Some(1000), 1000));
        assert!(is_expired(Some(1000), 1050));
        assert!(!is_expired(None, 1050));
    }

    #[test]
    fn cache_expires_and_invalidates_only_matching_token() {
        let cache = TokenCache::new();
        let old = fake_jwt(r#"{"exp":2000}"#);
        let fresh = fake_jwt(r#"{"exp":5000}"#);

        cache.store(old.clone());
        assert_eq!(cache.get_valid(1500), Some(old.clone()));
        assert_eq!(
            cache.get_valid(1950),
            None,
            "within skew window counts as expired"
        );
        assert_eq!(
            cache.get_unexpired(1950),
            Some(old.clone()),
            "still usable as fallback until exp"
        );
        assert_eq!(cache.get_unexpired(2000), None, "past exp is not usable");

        // Invalidating a different token leaves the cached entry intact.
        cache.invalidate("some-other-token");
        assert_eq!(cache.get_valid(1500), Some(old.clone()));

        // Invalidating the matching token clears it.
        cache.invalidate(&old);
        assert_eq!(cache.get_valid(1500), None);

        // A stale 401 for `old` must not evict `fresh` after another task refreshed it.
        cache.store(fresh.clone());
        cache.invalidate(&old);
        assert_eq!(cache.get_valid(1500), Some(fresh));
    }
}
