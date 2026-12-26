use super::*;
use crate::*;

pub fn track_filter_to_proto(value: &api::TrackFilter) -> TrackFilter {
    TrackFilter {
        search: value.search.clone(),
        album: value.album.clone(),
        genre: value.genre.clone(),
        favorite: value.favorite,
        sort: track_sort_to_proto(&value.sort) as i32,
        sort_fields: sort_criteria_to_proto(&value.sort),
        downloaded: value.downloaded,
        offline: value.offline,
        year_from: value.year_from.map(u32::from),
        year_to: value.year_to.map(u32::from),
        reverse: value.reverse,
    }
}

pub fn track_filter_from_proto(value: &TrackFilter) -> api::TrackFilter {
    api::TrackFilter {
        search: value.search.clone(),
        album: value.album.clone(),
        genre: value.genre.clone(),
        favorite: value.favorite,
        sort: track_sort_from_proto(value.sort, &value.sort_fields),
        downloaded: value.downloaded,
        offline: value.offline,
        year_from: value.year_from.map(year_from_proto),
        year_to: value.year_to.map(year_from_proto),
        reverse: value.reverse,
    }
}

fn year_from_proto(year: u32) -> u16 {
    year.min(u32::from(u16::MAX)) as u16
}

pub fn album_query_to_proto(value: &api::AlbumQuery) -> AlbumQuery {
    AlbumQuery {
        search: value.search.clone(),
        genre: value.genre.clone(),
        year_from: value.year_from.map(u32::from),
        year_to: value.year_to.map(u32::from),
        artist_key: value.artist_key.clone(),
        downloaded: value.downloaded,
        offline: value.offline,
        ids: value.ids.clone().map(|ids| AlbumIds { ids }),
        sort: value
            .sort
            .iter()
            .map(|sort| AlbumOrder {
                field: album_order_field_to_proto(sort.field) as i32,
                descending: sort.direction == ::config::SortDirection::Desc,
            })
            .collect(),
    }
}

pub fn album_query_from_proto(value: &AlbumQuery) -> api::AlbumQuery {
    api::AlbumQuery {
        search: value.search.clone(),
        genre: value.genre.clone(),
        year_from: value.year_from.map(year_from_proto),
        year_to: value.year_to.map(year_from_proto),
        artist_key: value.artist_key.clone(),
        downloaded: value.downloaded,
        offline: value.offline,
        ids: value.ids.as_ref().map(|ids| ids.ids.clone()),
        sort: value
            .sort
            .iter()
            .map(|sort| ::config::SortCriterion {
                field: album_order_field_from_proto(sort.field),
                direction: if sort.descending {
                    ::config::SortDirection::Desc
                } else {
                    ::config::SortDirection::Asc
                },
            })
            .collect(),
    }
}

pub fn albums_request_to_proto(query: &api::AlbumQuery, page: api::Page) -> AlbumsRequest {
    AlbumsRequest {
        query: Some(album_query_to_proto(query)),
        page: Some(page_to_proto(page)),
    }
}

pub fn artist_query_to_proto(value: &api::ArtistQuery) -> ArtistQuery {
    ArtistQuery {
        search: value.search.clone(),
        downloaded: value.downloaded,
        offline: value.offline,
        sort: value
            .sort
            .iter()
            .map(|sort| ArtistOrder {
                field: artist_order_field_to_proto(sort.field) as i32,
                descending: sort.direction == ::config::SortDirection::Desc,
            })
            .collect(),
    }
}

pub fn artist_query_from_proto(value: &ArtistQuery) -> api::ArtistQuery {
    api::ArtistQuery {
        search: value.search.clone(),
        downloaded: value.downloaded,
        offline: value.offline,
        sort: value
            .sort
            .iter()
            .map(|sort| ::config::SortCriterion {
                field: artist_order_field_from_proto(sort.field),
                direction: if sort.descending {
                    ::config::SortDirection::Desc
                } else {
                    ::config::SortDirection::Asc
                },
            })
            .collect(),
    }
}

pub fn artists_request_to_proto(query: &api::ArtistQuery, page: api::Page) -> ArtistsRequest {
    ArtistsRequest {
        query: Some(artist_query_to_proto(query)),
        page: Some(page_to_proto(page)),
    }
}

pub fn page_to_proto(value: api::Page) -> Page {
    Page {
        offset: value.offset,
        limit: value.limit,
    }
}

pub fn page_from_proto(value: Option<&Page>) -> api::Page {
    let value = value.cloned().unwrap_or_default();
    api::Page {
        offset: value.offset,
        limit: if value.limit == 0 {
            api::DEFAULT_PAGE_LIMIT
        } else {
            value.limit
        },
    }
}

