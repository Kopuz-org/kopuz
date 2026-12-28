//! Songs fetched whole ahead of a mix, for the plugins that read audio.
//!
//! ```text
//!  track starts ─▶ fetch_mix_ahead ─▶ the offline cache fetches B, or MixAhead does
//!                                       │ B is on disk
//!                                       ▼
//!                  SessionCmd::MixAheadReady ─▶ prefetch_mix asks the plugins
//!
//!  A streams, no copy ─▶ the load attaches a sink (the offline cache's, else MixAhead's)
//!                         │ the stream is whole: MixAheadReady
//!                         └─ a quarter played and no copy, B has its file: fetch A whole
//! ```

use super::*;
use crate::mix_ahead::Ready;
use server::stream::stream_buffer::CompleteSink;

/// A song streamed without a copy is fetched whole once this share of it has
/// played. A stream fetched in pieces (YouTube) may never be whole by then; one
/// that is whole sooner has landed already. Fixed so the fetch comes late
/// enough for the next song's download to have priority.
const FALLBACK_DIVISOR: u32 = 4;

/// The id the sources know a server song by; `None` for a file or a station.
fn server_item(track: &Track) -> Option<String> {
    let item_ref = PlaybackItemRef::from_id(&track.id);
    item_ref.is_server().then(|| track.id.key().into_owned())
}

impl Session {
    /// Whether a plugin that reads audio would mix, so songs are wanted as files.
    fn mixes_from_files(&self) -> bool {
        self.materializer.plugin_reads_audio()
            && self.settings.playback.smart_crossfade
            && self.settings.playback.crossfade_seconds != 0
            && !self.offline.offline_mode()
            && self.external.is_none()
            && crate::network::cacheable(&self.sources)
    }

    fn mix_ready(&self) -> Ready {
        let tx = self.cmd_tx.clone();
        Box::new(move || {
            let _ = tx.send(SessionCmd::MixAheadReady);
        })
    }

    /// The sink for the stream of the song being loaded: the offline cache's,
    /// which keeps it for good, else one that keeps it for the mix. Either asks
    /// the plugins again once the song is a file.
    pub(super) fn stream_capture(&self, item_id: &str) -> Option<CompleteSink> {
        let cache = self.offline.cache();
        let sink = cache.capture(item_id, self.sources.active.as_str());
        if !self.mixes_from_files() || self.offline.audio_copy(item_id).is_some() {
            return sink;
        }
        let ahead = self.offline.mix_ahead();
        if sink.is_some() {
            ahead.wait_for_playing(cache.clone(), item_id, self.mix_ready());
            return sink;
        }
        ahead.capture(item_id, self.mix_ready())
    }

    /// Fetch the playing song whole when its stream gave no file by the time a
    /// quarter of it has played, once the next song has its own: that
    /// download comes first. Only a pair of files is asked.
    pub(super) fn fetch_playing_ahead(&mut self, position: Duration) {
        let token = self.intent.token();
        if self.mix_ahead_playing_tried == Some(token) {
            return;
        }
        let Some((idx, _)) = self.mix_pair() else {
            return;
        };
        let Some(track) = self.model.current_track() else {
            return;
        };
        if track.duration == 0 || track.duration == u64::MAX {
            return;
        }
        let Some(item_id) = server_item(track) else {
            return;
        };
        if position * FALLBACK_DIVISOR < Duration::from_secs(track.duration)
            || !self.mixes_from_files()
            || self.offline.audio_copy(&item_id).is_some()
            || !self.next_has_file(idx)
        {
            return;
        }
        self.mix_ahead_playing_tried = Some(token);

        self.offline.mix_ahead().fetch(
            crate::offline_cache::PrefetchRequest {
                item_id,
                source_id: self.sources.active.as_str().to_string(),
                source: self.active_source.clone(),
                quality: self.settings.playback.stream_quality,
            },
            self.mix_ready(),
        );
    }

    fn next_has_file(&self, idx: usize) -> bool {
        self.model.track_at(idx).is_some_and(|track| {
            track.id.local_path().is_some() || self.offline.audio_copy(&track.id.key()).is_some()
        })
    }

    /// Whether the plugins that read audio have something to read: both
    /// tracks are files. Without such a plugin there is nothing to wait for.
    pub(super) fn mix_files_ready(&self, next_idx: usize) -> bool {
        if !self.materializer.plugin_reads_audio() {
            return true;
        }
        let has_file = |track: Option<&Track>| {
            track.is_some_and(|track| {
                track.id.local_path().is_some()
                    || self.offline.audio_copy(&track.id.key()).is_some()
            })
        };
        has_file(self.model.current_track()) && has_file(self.model.track_at(next_idx))
    }

    /// Fetch the next remote track whole when a plugin that reads audio would
    /// mix into it, and keep no copy past the playing and the next track.
    pub(super) fn fetch_mix_ahead(&mut self) {
        let ahead = self.offline.mix_ahead().clone();
        let next = self
            .mix_pair()
            .and_then(|(idx, _)| Some((idx, self.model.track_at(idx)?)));
        let next_item = next.and_then(|(_, track)| server_item(track));
        let current_item = self.model.current_track().and_then(server_item);
        // Keep any fading-in/queued track's copy alive even if shuffle is toggled mid-fade.
        let transition_item = self
            .pending_transition
            .as_ref()
            .and_then(|pending| self.model.track_at(pending.to_position))
            .and_then(server_item);
        let kept: Vec<&str> = [&current_item, &next_item, &transition_item]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        ahead.keep(&kept);

        let (Some((idx, track)), Some(item_id)) = (next, next_item.as_deref()) else {
            return;
        };
        if !self.materializer.plugin_reads_audio()
            || self.offline.offline_mode()
            || self.external.is_some()
            || self.sink_for(track).is_some()
            || !crate::network::cacheable(&self.sources)
            || self.offline.audio_copy(item_id).is_some()
        {
            return;
        }

        let tx = self.cmd_tx.clone();
        let ready: Ready = Box::new(move || {
            let _ = tx.send(SessionCmd::MixAheadReady);
        });
        if self.cache_fetches(idx) {
            ahead.wait_for(self.offline.cache().clone(), item_id, ready);
            return;
        }
        ahead.fetch(
            crate::offline_cache::PrefetchRequest {
                item_id: item_id.to_string(),
                source_id: self.sources.active.as_str().to_string(),
                source: self.active_source.clone(),
                quality: self.settings.playback.stream_quality,
            },
            ready,
        );
    }

    /// Whether `prefetch_next` is fetching the track at `idx` into the offline cache.
    fn cache_fetches(&mut self, idx: usize) -> bool {
        let skip = self.settings.playback.skip_explicit;
        let block_ai = self.settings.playback.block_ai_music;
        self.offline.cache().enabled()
            && matches!(
                self.model.peek_next_where(playable(skip, block_ai, None)),
                NextOutcome::Play(next) if next == idx
            )
    }
}
