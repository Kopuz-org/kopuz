//! Community themes: the static marketplace index and in-app theme publishing.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use api::{ApiError, CommunityTheme, ThemeCatalog, ThemeSubmission};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// `KOPUZ_THEME_INDEX` overrides it; a `file://` index works for local testing.
pub const DEFAULT_INDEX_URL: &str =
    "https://raw.githubusercontent.com/Kopuz-org/themes/main/index.json";

/// `KOPUZ_THEME_SUBMIT_URL` overrides it; a `file://` path appends to a local index for testing.
pub const DEFAULT_SUBMIT_URL: &str = "https://themes.kopuz.moe/api/themes";

const INDEX_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const MAX_NAME_LEN: usize = 64;
const MAX_AUTHOR_LEN: usize = 64;
const MAX_DESCRIPTION_LEN: usize = 240;
const REQUIRED_VARS: [&str; 3] = ["bg", "text", "accent"];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ThemeIndex {
    #[serde(default = "default_schema")]
    schema: u32,
    #[serde(default)]
    themes: Vec<ThemeListing>,
}

fn default_schema() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ThemeListing {
    id: String,
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    vars: BTreeMap<String, String>,
}

impl From<ThemeListing> for CommunityTheme {
    fn from(value: ThemeListing) -> Self {
        Self {
            id: value.id,
            name: value.name,
            author: value.author,
            description: value.description,
            vars: value.vars,
        }
    }
}

#[derive(Debug, Serialize)]
struct SubmitPayload<'a> {
    name: &'a str,
    author: &'a str,
    description: &'a str,
    vars: &'a BTreeMap<String, String>,
}

pub struct ThemeService {
    index_url: String,
    submit_url: String,
    http: Option<reqwest::Client>,
    index: Mutex<Option<(Instant, Arc<Vec<CommunityTheme>>)>>,
}

impl Default for ThemeService {
    fn default() -> Self {
        Self::new(
            std::env::var("KOPUZ_THEME_INDEX").unwrap_or_else(|_| DEFAULT_INDEX_URL.to_string()),
            std::env::var("KOPUZ_THEME_SUBMIT_URL")
                .unwrap_or_else(|_| DEFAULT_SUBMIT_URL.to_string()),
        )
    }
}

impl ThemeService {
    pub fn new(index_url: String, submit_url: String) -> Self {
        let http = utils::http::builder()
            .timeout(Duration::from_secs(30))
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
            .inspect_err(|error| tracing::warn!(%error, "the theme marketplace is unreachable"))
            .ok();
        Self {
            index_url,
            submit_url,
            http,
            index: Mutex::new(None),
        }
    }

    async fn fetch(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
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
        let http = self
            .http
            .as_ref()
            .ok_or("no client to reach the marketplace with")?;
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

    pub async fn catalog(&self) -> ThemeCatalog {
        let mut cached = self.index.lock().await;
        if let Some((fetched, themes)) = cached.as_ref()
            && fetched.elapsed() < INDEX_TTL
        {
            return ThemeCatalog {
                themes: (**themes).clone(),
                marketplace_error: None,
            };
        }

        match self.fetch(&self.index_url, MAX_INDEX_BYTES).await {
            Ok(bytes) => match serde_json::from_slice::<ThemeIndex>(&bytes) {
                Ok(parsed) if parsed.schema == 1 => {
                    let themes: Vec<CommunityTheme> = parsed
                        .themes
                        .into_iter()
                        .filter(|item| !item.id.trim().is_empty() && !item.name.trim().is_empty())
                        .map(CommunityTheme::from)
                        .collect();
                    *cached = Some((Instant::now(), Arc::new(themes.clone())));
                    ThemeCatalog {
                        themes,
                        marketplace_error: None,
                    }
                }
                Ok(parsed) => ThemeCatalog {
                    themes: Vec::new(),
                    marketplace_error: Some(format!(
                        "theme marketplace index is format {}, which this version of kopuz does not read",
                        parsed.schema
                    )),
                },
                Err(error) => ThemeCatalog {
                    themes: Vec::new(),
                    marketplace_error: Some(format!(
                        "theme marketplace index is not valid: {error}"
                    )),
                },
            },
            Err(error) => {
                tracing::warn!(%error, url = %self.index_url, "theme marketplace unreadable");
                ThemeCatalog {
                    themes: Vec::new(),
                    marketplace_error: Some(error),
                }
            }
        }
    }

    pub async fn submit(&self, submission: ThemeSubmission) -> Result<CommunityTheme, ApiError> {
        let normalized = validate_submission(submission)?;
        let published = if let Some(path) = self.submit_url.strip_prefix("file://") {
            submit_local_file(path, &normalized).await?
        } else {
            self.submit_remote(&normalized).await?
        };
        *self.index.lock().await = None;
        Ok(published)
    }

    async fn submit_remote(
        &self,
        submission: &ThemeSubmission,
    ) -> Result<CommunityTheme, ApiError> {
        let parsed = reqwest::Url::parse(&self.submit_url)
            .map_err(|error| ApiError::invalid_input(format!("invalid submit URL: {error}")))?;
        if parsed.scheme() != "https" {
            return Err(ApiError::invalid_input(
                "theme marketplace submit URL must use https",
            ));
        }
        let http = self
            .http
            .as_ref()
            .ok_or_else(|| ApiError::internal("no client to reach the marketplace with"))?;
        let payload = SubmitPayload {
            name: &submission.name,
            author: &submission.author,
            description: &submission.description,
            vars: &submission.vars,
        };
        let response = http
            .post(parsed)
            .json(&payload)
            .send()
            .await
            .map_err(|error| ApiError::internal(error.without_url().to_string()))?;
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::internal(error.without_url().to_string()))?;
        if !status.is_success() {
            let detail = String::from_utf8_lossy(&body).trim().to_string();
            let message = if detail.is_empty() {
                format!("theme marketplace answered {status}")
            } else {
                format!("theme marketplace answered {status}: {detail}")
            };
            return Err(ApiError::internal(message));
        }
        if let Ok(listing) = serde_json::from_slice::<ThemeListing>(&body)
            && !listing.id.trim().is_empty()
        {
            return Ok(listing.into());
        }
        Ok(CommunityTheme {
            id: slug_for(&submission.name),
            name: submission.name.clone(),
            author: submission.author.clone(),
            description: submission.description.clone(),
            vars: submission.vars.clone(),
        })
    }
}