pub fn track_info_to_proto(value: &api::TrackInfo) -> TrackInfo {
    TrackInfo {
        key: value.key.clone(),
        uid: value.uid.clone(),
        title: value.title.clone(),
        artist: value.artist.clone(),
        album: value.album.clone(),
        album_id: value.album_id.clone(),
        duration_ms: value.duration_ms,
        khz: value.khz,
        bitrate: u32::from(value.bitrate),
        bit_depth: u32::from(value.bit_depth),
        track_number: value.track_number,
        disc_number: value.disc_number,
        kind: track_kind_to_proto(value.kind) as i32,
        seekable: value.seekable,
        offline: value.offline,
        cached: value.cached,
        format: value.format.clone(),
        musicbrainz_release_id: value.musicbrainz_release_id.clone(),
        musicbrainz_recording_id: value.musicbrainz_recording_id.clone(),
        musicbrainz_track_id: value.musicbrainz_track_id.clone(),
        artwork: value.artwork.as_ref().map(artwork_ref_to_proto),
        credits: value.credits.iter().map(artist_credit_to_proto).collect(),
        explicit: value.explicit,
        plays: value.plays.clone(),
        counterpart: value
            .counterpart
            .as_ref()
            .map(|counterpart| TrackCounterpart {
                key: counterpart.key.clone(),
                version: track_version_to_proto(counterpart.version) as i32,
                duration_ms: counterpart.duration_ms,
            }),
    }
}

pub fn track_info_from_proto(value: &TrackInfo) -> api::TrackInfo {
    api::TrackInfo {
        key: value.key.clone(),
        uid: value.uid.clone(),
        title: value.title.clone(),
        artist: value.artist.clone(),
        album: value.album.clone(),
        album_id: value.album_id.clone(),
        duration_ms: value.duration_ms,
        khz: value.khz,
        bitrate: value.bitrate.min(u32::from(u16::MAX)) as u16,
        bit_depth: value.bit_depth.min(u32::from(u8::MAX)) as u8,
        track_number: value.track_number,
        disc_number: value.disc_number,
        kind: track_kind_from_proto(value.kind),
        seekable: value.seekable,
        offline: value.offline,
        cached: value.cached,
        format: value.format.clone(),
        musicbrainz_release_id: value.musicbrainz_release_id.clone(),
        musicbrainz_recording_id: value.musicbrainz_recording_id.clone(),
        musicbrainz_track_id: value.musicbrainz_track_id.clone(),
        artwork: value.artwork.as_ref().and_then(artwork_ref_from_proto),
        credits: value.credits.iter().map(artist_credit_from_proto).collect(),
        explicit: value.explicit,
        plays: value.plays.clone(),
        counterpart: value.counterpart.as_ref().and_then(|counterpart| {
            Some(api::TrackCounterpart {
                key: counterpart.key.clone(),
                version: track_version_from_proto(counterpart.version)?,
                duration_ms: counterpart.duration_ms,
            })
        }),
    }
}

pub fn track_page_to_proto(value: &api::TrackPage) -> TrackPage {
    TrackPage {
        total: value.total,
        offset: value.offset,
        items: value.items.iter().map(track_info_to_proto).collect(),
    }
}

pub fn track_page_from_proto(value: &TrackPage) -> api::TrackPage {
    api::TrackPage {
        total: value.total,
        offset: value.offset,
        items: value.items.iter().map(track_info_from_proto).collect(),
    }
}

pub fn lyrics_to_proto(value: &api::LyricsView) -> Lyrics {
    Lyrics {
        plain: value.plain.clone(),
        synced: value
            .synced
            .iter()
            .map(|line| LyricLine {
                start_ms: line.start_ms,
                end_ms: line.end_ms,
                text: line.text.clone(),
                chunks: line
                    .chunks
                    .iter()
                    .map(|chunk| LyricChunk {
                        start_ms: chunk.start_ms,
                        text: chunk.text.clone(),
                    })
                    .collect(),
                parent_line_index: line.parent_line_index,
                background: line.background,
                opposite_turn: line.opposite_turn,
                romanized: line.romanized.clone(),
            })
            .collect(),
        plain_romanized: value
            .plain_romanized
            .iter()
            .map(|reading| reading.clone().unwrap_or_default())
            .collect(),
    }
}

pub fn lyrics_from_proto(value: &Lyrics) -> api::LyricsView {
    api::LyricsView {
        plain: value.plain.clone(),
        synced: value
            .synced
            .iter()
            .map(|line| api::LyricLineView {
                start_ms: line.start_ms,
                end_ms: line.end_ms,
                text: line.text.clone(),
                chunks: line
                    .chunks
                    .iter()
                    .map(|chunk| api::LyricChunkView {
                        start_ms: chunk.start_ms,
                        text: chunk.text.clone(),
                    })
                    .collect(),
                parent_line_index: line.parent_line_index,
                background: line.background,
                opposite_turn: line.opposite_turn,
                romanized: line.romanized.clone(),
            })
            .collect(),
        plain_romanized: value
            .plain_romanized
            .iter()
            .map(|reading| (!reading.is_empty()).then(|| reading.clone()))
            .collect(),
    }
}

pub fn stats_to_proto(value: &api::StatsView) -> Stats {
    Stats {
        listen_counts: value.listen_counts.clone().into_iter().collect(),
        ratings: value
            .ratings
            .iter()
            .map(|(key, stars)| (key.clone(), u32::from(*stars)))
            .collect(),
    }
}

