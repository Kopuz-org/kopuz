//! Songs fetched whole ahead of a mix, for the plugins that read audio.
//!
//! ```text
//!  track starts ─▶ fetch_mix_ahead ─▶ the offline cache fetches B, or MixAhead does
//!                                       │ B is on disk
//!                                       ▼
//!                  SessionCmd::MixAheadReady ─▶ prefetch_mix asks the plugins
//! ```

use super::*;
use crate::mix_ahead::Ready;

/// The id the sources know a server song by; `None` for a file or a station.
fn server_item(track: &Track) -> Option<String> {
    let item_ref = PlaybackItemRef::from_id(&track.id);
    item_ref.is_server().then(|| track.id.key().into_owned())
}

impl Session {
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
        let kept: Vec<&str> = [&current_item, &next_item]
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
        self.offline.cache().enabled()
            && matches!(
                self.model.peek_next_where(playable(skip, None)),
                NextOutcome::Play(next) if next == idx
            )
    }
}