fn validate_submission(mut submission: ThemeSubmission) -> Result<ThemeSubmission, ApiError> {
    submission.name = submission.name.trim().to_string();
    submission.author = submission.author.trim().to_string();
    submission.description = submission.description.trim().to_string();

    if submission.name.is_empty() {
        return Err(ApiError::invalid_input("theme name is required"));
    }
    if submission.name.chars().count() > MAX_NAME_LEN {
        return Err(ApiError::invalid_input("theme name is too long"));
    }
    if submission.author.is_empty() {
        return Err(ApiError::invalid_input("author name is required"));
    }
    if submission.author.chars().count() > MAX_AUTHOR_LEN {
        return Err(ApiError::invalid_input("author name is too long"));
    }
    if submission.description.chars().count() > MAX_DESCRIPTION_LEN {
        return Err(ApiError::invalid_input("theme description is too long"));
    }
    for required in REQUIRED_VARS {
        if !submission.vars.contains_key(required) {
            return Err(ApiError::invalid_input(format!(
                "theme is missing required color `{required}`"
            )));
        }
    }
    for (key, value) in &submission.vars {
        if !is_hex_color(value) {
            return Err(ApiError::invalid_input(format!(
                "invalid color for `{key}`: `{value}`"
            )));
        }
    }
    Ok(submission)
}

fn is_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn slug_for(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "community-theme".to_string()
    } else {
        slug
    }
}

async fn submit_local_file(
    path: &str,
    submission: &ThemeSubmission,
) -> Result<CommunityTheme, ApiError> {
    let mut index = match tokio::fs::read(path).await {
        Ok(bytes) => serde_json::from_slice::<ThemeIndex>(&bytes)
            .map_err(|error| ApiError::internal(format!("local theme index invalid: {error}")))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => ThemeIndex {
            schema: 1,
            themes: Vec::new(),
        },
        Err(error) => return Err(ApiError::internal(format!("{path}: {error}"))),
    };
    let base = slug_for(&submission.name);
    let mut id = base.clone();
    let mut n = 2u32;
    while index.themes.iter().any(|theme| theme.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let listing = ThemeListing {
        id: id.clone(),
        name: submission.name.clone(),
        author: submission.author.clone(),
        description: submission.description.clone(),
        vars: submission.vars.clone(),
    };
    index.themes.push(listing.clone());
    let encoded =
        serde_json::to_vec_pretty(&index).map_err(|error| ApiError::internal(error.to_string()))?;
    tokio::fs::write(path, encoded)
        .await
        .map_err(|error| ApiError::internal(format!("{path}: {error}")))?;
    Ok(listing.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_vars() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("bg".into(), "#0f0f17".into()),
            ("text".into(), "#e2e2f0".into()),
            ("accent".into(), "#5f8aff".into()),
        ])
    }

    #[test]
    fn rejects_missing_fields_and_invalid_hex() {
        let missing_author = ThemeSubmission {
            name: "Midnight".into(),
            author: " ".into(),
            description: String::new(),
            vars: sample_vars(),
        };
        assert!(validate_submission(missing_author).is_err());

        let mut bad_vars = sample_vars();
        bad_vars.insert("accent".into(), "not-a-color".into());
        let bad_color = ThemeSubmission {
            name: "Midnight".into(),
            author: "alice".into(),
            description: String::new(),
            vars: bad_vars,
        };
        assert!(validate_submission(bad_color).is_err());
    }

    #[tokio::test]
    async fn local_file_submit_and_catalog_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("themes.json");
        let url = format!("file://{}", file.display());
        let service = ThemeService::new(url.clone(), url);

        let created = service
            .submit(ThemeSubmission {
                name: "Ocean Breeze".into(),
                author: "alice".into(),
                description: "Calm blue palette".into(),
                vars: sample_vars(),
            })
            .await
            .unwrap();
        assert_eq!(created.id, "ocean-breeze");

        let catalog = service.catalog().await;
        assert!(catalog.marketplace_error.is_none());
        assert_eq!(catalog.themes.len(), 1);
        assert_eq!(catalog.themes[0], created);
    }
}
