//! Sources built against plugin API 0.1, the one kopuz 1.0 shipped. Its
//! interface is frozen in `v01/`; what a plugin returns is turned into
//! today's types here.

use crate::bindings::kopuz::plugin::{details, http, log};
use crate::host::State;
use crate::wit;

mod bindings {
    wasmtime::component::bindgen!({
        path: "src/v01",
        world: "source-plugin",
        imports: { default: async },
        exports: { default: async },
    });
}

pub(crate) use bindings::SourcePlugin;
use bindings::kopuz::plugin::{details as old_details, http as old_http, log as old_log, types};

pub(crate) const SOURCE: &str = "kopuz:plugin/source@0.1.0";

/// A 0.1 value as the current interface has it.
pub(crate) trait Modern<T> {
    fn modern(self) -> T;
}

macro_rules! unchanged {
    ($($ty:ty),*) => { $(impl Modern<$ty> for $ty { fn modern(self) -> $ty { self } })* };
}
unchanged!((), bool, u8, u16, u32, u64, f32, String);

impl<T, U: Modern<T>> Modern<Option<T>> for Option<U> {
    fn modern(self) -> Option<T> {
        self.map(U::modern)
    }
}

impl<T, U: Modern<T>> Modern<Vec<T>> for Vec<U> {
    fn modern(self) -> Vec<T> {
        self.into_iter().map(U::modern).collect()
    }
}

impl<T, U: Modern<T>> Modern<Result<T, wit::SourceError>> for Result<U, types::SourceError> {
    fn modern(self) -> Result<T, wit::SourceError> {
        self.map(U::modern).map_err(types::SourceError::modern)
    }
}

/// Records with the same fields, plus what 0.1 had no field for.
macro_rules! records {
    ($($name:ident { $($field:ident),* $(; $new:ident: $value:expr)* })*) => { $(
        impl Modern<wit::$name> for types::$name {
            fn modern(self) -> wit::$name {
                wit::$name { $($field: self.$field.modern(),)* $($new: $value,)* }
            }
        }
    )* };
}

records! {
    AuthSession { access_token, user_id }
    ArtistCredit { name, id }
    ReplayGain { track_gain_db, track_peak, album_gain_db, album_peak }
    Track {
        item_id, cover, album_id, title, artist, album, duration_secs, sample_rate, bitrate_kbps,
        track_number, disc_number, musicbrainz_release_id, musicbrainz_recording_id,
        musicbrainz_track_id, playlist_item_id, artists, credits, replay_gain, explicit;
        play_count: None; last_played: None; rating: None
    }
    Album { id, title, artist, genre, year, cover, artist_id }
    ArtistListing { credit, photo }
    LibrarySnapshot { albums, tracks, artists }
    SearchResults { tracks, albums }
    PlaylistMeta { id, name, image_tag }
    TrackPage { tracks, next; basis: None }
    RemotePlayQueue { tracks, current_id, position_ms, changed_by }
    StreamInfo { url, hls, user_agent, duration_secs, bitrate, content_length, loudness_db }
    StorageQuota { used_bytes, quota_bytes, remaining_bytes }
    Check { step, outcome, detail }
}

macro_rules! enums {
    ($($name:ident { $($case:ident),* })*) => { $(
        impl Modern<wit::$name> for types::$name {
            fn modern(self) -> wit::$name {
                match self { $(Self::$case => wit::$name::$case,)* }
            }
        }
    )* };
}

enums! {
    AuthOutcome { Valid, Expired, Unreachable }
    CheckStep { Reach, Session, SignedInPlayback, AnonymousPlayback, PlaybackToken }
    CheckOutcome { Passed, Failed, Skipped }
}

impl Modern<wit::SourceError> for types::SourceError {
    fn modern(self) -> wit::SourceError {
        match self {
            Self::Unsupported(what) => wit::SourceError::Unsupported(what),
            Self::Connectivity => wit::SourceError::Connectivity,
            Self::Auth => wit::SourceError::Auth,
            Self::InvalidInput(what) => wit::SourceError::InvalidInput(what),
            Self::Backend(what) => wit::SourceError::Backend(what),
        }
    }
}