pub fn stats_from_proto(value: &Stats) -> api::StatsView {
    api::StatsView {
        listen_counts: value.listen_counts.clone().into_iter().collect(),
        ratings: value
            .ratings
            .iter()
            .map(|(key, stars)| (key.clone(), u8::try_from(*stars).unwrap_or(u8::MAX)))
            .collect(),
    }
}

fn recap_entry_to_proto(value: &api::RecapEntry) -> RecapEntry {
    RecapEntry {
        key: value.key.clone(),
        title: value.title.clone(),
        subtitle: value.subtitle.clone(),
        plays: value.plays,
        listened_ms: value.listened_ms,
        artwork: value.artwork.as_ref().map(artwork_ref_to_proto),
        source: value.source.clone(),
        source_name: value.source_name.clone(),
    }
}

fn recap_entry_from_proto(value: &RecapEntry) -> api::RecapEntry {
    api::RecapEntry {
        key: value.key.clone(),
        title: value.title.clone(),
        subtitle: value.subtitle.clone(),
        plays: value.plays,
        listened_ms: value.listened_ms,
        artwork: value.artwork.as_ref().and_then(artwork_ref_from_proto),
        source: value.source.clone(),
        source_name: value.source_name.clone(),
    }
}

pub fn recap_period_to_proto(value: api::RecapPeriod) -> RecapPeriod {
    match value {
        api::RecapPeriod::Day => RecapPeriod::Day,
        api::RecapPeriod::Week => RecapPeriod::Week,
        api::RecapPeriod::Month => RecapPeriod::Month,
        api::RecapPeriod::Year => RecapPeriod::Year,
        api::RecapPeriod::AllTime => RecapPeriod::AllTime,
    }
}

pub fn recap_period_from_proto(value: i32) -> api::RecapPeriod {
    match RecapPeriod::try_from(value).unwrap_or(RecapPeriod::Unspecified) {
        RecapPeriod::Day => api::RecapPeriod::Day,
        RecapPeriod::Week => api::RecapPeriod::Week,
        RecapPeriod::Year => api::RecapPeriod::Year,
        RecapPeriod::AllTime => api::RecapPeriod::AllTime,
        RecapPeriod::Month | RecapPeriod::Unspecified => api::RecapPeriod::Month,
    }
}

fn recap_peak_to_proto(value: &api::RecapPeak) -> RecapPeak {
    RecapPeak {
        unit: match value.unit {
            api::RecapUnit::Hour => RecapUnit::Hour,
            api::RecapUnit::Day => RecapUnit::Day,
            api::RecapUnit::Month => RecapUnit::Month,
        } as i32,
        year: value.year.into(),
        month: value.month.into(),
        day: value.day.into(),
        hour: value.hour.into(),
        plays: value.plays,
    }
}

fn recap_peak_from_proto(value: &RecapPeak) -> api::RecapPeak {
    let small = |value: u32| u8::try_from(value).unwrap_or_default();
    api::RecapPeak {
        unit: match RecapUnit::try_from(value.unit).unwrap_or(RecapUnit::Unspecified) {
            RecapUnit::Hour => api::RecapUnit::Hour,
            RecapUnit::Month => api::RecapUnit::Month,
            RecapUnit::Day | RecapUnit::Unspecified => api::RecapUnit::Day,
        },
        year: u16::try_from(value.year).unwrap_or_default(),
        month: small(value.month),
        day: small(value.day),
        hour: small(value.hour),
        plays: value.plays,
    }
}

pub fn listening_recap_to_proto(value: &api::ListeningRecap) -> ListeningRecap {
    let entries = |entries: &[api::RecapEntry]| entries.iter().map(recap_entry_to_proto).collect();
    ListeningRecap {
        period: recap_period_to_proto(value.period) as i32,
        listened_ms: value.listened_ms,
        plays: value.plays,
        tracks: value.tracks,
        artists: value.artists,
        albums: value.albums,
        top_tracks: entries(&value.top_tracks),
        top_artists: entries(&value.top_artists),
        top_albums: entries(&value.top_albums),
        peak: value.peak.as_ref().map(recap_peak_to_proto),
        longest_streak_days: value.longest_streak_days,
        active_days: value.active_days,
        by_hour: value.by_hour.clone(),
        by_weekday: value.by_weekday.clone(),
        timeline: value
            .timeline
            .iter()
            .map(|p| RecapPoint {
                label: p.label.clone(),
                plays: p.plays,
                listened_ms: p.listened_ms,
            })
            .collect(),
        by_source: value
            .by_source
            .iter()
            .map(|s| RecapSourceShare {
                source: s.source.clone(),
                source_name: s.source_name.clone(),
                service: s.service.clone(),
                plays: s.plays,
                listened_ms: s.listened_ms,
            })
            .collect(),
    }
}

