//! What a plugin may read of a track beyond its listing row: its stated
//! tempo and the file its audio is decoded from.

use std::collections::HashMap;
use std::path::PathBuf;

use api::ApiError;

use super::{LibraryService, db_error};

/// A downloaded copy under a placeholder extension is not audio a decoder can open.
const PLACEHOLDER_EXTENSIONS: [&str; 2] = ["audio", "bin"];

impl LibraryService {
    /// The tempo each key's metadata states, in the order of `keys`; `None` for a key
    /// nothing has or a track with no tempo.
    pub async fn tempos(&self, keys: &[String]) -> Result<Vec<Option<f32>>, ApiError> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let rows = self
            .db
            .tracks_by_keys(&self.query_source(), keys)
            .await
            .map_err(db_error)?;
        let tempo_of: HashMap<String, f32> = rows
            .into_iter()
            .filter_map(|track| Some((track.id.key().into_owned(), track.bpm?)))
            .collect();
        Ok(keys.iter().map(|key| tempo_of.get(key).copied()).collect())
    }

    /// The file holding `key`'s audio here: the track itself, or its downloaded or
    /// cached copy. Reading never marks a cached copy played, unlike playback.
    pub async fn audio_file(&self, key: &str) -> Result<Option<PathBuf>, ApiError> {
        let stored = self
            .db
            .tracks_by_keys(&self.query_source(), &[key.to_string()])
            .await
            .map_err(db_error)?
            .into_iter()
            .next();
        // A catalog track a transition was planned for is not in the database,
        // but its copy fetched ahead is; only keys the daemon registered count.
        let Some(track) = stored.or_else(|| self.transient_track(key)) else {
            return Ok(None);
        };
        if let Some(path) = track.id.local_path() {
            return Ok(Some(path.to_path_buf()));
        }

        let offline = self.offline();
        let item_id = track.id.key();
        let downloaded = offline.present(&item_id).map(PathBuf::from).filter(|path| {
            !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| PLACEHOLDER_EXTENSIONS.contains(&extension))
        });
        Ok(downloaded.or_else(|| offline.cache().path(&item_id)))
    }
}
