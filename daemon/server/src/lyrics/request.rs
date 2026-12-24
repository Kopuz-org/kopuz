#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsServerAuth {
    pub url: String,
    pub token: Option<String>,
    pub user_id: Option<String>,
}

/// Credentials for the Apple Music lyrics provider. When present, the lyrics
/// chain fetches TTML directly from the Apple Music amp-api instead of falling
/// through to paxsenix. Carried on [`LyricsRequest`] so the provider can run
/// lazily without pre-fetching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppleMusicLyricsAuth {
    pub token: String,
    pub bearer_token: String,
    pub storefront: String,
    pub language: String,
    pub catalog_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsRequest {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration: u64,
    pub track_path: String,
    pub server: Option<LyricsServerAuth>,
    pub prefer_local: bool,
    /// Word-timed lyrics are wanted; a stored line-timed answer is worth asking about again.
    pub prefer_word_sync: bool,
    /// Ordered external lyrics providers to query (defaults to `config::default_lyrics_providers`).
    pub providers: Vec<String>,
    /// Ask the providers even when an answer is cached; the new answer replaces it.
    pub refresh: bool,
    /// Optional Apple Music auth for the lyrics provider. When present and the
    /// track path starts with `applemusic:`, the lyrics chain fetches TTML
    /// directly from the amp-api instead of using the paxsenix proxy.
    pub apple_music_auth: Option<AppleMusicLyricsAuth>,
    /// When the `.lrc` beside the track was written, so an added or edited one is read again.
    pub(super) sidecar_written: Option<u128>,
}

impl LyricsRequest {
    pub fn new(
        artist: impl Into<String>,
        title: impl Into<String>,
        album: impl Into<String>,
        duration: u64,
        track_path: impl Into<String>,
    ) -> Self {
        Self {
            artist: artist.into(),
            title: title.into(),
            album: album.into(),
            duration,
            track_path: track_path.into(),
            server: None,
            prefer_local: false,
            prefer_word_sync: false,
            providers: config::default_lyrics_providers(),
            refresh: false,
            apple_music_auth: None,
            sidecar_written: None,
        }
    }

    pub fn with_server(
        mut self,
        url: Option<&str>,
        token: Option<&str>,
        user_id: Option<&str>,
    ) -> Self {
        self.server = url.map(|url| LyricsServerAuth {
            url: url.to_string(),
            token: token.map(ToString::to_string),
            user_id: user_id.map(ToString::to_string),
        });
        self
    }

    pub fn prefer_local(mut self, value: bool) -> Self {
        self.prefer_local = value;
        self
    }

    pub fn prefer_word_sync(mut self, value: bool) -> Self {
        self.prefer_word_sync = value;
        self
    }

    pub fn providers(mut self, providers: Vec<String>) -> Self {
        self.providers = providers;
        self
    }

    pub fn refresh(mut self) -> Self {
        self.refresh = true;
        self
    }

    pub fn apple_music_auth(mut self, auth: AppleMusicLyricsAuth) -> Self {
        self.apple_music_auth = Some(auth);
        self
    }

    /// Look for an `.lrc` beside a local track, which the cache key then goes by.
    pub fn find_sidecar(mut self) -> Self {
        if !super::is_remote_track(&self.track_path) {
            self.sidecar_written = super::local::sidecar_written(&self.track_path);
        }
        self
    }

    pub fn cache_key(&self) -> String {
        super::lyrics_cache_key(self)
    }
}