pub fn listening_recap_from_proto(value: &ListeningRecap) -> api::ListeningRecap {
    let entries = |entries: &[RecapEntry]| entries.iter().map(recap_entry_from_proto).collect();
    api::ListeningRecap {
        period: recap_period_from_proto(value.period),
        listened_ms: value.listened_ms,
        plays: value.plays,
        tracks: value.tracks,
        artists: value.artists,
        albums: value.albums,
        top_tracks: entries(&value.top_tracks),
        top_artists: entries(&value.top_artists),
        top_albums: entries(&value.top_albums),
        peak: value.peak.as_ref().map(recap_peak_from_proto),
        longest_streak_days: value.longest_streak_days,
        active_days: value.active_days,
        by_hour: value.by_hour.clone(),
        by_weekday: value.by_weekday.clone(),
        timeline: value
            .timeline
            .iter()
            .map(|p| api::RecapPoint {
                label: p.label.clone(),
                plays: p.plays,
                listened_ms: p.listened_ms,
            })
            .collect(),
        by_source: value
            .by_source
            .iter()
            .map(|s| api::RecapSourceShare {
                source: s.source.clone(),
                source_name: s.source_name.clone(),
                service: s.service.clone(),
                plays: s.plays,
                listened_ms: s.listened_ms,
            })
            .collect(),
    }
}

pub fn listen_log_entry_to_proto(value: &api::ListenLogEntry) -> ListenLogEntry {
    ListenLogEntry {
        id: value.id,
        source: value.source.clone(),
        source_name: value.source_name.clone(),
        track_key: value.track_key.clone(),
        title: value.title.clone(),
        artist: value.artist.clone(),
        album: value.album.clone(),
        album_id: value.album_id.clone(),
        duration_ms: value.duration_ms,
        played_at: value.played_at,
        utc_offset: value.utc_offset,
        undated: value.undated,
        origin: value.origin.clone(),
        artwork: value.artwork.as_ref().map(artwork_ref_to_proto),
    }
}

pub fn listen_log_entry_from_proto(value: &ListenLogEntry) -> api::ListenLogEntry {
    api::ListenLogEntry {
        id: value.id,
        source: value.source.clone(),
        source_name: value.source_name.clone(),
        track_key: value.track_key.clone(),
        title: value.title.clone(),
        artist: value.artist.clone(),
        album: value.album.clone(),
        album_id: value.album_id.clone(),
        duration_ms: value.duration_ms,
        played_at: value.played_at,
        utc_offset: value.utc_offset,
        undated: value.undated,
        origin: value.origin.clone(),
        artwork: value.artwork.as_ref().and_then(artwork_ref_from_proto),
    }
}

pub fn artwork_request_to_proto(value: &api::ArtworkRequest) -> ArtworkRequest {
    use artwork_request::Entity;
    let entity = match &value.target {
        api::ArtworkTarget::Track(key) => Entity::Track(key.clone()),
        api::ArtworkTarget::Album(id) => Entity::Album(id.clone()),
        api::ArtworkTarget::Artist(artist) => Entity::ArtistKey(artist.to_string()),
        api::ArtworkTarget::Playlist(id) => Entity::Playlist(id.clone()),
        api::ArtworkTarget::Catalog(id) => Entity::Catalog(id.clone()),
        api::ArtworkTarget::Station(id) => Entity::Station(id.clone()),
        api::ArtworkTarget::Account(id) => Entity::Account(id.clone()),
    };
    ArtworkRequest {
        entity: Some(entity),
        hq: value.hq,
    }
}

pub fn artwork_request_from_proto(value: &ArtworkRequest) -> Option<api::ArtworkRequest> {
    use artwork_request::Entity;
    let target = match value.entity.as_ref()? {
        Entity::Track(key) => api::ArtworkTarget::Track(key.clone()),
        Entity::Album(id) => api::ArtworkTarget::Album(id.clone()),
        Entity::ArtistKey(key) => api::ArtworkTarget::Artist(key.clone()),
        Entity::Playlist(id) => api::ArtworkTarget::Playlist(id.clone()),
        Entity::Catalog(id) => api::ArtworkTarget::Catalog(id.clone()),
        Entity::Station(id) => api::ArtworkTarget::Station(id.clone()),
        Entity::Account(id) => api::ArtworkTarget::Account(id.clone()),
    };
    Some(api::ArtworkRequest {
        target,
        hq: value.hq,
    })
}

pub fn artwork_target_to_proto(value: &api::ArtworkTarget) -> ArtworkTarget {
    use artwork_target::Entity;
    let entity = match value {
        api::ArtworkTarget::Track(key) => Entity::Track(key.clone()),
        api::ArtworkTarget::Album(id) => Entity::Album(id.clone()),
        api::ArtworkTarget::Artist(artist) => Entity::ArtistKey(artist.to_string()),
        api::ArtworkTarget::Playlist(id) => Entity::Playlist(id.clone()),
        api::ArtworkTarget::Catalog(id) => Entity::Catalog(id.clone()),
        api::ArtworkTarget::Station(id) => Entity::Station(id.clone()),
        api::ArtworkTarget::Account(id) => Entity::Account(id.clone()),
    };
    ArtworkTarget {
        entity: Some(entity),
    }
}

pub fn artwork_target_from_proto(value: &ArtworkTarget) -> Option<api::ArtworkTarget> {
    use artwork_target::Entity;
    Some(match value.entity.as_ref()? {
        Entity::Track(key) => api::ArtworkTarget::Track(key.clone()),
        Entity::Album(id) => api::ArtworkTarget::Album(id.clone()),
        Entity::ArtistKey(key) => api::ArtworkTarget::Artist(key.clone()),
        Entity::Playlist(id) => api::ArtworkTarget::Playlist(id.clone()),
        Entity::Catalog(id) => api::ArtworkTarget::Catalog(id.clone()),
        Entity::Station(id) => api::ArtworkTarget::Station(id.clone()),
        Entity::Account(id) => api::ArtworkTarget::Account(id.clone()),
    })
}

