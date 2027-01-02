//! Lyrics that survive a restart.
//!
//! The provider chain lives in `utils` and holds an in-process cache; what it
//! cannot do is persist, because the library is the daemon's and a frontend
//! linking SQLite is exactly what the split removed. So the read-through
//! around the fetch is here.
//!
//! A definitive "no words exist" is stored too, with a day's TTL: most of a
//! library has no lyrics anywhere, and without the negative entry every open
//! re-runs the whole provider chain over the network.

use db::CachedLyrics;
use utils::lyrics::Lyrics;

use super::LibraryService;

const NEGATIVE_TTL_SECS: i64 = 24 * 60 * 60;

/// What a stored entry answers: the words, a known absence, or (`None`) nothing still worth trusting.
fn answer(cached: CachedLyrics, now: i64) -> Option<Option<Lyrics>> {
    match cached {
        CachedLyrics::Found(lyrics) => Some(Some(lyrics)),

        CachedLyrics::Missing { at } => {
            (now.saturating_sub(at) < NEGATIVE_TTL_SECS).then_some(None)
        }
    }
}

/// Cache keys a word-sync upgrade has been tried for this run, so a track that has no
/// word timing anywhere is asked about once per start, not on every open.
fn upgrade_tried() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static TRIED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    TRIED.get_or_init(Default::default)
}

#[cfg(test)]
pub(super) fn upgrade_scheduled(cache_key: &str) -> bool {
    upgrade_tried()
        .lock()
        .is_ok_and(|tried| tried.contains(cache_key))
}

impl LibraryService {
    /// Look again, in the background, for word timing a stored line-timed answer lacks; a
    /// better answer replaces it for the next open. At most once per track per run.
    pub(super) fn upgrade_to_word_sync(
        &self,
        cache_key: &str,
        request: server::lyrics::LyricsRequest,
        held: Option<&Lyrics>,
    ) {
        let Some(held) = held
            .filter(|held| !server::lyrics::has_word_timestamps(held))
            .cloned()
        else {
            return;
        };
        let fresh = upgrade_tried().lock().is_ok_and(|mut tried| {
            if tried.len() >= 1024 {
                tried.clear();
            }
            tried.insert(cache_key.to_string())
        });
        if !fresh {
            return;
        }
        let (db, cache_key) = (self.db.clone(), cache_key.to_string());
        let session = self.session.get().cloned();
        tokio::spawn(async move {
            let fetched = server::lyrics::fetch_lyrics_for_request(&request.refresh()).await;
            match fetched.lyrics.filter(server::lyrics::has_word_timestamps) {
                Some(better) => {
                    if let Err(error) = db.cache_lyrics(&cache_key, Some(&better)).await {
                        tracing::debug!(%error, "storing upgraded lyrics failed");
                    }
                    server::lyrics::prime(&cache_key, Some(better));
                    if let Some(session) = session {
                        session.invalidate(api::Table::Lyrics);
                    }
                }
                // The refresh cached what it found; the stored answer stands until a better one.
                None => server::lyrics::prime(&cache_key, Some(held)),
            }
        });
    }

    pub(super) async fn persisted_lyrics(&self, cache_key: &str) -> Option<Option<Lyrics>> {
        let cached = self.db.cached_lyrics(cache_key).await.ok()??;
        answer(cached, utils::unix_now())
    }

    pub(super) async fn persist_lyrics(&self, cache_key: &str, value: &Option<Lyrics>) {
        if let Err(error) = self.db.cache_lyrics(cache_key, value.as_ref()).await {
            tracing::debug!(%error, "storing lyrics failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_miss_reads_back_as_a_known_absence() {
        let now = utils::unix_now();
        assert_eq!(answer(CachedLyrics::Missing { at: now }, now), Some(None));
    }

    #[test]
    fn an_expired_miss_reads_as_nothing_stored_so_the_providers_run_again() {
        let now = utils::unix_now();
        let stale = now - NEGATIVE_TTL_SECS - 1;
        assert_eq!(answer(CachedLyrics::Missing { at: stale }, now), None);
    }

    #[test]
    fn found_words_are_the_answer() {
        let words = Lyrics::Plain("a line".into());
        assert_eq!(
            answer(CachedLyrics::Found(words.clone()), utils::unix_now()),
            Some(Some(words))
        );
    }
}
