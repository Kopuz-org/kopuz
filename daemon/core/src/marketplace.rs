//! Shared HTTP policy and bounded fetch for the community marketplaces.

use std::time::Duration;

pub(crate) const INDEX_TTL: Duration = Duration::from_secs(10 * 60);
pub(crate) const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

/// A client that only follows redirects to https, or `None` when it fails to build.
pub(crate) fn client(timeout: Duration, label: &str) -> Option<reqwest::Client> {
    utils::http::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() != "https" {
                attempt.error("a marketplace redirect left https")
            } else if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .inspect_err(|error| tracing::warn!(%error, "the {label} marketplace is unreachable"))
        .ok()
}

/// Read a marketplace document over https or from a `file://` URL, refusing one over `limit` bytes.
pub(crate) async fn fetch(
    http: Option<&reqwest::Client>,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    if let Some(path) = url.strip_prefix("file://") {
        let bytes = tokio::fs::read(path)
            .await
            .map_err(|error| format!("{path}: {error}"))?;
        return match bytes.len() <= limit {
            true => Ok(bytes),
            false => Err(format!("{url} is too large")),
        };
    }
    let parsed = reqwest::Url::parse(url).map_err(|error| format!("{url}: {error}"))?;
    if parsed.scheme() != "https" {
        return Err(format!("{url} is not an https address"));
    }
    let http = http.ok_or("no client to reach the marketplace with")?;
    let mut response = http
        .get(parsed)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("{url} answered {}", response.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| error.without_url().to_string())?
    {
        if body.len() + chunk.len() > limit {
            return Err(format!("{url} is too large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