pub fn artwork_ref_to_proto(value: &api::ArtworkRef) -> ArtworkRef {
    ArtworkRef {
        target: Some(artwork_target_to_proto(&value.target)),
        version: value.version,
    }
}

/// A ref whose target failed to decode is no ref at all: a client would
/// otherwise ask for artwork it cannot name.
pub fn artwork_ref_from_proto(value: &ArtworkRef) -> Option<api::ArtworkRef> {
    Some(api::ArtworkRef {
        target: artwork_target_from_proto(value.target.as_ref()?)?,
        version: value.version,
    })
}

pub fn album_info_to_proto(value: &api::AlbumInfo) -> AlbumInfo {
    AlbumInfo {
        id: value.id.clone(),
        title: value.title.clone(),
        artist: value.artist.clone(),
        genre: value.genre.clone(),
        year: value.year as u32,
        artist_key: value.artist_key.as_ref().map(ToString::to_string),
        artwork: value.artwork.as_ref().map(artwork_ref_to_proto),
    }
}

pub fn album_info_from_proto(value: &AlbumInfo) -> api::AlbumInfo {
    api::AlbumInfo {
        id: value.id.clone(),
        title: value.title.clone(),
        artist: value.artist.clone(),
        genre: value.genre.clone(),
        year: year_from_proto(value.year),
        artist_key: value.artist_key.clone(),
        artwork: value.artwork.as_ref().and_then(artwork_ref_from_proto),
    }
}

pub fn album_page_to_proto(value: &api::AlbumPage) -> AlbumPage {
    AlbumPage {
        albums: value.albums.iter().map(album_info_to_proto).collect(),
        total: value.total,
    }
}

pub fn album_page_from_proto(value: &AlbumPage) -> api::AlbumPage {
    api::AlbumPage {
        albums: value.albums.iter().map(album_info_from_proto).collect(),
        total: value.total,
    }
}

pub fn artist_info_to_proto(value: &api::ArtistInfo) -> ArtistInfo {
    ArtistInfo {
        key: value.key.to_string(),
        name: value.name.clone(),
        track_count: value.track_count,
        album_count: value.album_count,
        artwork: value.artwork.as_ref().map(artwork_ref_to_proto),
    }
}

pub fn artist_info_from_proto(value: &ArtistInfo) -> api::ArtistInfo {
    api::ArtistInfo {
        key: value.key.clone(),
        name: value.name.clone(),
        track_count: value.track_count,
        album_count: value.album_count,
        artwork: value.artwork.as_ref().and_then(artwork_ref_from_proto),
    }
}

pub fn artist_about_to_proto(value: &api::ArtistInfoView) -> ArtistAbout {
    ArtistAbout {
        biography: value.biography.clone(),
        image: value.image.as_ref().map(artwork_ref_to_proto),
        similar: value
            .similar
            .iter()
            .map(|artist| SimilarArtist {
                name: artist.name.clone(),
                key: artist.key.clone(),
            })
            .collect(),
        link: value.link.clone(),
    }
}

pub fn artist_about_from_proto(value: &ArtistAbout) -> api::ArtistInfoView {
    api::ArtistInfoView {
        biography: value.biography.clone(),
        image: value.image.as_ref().and_then(artwork_ref_from_proto),
        similar: value
            .similar
            .iter()
            .map(|artist| api::SimilarArtist {
                name: artist.name.clone(),
                key: artist.key.clone(),
            })
            .collect(),
        link: value.link.clone(),
    }
}

pub fn artist_page_to_proto(value: &api::ArtistPage) -> ArtistPage {
    ArtistPage {
        artists: value.artists.iter().map(artist_info_to_proto).collect(),
        total: value.total,
    }
}

pub fn artist_page_from_proto(value: &ArtistPage) -> api::ArtistPage {
    api::ArtistPage {
        artists: value.artists.iter().map(artist_info_from_proto).collect(),
        total: value.total,
    }
}

pub fn search_request_to_proto(value: &api::SearchRequest) -> SearchRequest {
    SearchRequest {
        query: value.query.clone(),
        filter: value.filter.clone(),
        continuation: value.continuation.clone(),
    }
}

pub fn search_request_from_proto(value: &SearchRequest) -> api::SearchRequest {
    api::SearchRequest {
        query: value.query.clone(),
        filter: value.filter.clone(),
        continuation: value.continuation.clone(),
    }
}

pub fn search_results_to_proto(value: &api::SearchResults) -> SearchResults {
    SearchResults {
        tracks: value.tracks.iter().map(track_info_to_proto).collect(),
        albums: value.albums.iter().map(album_info_to_proto).collect(),
        shelves: value.shelves.iter().map(catalog_shelf_to_proto).collect(),
        continuation: value.continuation.clone(),
        correction: value.correction.clone(),
    }
}

