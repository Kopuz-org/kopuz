//! Boundary conversion from the internal track and output models to wire rows.

use api::{TrackInfo, TrackKind};
use reader::Track;
use server::playback_ref::PlaybackItemRef;

use crate::offline::OfflineIndex;

/// The wire row for a track: sentinel durations become a kind, and the offline and cached flags stand in for the copies' paths.
pub(crate) fn track_info(track: &Track, offline: &OfflineIndex) -> TrackInfo {
    let key = track.id.key().to_string();
    let uid = track.id.uid();
    let item_ref = PlaybackItemRef::from_id(&track.id);
    let radio = track.duration == u64::MAX;
    let cached = item_ref.is_server()
        && item_ref
            .primary_id()
            .is_some_and(|id| offline.cache().contains(id));
    let offline = item_ref
        .primary_id()
        .and_then(|id| offline.present(id))
        .is_some();
    TrackInfo {
        key,
        uid,
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        album_id: track.album_id.clone(),
        duration_ms: (!radio && track.duration > 0).then(|| track.duration.saturating_mul(1000)),
        khz: track.khz,
        bitrate: track.bitrate,
        bit_depth: track.bit_depth,
        track_number: track.track_number,
        disc_number: track.disc_number,
        kind: if radio {
            TrackKind::Radio
        } else {
            TrackKind::Normal
        },
        seekable: !radio,
        offline,
        cached,
        format: track_format(track),
        musicbrainz_release_id: track.musicbrainz_release_id.clone(),
        musicbrainz_recording_id: track.musicbrainz_recording_id.clone(),
        musicbrainz_track_id: track.musicbrainz_track_id.clone(),
        artwork: crate::artwork::track_ref(track),
        credits: credits(track),
        explicit: track.explicit,
        plays: track.plays.clone(),
        counterpart: track
            .counterpart
            .as_deref()
            .map(|counterpart| api::TrackCounterpart {
                key: counterpart.item_id.clone(),
                version: match counterpart.video {
                    true => api::TrackVersion::Video,
                    false => api::TrackVersion::Song,
                },
                duration_ms: counterpart.duration_ms,
            }),
    }
}

/// Every credit in billing order, with the artist it opens where its origin says which that is.
fn credits(track: &Track) -> Vec<api::ArtistCredit> {
    if track.credits.is_empty() {
        let named = match track.artists.is_empty() {
            true => std::slice::from_ref(&track.artist),
            false => track.artists.as_slice(),
        };
        return named
            .iter()
            .filter(|name| !name.trim().is_empty())
            .map(|name| api::ArtistCredit {
                name: name.clone(),
                key: None,
            })
            .collect();
    }
    track
        .credits
        .iter()
        .map(|credit| api::ArtistCredit {
            name: credit.name.clone(),
            key: credit.key.clone(),
        })
        .collect()
}

/// Stamp the credits of rows `source` just listed, so their ids stay its own wherever the rows go next.
pub(crate) fn listed_by<'a>(
    source: &config::Source,
    tracks: impl IntoIterator<Item = &'a mut Track>,
) {
    for credit in tracks
        .into_iter()
        .flat_map(|track| track.credits.iter_mut())
    {
        credit.source = Some(source.clone());
    }
}

/// The container a local file is in, for the badge a row shows. Only the
/// formats the player actually decodes are named; anything else, and every
/// track that came from a service, has none.
fn track_format(track: &Track) -> Option<String> {
    let extension = track
        .id
        .local_path()?
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "mp3" | "flac" | "m4a" | "wav" | "ogg" | "opus" | "mp4" | "mka"
    )
    .then(|| extension.to_uppercase())
}

pub(crate) fn output_kind(kind: player::OutputKind) -> api::OutputKind {
    match kind {
        player::OutputKind::Unknown => api::OutputKind::Unknown,
        player::OutputKind::BuiltIn => api::OutputKind::BuiltIn,
        player::OutputKind::Wired => api::OutputKind::Wired,
        player::OutputKind::Display => api::OutputKind::Display,
        player::OutputKind::Bluetooth => api::OutputKind::Bluetooth,
        player::OutputKind::AirPlay => api::OutputKind::AirPlay,
        player::OutputKind::Network => api::OutputKind::Network,
        player::OutputKind::Virtual => api::OutputKind::Virtual,
        player::OutputKind::Aggregate => api::OutputKind::Aggregate,
        player::OutputKind::Cast => api::OutputKind::Cast,
    }
}