pub(crate) fn connection(connection: &wit::Connection) -> types::Connection {
    types::Connection {
        service: connection.service.clone(),
        url: connection.url.clone(),
        token: connection.token.clone(),
        user_id: connection.user_id.clone(),
        device_id: connection.device_id.clone(),
        account: connection.account.clone(),
        folders: connection.folders.clone(),
    }
}

pub(crate) fn entry(entry: &wit::PlaylistEntry) -> types::PlaylistEntry {
    types::PlaylistEntry {
        key: entry.key.clone(),
        playlist_item_id: entry.playlist_item_id.clone(),
    }
}

pub(crate) fn entries(entries: &[wit::PlaylistEntry]) -> Vec<types::PlaylistEntry> {
    entries.iter().map(entry).collect()
}

pub(crate) fn quality(quality: wit::StreamQuality) -> types::StreamQuality {
    match quality {
        wit::StreamQuality::Low => types::StreamQuality::Low,
        wit::StreamQuality::Normal => types::StreamQuality::Normal,
        wit::StreamQuality::High => types::StreamQuality::High,
    }
}

impl types::Host for State {}

impl old_http::Host for State {
    async fn send(
        &mut self,
        request: old_http::Request,
    ) -> Result<old_http::Response, old_http::HttpError> {
        let request = http::Request {
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: request.body,
            timeout_ms: request.timeout_ms,
        };
        match http::Host::send(self, request).await {
            Ok(response) => Ok(old_http::Response {
                status: response.status,
                headers: response.headers,
                body: response.body,
            }),
            Err(error) => Err(match error {
                http::HttpError::Denied(why) => old_http::HttpError::Denied(why),
                http::HttpError::Connect(why) => old_http::HttpError::Connect(why),
                http::HttpError::Timeout => old_http::HttpError::Timeout,
                http::HttpError::Other(why) => old_http::HttpError::Other(why),
            }),
        }
    }
}

impl old_log::Host for State {
    async fn log(&mut self, level: old_log::Level, message: String) {
        let level = match level {
            old_log::Level::Trace => log::Level::Trace,
            old_log::Level::Debug => log::Level::Debug,
            old_log::Level::Info => log::Level::Info,
            old_log::Level::Warn => log::Level::Warn,
            old_log::Level::Error => log::Level::Error,
        };
        log::Host::log(self, level, message).await;
    }
}

impl old_details::Host for State {
    async fn bit_depth(&mut self, item_id: String, bits: u8) {
        details::Host::bit_depth(self, item_id, bits).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_page_keeps_its_tracks_and_leaves_newer_fields_empty() {
        let track = types::Track {
            item_id: "1".into(),
            cover: None,
            album_id: "album".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            duration_secs: 60,
            sample_rate: 44_100,
            bitrate_kbps: 320,
            track_number: Some(2),
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: vec!["Artist".into()],
            credits: vec![types::ArtistCredit {
                name: "Artist".into(),
                id: Some("a".into()),
            }],
            replay_gain: types::ReplayGain {
                track_gain_db: Some(-3.0),
                track_peak: None,
                album_gain_db: None,
                album_peak: None,
            },
            explicit: true,
        };
        let page: Result<types::TrackPage, types::SourceError> = Ok(types::TrackPage {
            tracks: vec![track],
            next: Some("2".into()),
        });
        let page: wit::TrackPage = page.modern().unwrap();
        assert_eq!(page.next.as_deref(), Some("2"));
        assert!(page.basis.is_none());
        let track = &page.tracks[0];
        assert_eq!(
            (track.title.as_str(), track.track_number),
            ("Song", Some(2))
        );
        assert_eq!(track.credits[0].id.as_deref(), Some("a"));
        assert_eq!(track.replay_gain.track_gain_db, Some(-3.0));
        assert_eq!((track.play_count, track.rating), (None, None));
    }

    #[test]
    fn an_older_error_keeps_its_meaning() {
        let failed: Result<(), types::SourceError> = Err(types::SourceError::Auth);
        assert!(matches!(
            Modern::<Result<(), wit::SourceError>>::modern(failed),
            Err(wit::SourceError::Auth)
        ));
    }
}