pub fn search_results_from_proto(value: &SearchResults) -> api::SearchResults {
    api::SearchResults {
        tracks: value.tracks.iter().map(track_info_from_proto).collect(),
        albums: value.albums.iter().map(album_info_from_proto).collect(),
        shelves: value.shelves.iter().map(catalog_shelf_from_proto).collect(),
        continuation: value.continuation.clone(),
        correction: value.correction.clone(),
    }
}

pub fn search_suggestion_to_proto(value: &api::SearchSuggestion) -> SearchSuggestion {
    SearchSuggestion {
        text: value.text.clone(),
        from_history: value.from_history,
        item: value.item.as_ref().map(catalog_item_to_proto),
    }
}

pub fn search_suggestion_from_proto(value: &SearchSuggestion) -> api::SearchSuggestion {
    api::SearchSuggestion {
        text: value.text.clone(),
        from_history: value.from_history,
        item: value.item.as_ref().map(catalog_item_from_proto),
    }
}

pub fn artist_credit_to_proto(value: &api::ArtistCredit) -> ArtistCredit {
    ArtistCredit {
        name: value.name.clone(),
        key: value.key.as_ref().map(ToString::to_string),
    }
}

pub fn artist_credit_from_proto(value: &ArtistCredit) -> api::ArtistCredit {
    api::ArtistCredit {
        name: value.name.clone(),
        key: value.key.clone(),
    }
}

pub fn refresh_artists_to_proto(value: &[String], force: bool) -> RefreshArtistArtworkRequest {
    RefreshArtistArtworkRequest {
        keys: value.to_vec(),
        force,
    }
}

pub fn refresh_artists_from_proto(value: &RefreshArtistArtworkRequest) -> Vec<String> {
    value.keys.clone()
}

pub fn artist_tracks_request_to_proto(artist: &str, page: api::Page) -> ArtistTracksRequest {
    ArtistTracksRequest {
        key: artist.to_string(),
        page: Some(page_to_proto(page)),
    }
}

pub fn artist_detail_to_proto(value: &api::ArtistDetail) -> ArtistDetail {
    ArtistDetail {
        info: Some(artist_info_to_proto(&value.info)),
    }
}

/// A detail without its artist is malformed, and says so rather than naming nobody.
pub fn artist_detail_from_proto(value: &ArtistDetail) -> Option<api::ArtistDetail> {
    Some(api::ArtistDetail {
        info: artist_info_from_proto(value.info.as_ref()?),
    })
}

pub fn letter_index_to_proto(value: &[api::LetterOffset]) -> LetterIndex {
    LetterIndex {
        letters: value
            .iter()
            .map(|entry| LetterOffset {
                letter: entry.letter.to_string(),
                offset: entry.offset,
            })
            .collect(),
    }
}