pub(crate) fn output_mode(mode: player::OutputMode) -> api::OutputMode {
    match mode {
        player::OutputMode::Shared => api::OutputMode::Shared,
        player::OutputMode::WasapiExclusive => api::OutputMode::WasapiExclusive,
        player::OutputMode::CoreAudioHog => api::OutputMode::CoreAudioHog,
        player::OutputMode::AlsaHardware => api::OutputMode::AlsaHardware,
        player::OutputMode::AndroidExclusive => api::OutputMode::AndroidExclusive,
    }
}

pub(crate) fn signal_path(path: player::SignalPath) -> api::SignalPath {
    api::SignalPath {
        source_codec: path.source_codec,
        source_sample_rate: path.source_sample_rate,
        source_bit_depth: path.source_bit_depth,
        source_channels: path.source_channels,
        resampled_to: path.resampled_to,
        replay_gain_db: path.replay_gain_db,
        eq_active: path.eq_active,
        channel_mode: path.channel_mode,
        speed: path.speed,
        volume: path.volume,
        output_device: path.output_device,
        output_mode: output_mode(path.output_mode),
        output_sample_rate: path.output_sample_rate,
        output_channels: path.output_channels,
        output_bit_depth: path.output_bit_depth,
        output_format: path.output_format,
        buffer_frames: path.buffer_frames,
        bit_perfect: path.bit_perfect,
    }
}

pub(crate) fn output_route(route: player::OutputRoute) -> api::OutputRoute {
    api::OutputRoute {
        id: route.id,
        name: route.name,
        kind: output_kind(route.kind),
        system_default: route.system_default,
    }
}

#[cfg(test)]
mod tests {
    use super::{credits, listed_by};
    use config::Source;
    use reader::{ArtistCredit, Track, TrackId};

    fn track(credits: Vec<ArtistCredit>) -> Track {
        Track {
            id: TrackId::Server {
                service: config::MusicService::YtMusic,
                item_id: "y-1".into(),
            },
            cover: None,
            album_id: String::new(),
            title: "t".into(),
            artist: "Ada".into(),
            album: String::new(),
            duration: 1,
            khz: 44,
            bitrate: 320,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: vec!["Ada".into()],
            replay_gain: config::ReplayGainInfo::default(),
            counterpart: None,
            credits,
            explicit: false,
            plays: None,
        }
    }

    #[test]
    fn a_credit_listed_but_never_filed_carries_its_key_to_the_wire() {
        let credit = ArtistCredit::linked("Ada", "UC-ada");
        assert_eq!(credit.key.as_deref(), Some("UC-ada"));

        let sent = credits(&track(vec![credit, ArtistCredit::unlinked("Boris")]));

        assert_eq!(sent[0].key.as_deref(), Some("UC-ada"));
        assert_eq!(sent[1].key, None);
    }

    #[test]
    fn a_listed_credit_opens_by_the_id_its_source_issued() {
        let yt = Source::Server("yt-1".into());
        let mut row = track(vec![ArtistCredit::linked("Ada", "UC-ada")]);

        listed_by(&yt, [&mut row]);

        let sent = credits(&row);
        assert_eq!(sent[0].key.as_deref(), Some("UC-ada"));
    }

    /// The persisted queue carries the stamp, so a restart or a source switch never re-keys a row.
    #[test]
    fn a_stamp_survives_the_stored_queue() {
        let yt = Source::Server("yt-1".into());
        let mut row = track(vec![ArtistCredit::linked("Ada", "UC-ada")]);
        listed_by(&yt, [&mut row]);

        let stored = serde_json::to_string(&row).unwrap();
        let restored: Track = serde_json::from_str(&stored).unwrap();

        assert_eq!(credits(&restored), credits(&row));
    }

    #[test]
    fn a_stored_credit_opens_by_the_key_it_is_filed_under() {
        let filed = |credit: ArtistCredit, key: &str| ArtistCredit {
            key: Some(key.into()),
            ..credit
        };
        let row = track(vec![
            filed(ArtistCredit::linked("Ada", "UC-ada"), "UC-ada"),
            filed(ArtistCredit::unlinked("Boris"), "9f2b"),
        ]);

        let sent = credits(&row);

        assert_eq!(sent[0].key.as_deref(), Some("UC-ada"));
        assert_eq!(sent[1].key.as_deref(), Some("9f2b"));
    }

    /// A row that only names its artists still lists them all; there is nothing to open them by.
    #[test]
    fn a_row_without_credits_sends_its_names_unkeyed() {
        let sent = credits(&track(Vec::new()));

        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].name.as_str(), &sent[0].key), ("Ada", &None));
    }
}