pub fn letter_index_from_proto(value: &LetterIndex) -> Vec<api::LetterOffset> {
    value
        .letters
        .iter()
        .filter_map(|entry| {
            Some(api::LetterOffset {
                letter: entry.letter.chars().next()?,
                offset: entry.offset,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_index_round_trips_and_skips_empty_letters() {
        let index = vec![
            api::LetterOffset {
                letter: '#',
                offset: 0,
            },
            api::LetterOffset {
                letter: 'B',
                offset: 41,
            },
        ];
        assert_eq!(
            letter_index_from_proto(&letter_index_to_proto(&index)),
            index
        );
        let blank = LetterIndex {
            letters: vec![LetterOffset {
                letter: String::new(),
                offset: 3,
            }],
        };
        assert!(letter_index_from_proto(&blank).is_empty());
    }

    #[test]
    fn a_search_and_its_suggestions_round_trip() {
        let request = api::SearchRequest {
            query: "daft punk".into(),
            filter: Some("songs".into()),
            continuation: Some("search||4qmF".into()),
        };
        assert_eq!(
            request,
            search_request_from_proto(&search_request_to_proto(&request))
        );
        assert_eq!(
            api::SearchRequest::new("q"),
            search_request_from_proto(&search_request_to_proto(&api::SearchRequest::new("q")))
        );

        let results = api::SearchResults {
            shelves: vec![api::CatalogShelf {
                title: "Songs".into(),
                layout: api::ShelfLayout::List,
                search_filter: Some("songs".into()),
                ..Default::default()
            }],
            continuation: Some("next".into()),
            correction: Some("daft punk".into()),
            ..Default::default()
        };
        assert_eq!(
            results,
            search_results_from_proto(&search_results_to_proto(&results))
        );

        for suggestion in [
            api::SearchSuggestion {
                text: "daft punk".into(),
                from_history: true,
                item: None,
            },
            api::SearchSuggestion {
                text: "Daft Punk".into(),
                from_history: false,
                item: Some(api::CatalogItem {
                    kind: api::CatalogItemKind::Artist,
                    id: "UC".into(),
                    title: "Daft Punk".into(),
                    ..Default::default()
                }),
            },
        ] {
            assert_eq!(
                suggestion,
                search_suggestion_from_proto(&search_suggestion_to_proto(&suggestion))
            );
        }
    }

    /// A track row is what every listing renders, down to the file details a
    /// row shows, so all of it has to survive the wire.
    #[test]
    fn a_track_row_round_trips() {
        let track = api::TrackInfo {
            key: "k".into(),
            uid: "local:k".into(),
            title: "t".into(),
            artist: "a".into(),
            album: "al".into(),
            album_id: "al-1".into(),
            duration_ms: Some(223_000),
            khz: 96_000,
            bitrate: 320,
            bit_depth: 24,
            track_number: Some(3),
            disc_number: Some(1),
            kind: api::TrackKind::Normal,
            seekable: true,
            offline: false,
            cached: true,
            format: Some("FLAC".into()),
            musicbrainz_release_id: Some("mbr".into()),
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            artwork: Some(api::ArtworkRef {
                target: api::ArtworkTarget::Track("k".into()),
                version: 9,
            }),
            credits: vec![
                api::ArtistCredit {
                    name: "a".into(),
                    key: Some(String::from("UC-a")),
                },
                api::ArtistCredit {
                    name: "b".into(),
                    key: None,
                },
            ],
            explicit: true,
            plays: Some("1.2B plays".into()),
            counterpart: Some(api::TrackCounterpart {
                key: "dQw4w9WgXcQ".into(),
                version: api::TrackVersion::Video,
                duration_ms: Some(213_000),
            }),
        };
        assert_eq!(track, track_info_from_proto(&track_info_to_proto(&track)));
    }

    #[test]
    fn artist_info_round_trips() {
        let info = api::ArtistInfoView {
            biography: Some("Plays jazz.".into()),
            image: Some(api::ArtworkRef::new(
                api::ArtworkTarget::Catalog("artist-info:ar-1".into()),
                7,
            )),
            similar: vec![
                api::SimilarArtist {
                    name: "Boris".into(),
                    key: Some("ar-2".into()),
                },
                api::SimilarArtist {
                    name: "Nobody".into(),
                    key: None,
                },
            ],
            link: Some("https://www.last.fm/music/Ada".into()),
        };
        assert_eq!(info, artist_about_from_proto(&artist_about_to_proto(&info)));
        let bare = api::ArtistInfoView::default();
        assert_eq!(bare, artist_about_from_proto(&artist_about_to_proto(&bare)));
    }

    #[test]
    fn stats_carry_play_counts_and_star_ratings() {
        let stats = api::StatsView {
            listen_counts: [("local:a".to_string(), 7)].into(),
            ratings: [("a".to_string(), 5), ("b".to_string(), 1)].into(),
        };
        assert_eq!(stats, stats_from_proto(&stats_to_proto(&stats)));
    }

    #[test]
    fn a_counterpart_of_no_version_is_dropped() {
        let mut wire = track_info_to_proto(&api::TrackInfo::default());
        wire.counterpart = Some(TrackCounterpart {
            key: "x".into(),
            version: TrackVersion::Unspecified as i32,
            duration_ms: None,
        });
        assert_eq!(track_info_from_proto(&wire).counterpart, None);
    }

    #[test]
    fn every_artist_reference_carries_its_key_across() {
        let key = String::from("ar-1");
        let target = api::ArtworkTarget::Artist(key.clone());
        assert_eq!(
            artwork_target_from_proto(&artwork_target_to_proto(&target)),
            Some(target)
        );
        let keys = [key.clone(), String::from("5f0c1e2d9a8b4c3d")];
        assert_eq!(
            refresh_artists_from_proto(&refresh_artists_to_proto(&keys, false)),
            keys
        );

        let detail = api::ArtistDetail {
            info: api::ArtistInfo {
                key,
                name: "Ada".into(),
                track_count: 2,
                album_count: 1,
                artwork: None,
            },
        };
        assert_eq!(
            artist_detail_from_proto(&artist_detail_to_proto(&detail)),
            Some(detail)
        );
    }

    #[test]
    fn a_track_filter_round_trips_every_field() {
        let filter = api::TrackFilter {
            search: Some("s".into()),
            album: Some("al-1".into()),
            genre: Some("Rock".into()),
            favorite: Some(false),
            sort: api::TrackSort::Fields(vec![::config::SortCriterion::new(
                ::config::TrackSortField::Duration,
                ::config::SortDirection::Desc,
            )]),
            downloaded: Some(true),
            offline: Some(false),
            year_from: Some(1990),
            year_to: Some(1999),
            reverse: true,
        };
        assert_eq!(
            track_filter_from_proto(&track_filter_to_proto(&filter)),
            filter
        );
        let plain = api::TrackFilter::default();
        assert_eq!(
            track_filter_from_proto(&track_filter_to_proto(&plain)),
            plain,
            "an absent bound stays absent rather than becoming year 0"
        );
    }

    #[test]
    fn an_album_query_round_trips_every_field() {
        let query = api::AlbumQuery {
            search: Some("alp".into()),
            genre: Some("Rock".into()),
            year_from: Some(1990),
            year_to: Some(2005),
            artist_key: Some("ar-1".into()),
            downloaded: Some(true),
            offline: Some(false),
            ids: Some(vec!["a1".into(), "a2".into()]),
            sort: vec![
                ::config::SortCriterion::new(
                    ::config::AlbumSortField::RecentlyAdded,
                    ::config::SortDirection::Desc,
                ),
                ::config::SortCriterion::new(
                    ::config::AlbumSortField::Title,
                    ::config::SortDirection::Asc,
                ),
            ],
        };
        assert_eq!(album_query_from_proto(&album_query_to_proto(&query)), query);
        let sent = albums_request_to_proto(
            &query,
            api::Page {
                offset: 3,
                limit: 7,
            },
        );
        assert_eq!(
            sent.query.as_ref().map(album_query_from_proto),
            Some(query),
            "the query rides the request beside its page"
        );
        assert_eq!(page_from_proto(sent.page.as_ref()).offset, 3);
        assert_eq!(
            album_query_from_proto(&AlbumQuery::default()),
            api::AlbumQuery::default(),
            "an empty query lists everything"
        );
        let none = api::AlbumQuery {
            ids: Some(Vec::new()),
            ..Default::default()
        };
        assert_eq!(
            album_query_from_proto(&album_query_to_proto(&none)),
            none,
            "an empty id list still selects nothing"
        );
    }

    #[test]
    fn an_artist_query_round_trips_every_field() {
        let query = api::ArtistQuery {
            search: Some("ada".into()),
            downloaded: Some(false),
            offline: Some(true),
            sort: vec![
                ::config::SortCriterion::new(
                    ::config::ArtistSortField::Albums,
                    ::config::SortDirection::Desc,
                ),
                ::config::SortCriterion::new(
                    ::config::ArtistSortField::Name,
                    ::config::SortDirection::Asc,
                ),
            ],
        };
        assert_eq!(
            artist_query_from_proto(&artist_query_to_proto(&query)),
            query
        );
        let sent = artists_request_to_proto(
            &query,
            api::Page {
                offset: 1,
                limit: 2,
            },
        );
        assert_eq!(
            sent.query.as_ref().map(artist_query_from_proto),
            Some(query)
        );
        assert_eq!(page_from_proto(sent.page.as_ref()).limit, 2);
    }

    #[test]
    fn an_artist_row_carries_its_album_count() {
        let artist = api::ArtistInfo {
            key: "ar-1".into(),
            name: "Ada".into(),
            track_count: 9,
            album_count: 4,
            artwork: None,
        };
        assert_eq!(
            artist_info_from_proto(&artist_info_to_proto(&artist)),
            artist
        );
    }

    #[test]
    fn a_detail_naming_no_artist_is_malformed() {
        let sent = ArtistDetail { info: None };
        assert_eq!(artist_detail_from_proto(&sent), None);
    }

    #[test]
    fn an_account_picture_is_asked_for_by_its_source() {
        let request = api::ArtworkRequest {
            target: api::ArtworkTarget::Account("yt".into()),
            hq: false,
        };
        assert_eq!(
            Some(request.clone()),
            artwork_request_from_proto(&artwork_request_to_proto(&request))
        );
    }

    #[test]
    fn a_listening_recap_round_trips_every_field() {
        let entry = |key: Option<&str>, title: &str| api::RecapEntry {
            key: key.map(Into::into),
            title: title.into(),
            subtitle: "Ada".into(),
            plays: 12,
            listened_ms: 2_400_000,
            artwork: Some(api::ArtworkRef::new(
                api::ArtworkTarget::Album("al-1".into()),
                7,
            )),
            source: "local".into(),
            source_name: "Local".into(),
        };
        let recap = api::ListeningRecap {
            period: api::RecapPeriod::Week,
            listened_ms: 9_000_000,
            plays: 40,
            tracks: 20,
            artists: 6,
            albums: 8,
            top_tracks: vec![entry(Some("/a.flac"), "A")],
            top_artists: vec![entry(None, "Ada")],
            top_albums: vec![entry(Some("al-1"), "First")],
            peak: Some(api::RecapPeak {
                unit: api::RecapUnit::Day,
                year: 2026,
                month: 3,
                day: 9,
                hour: 21,
                plays: 17,
            }),
            longest_streak_days: 4,
            active_days: 5,
            by_hour: vec![0; 24],
            by_weekday: vec![1, 2, 3, 4, 5, 6, 7],
            timeline: vec![api::RecapPoint {
                label: "2026-03-09".into(),
                plays: 17,
                listened_ms: 3_400_000,
            }],
            by_source: vec![api::RecapSourceShare {
                source: "local".into(),
                source_name: "Local".into(),
                service: "local".into(),
                plays: 40,
                listened_ms: 9_000_000,
            }],
        };
        assert_eq!(
            listening_recap_from_proto(&listening_recap_to_proto(&recap)),
            recap
        );
        for period in api::RecapPeriod::ALL {
            let sent = recap_period_to_proto(period) as i32;
            assert_eq!(recap_period_from_proto(sent), period);
        }
        for unit in [api::RecapUnit::Hour, api::RecapUnit::Month] {
            let peak = api::RecapPeak {
                unit,
                ..Default::default()
            };
            assert_eq!(recap_peak_from_proto(&recap_peak_to_proto(&peak)), peak);
        }
        let empty = api::ListeningRecap::default();
        assert_eq!(
            listening_recap_from_proto(&listening_recap_to_proto(&empty)),
            empty
        );
    }
}
