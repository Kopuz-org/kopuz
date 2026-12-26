use crate::player::TrackKind;

/// Library ordering. `Default` is the listing's natural order: disc and track for an album, artist then album otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TrackSort {
    #[default]
    Default,
    Title,
    Artist,
    Album,
    DateAdded,
    PlayCount,
    /// Stacked user criteria (the library's sort control): the first field
    /// decides, the rest break ties. Empty means [`TrackSort::Default`].
    Fields(Vec<config::SortCriterion<config::TrackSortField>>),
}

/// A track row on the wire. `key` is the stable library ref used everywhere
/// else in the API; local filesystem paths and credentialed remote URLs never
/// appear here.
///
/// This is what frontends render, so it carries everything a row displays --
/// including `artwork`, which says whether a cover exists at all.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackInfo {
    pub key: String,
    pub uid: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: String,
    pub duration_ms: Option<u64>,
    /// The sample rate in Hz, despite the name; 0 when unknown.
    pub khz: u32,
    pub bitrate: u16,
    /// Bits per sample of lossless audio; 0 for lossy audio or when unknown.
    pub bit_depth: u8,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub kind: TrackKind,
    pub seekable: bool,
    /// A downloaded copy is on this machine.
    pub offline: bool,
    /// Kept from its own stream for offline listening, and evicted when the cache needs the room; a download is `offline` instead.
    pub cached: bool,
    /// The file's container, upper-cased ("FLAC"), for a track that has
    /// one. A row from a service names no file, so it has none.
    pub format: Option<String>,
    pub musicbrainz_release_id: Option<String>,
    pub musicbrainz_recording_id: Option<String>,
    pub musicbrainz_track_id: Option<String>,
    pub artwork: Option<crate::ArtworkRef>,
    /// Every credited artist in billing order; `artist` is the billing as the source shows it.
    pub credits: Vec<ArtistCredit>,
    pub explicit: bool,
    /// As the source wrote it ("1.2B plays"), on rows whose listing shows one.
    pub plays: Option<String>,
    pub counterpart: Option<TrackCounterpart>,
}

/// Which cut of a recording a row is, for a source that has both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackVersion {
    Song,
    Video,
}

impl TrackVersion {
    pub fn other(self) -> Self {
        match self {
            Self::Song => Self::Video,
            Self::Video => Self::Song,
        }
    }
}

/// The other cut of a row, the target of [`crate::PlayerCommand::SetVersion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackCounterpart {
    pub key: String,
    /// What the counterpart is; the row carrying it is the other one.
    pub version: TrackVersion,
    pub duration_ms: Option<u64>,
}

/// One artist a row credits: what the row calls them, and the key that opens them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ArtistCredit {
    pub name: String,
    /// `None` for a name the daemon cannot tie to one artist, which nothing opens.
    pub key: Option<String>,
}

impl TrackInfo {
    /// Which cut this row is, known only when it has a counterpart.
    pub fn version(&self) -> Option<TrackVersion> {
        self.counterpart.as_ref().map(|other| other.version.other())
    }

    /// The credit `artist` names in any case, else the lead: credits come in billing order.
    pub fn primary_credit(&self) -> Option<&ArtistCredit> {
        let billed = self.artist.trim();
        self.credits
            .iter()
            .find(|credit| same_name(credit.name.trim(), billed))
            .or_else(|| self.credits.first())
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

pub const DEFAULT_PAGE_LIMIT: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub offset: u32,
    pub limit: u32,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackFilter {
    pub search: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub favorite: Option<bool>,
    pub sort: TrackSort,
    /// Only tracks with a downloaded copy (`Some(true)`), or only those without.
    pub downloaded: Option<bool>,
    /// Only tracks that play offline, from a downloaded or a cached copy (`Some(true)`), or only those that do not.
    pub offline: Option<bool>,
    /// Inclusive bounds on the year of the track's album; an album with no year is in neither.
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    /// Run `sort` backwards: every term flips, so `DateAdded` becomes oldest first.
    pub reverse: bool,
}

/// Which albums to list and in what order; `AlbumPage::total` counts the filtered set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumQuery {
    /// Matches the title or the billed artist's text, ignoring ASCII case.
    pub search: Option<String>,
    pub genre: Option<String>,
    /// Inclusive bounds; an album with no year is in neither.
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    /// Only albums billed to this artist.
    pub artist_key: Option<String>,
    /// Only these albums, by id; an empty list matches none.
    pub ids: Option<Vec<String>>,
    /// Only those with a downloaded track (`Some(true)`), or only those with none.
    pub downloaded: Option<bool>,
    /// Only those with a track that plays offline, downloaded or cached (`Some(true)`), or only those with none.
    pub offline: Option<bool>,
    /// The first criterion decides and the rest break ties; artist then title settle what is left.
    pub sort: Vec<config::SortCriterion<config::AlbumSortField>>,
}

/// Which artists to list and in what order; `ArtistPage::total` counts the filtered set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtistQuery {
    /// Matches the artist's name, ignoring ASCII case.
    pub search: Option<String>,
    /// Only those with a downloaded track (`Some(true)`), or only those with none.
    pub downloaded: Option<bool>,
    /// Only those with a track that plays offline, downloaded or cached (`Some(true)`), or only those with none.
    pub offline: Option<bool>,
    /// The first criterion decides and the rest break ties; name then key settle what is left.
    pub sort: Vec<config::SortCriterion<config::ArtistSortField>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricChunkView {
    pub start_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricLineView {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
    pub chunks: Vec<LyricChunkView>,
    pub parent_line_index: Option<u32>,
    pub background: bool,
    pub opposite_turn: bool,
    /// A Latin reading of a line in another script, when romanization is on and one can be given.
    pub romanized: Option<String>,
}

/// Lyrics for one track: `synced` when timing exists (chunks carry word or
/// syllable timing where the provider has it), `plain` otherwise.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricsView {
    pub plain: Option<String>,
    pub synced: Vec<LyricLineView>,
    /// One reading per line of `plain`, like [`LyricLineView::romanized`]; empty when no line has one.
    pub plain_romanized: Vec<Option<String>>,
}

/// Listening stats: the active source's play counts keyed by track uid, and its
/// 1-5 star ratings keyed by track key.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatsView {
    pub listen_counts: std::collections::HashMap<String, u64>,
    pub ratings: std::collections::HashMap<String, u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimilarArtist {
    pub name: String,
    pub key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListeningStats {
    pub plays: u32,
    pub seconds: u64,
    pub tracks: Vec<RankedTrack>,
    pub artists: Vec<Ranked>,
    pub albums: Vec<Ranked>,
    pub days: Vec<DayPlays>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RankedTrack {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub plays: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ranked {
    pub name: String,
    pub detail: String,
    pub plays: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayPlays {
    pub day: i64,
    pub plays: u32,
}

/// One ranked track, artist or album of a [`ListeningRecap`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecapEntry {
    /// The track key, artist key or album id; for artists and albums, `None` when not resolvable on the active source.
    pub key: Option<String>,
    pub title: String,
    /// The artist of a track or album; empty for an artist.
    pub subtitle: String,
    pub plays: u64,
    pub listened_ms: u64,
    pub artwork: Option<crate::ArtworkRef>,
    /// Partition key (`local`, `server:<id>`, etc.) of the winning listen.
    pub source: String,
    /// Human-readable source label for unified mode badges.
    pub source_name: String,
}

/// How far back a recap looks, as a rolling window ending now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RecapPeriod {
    /// The last 24 hours.
    Day,
    Week,
    /// The last 30 days.
    #[default]
    Month,
    /// The last 365 days.
    Year,
    AllTime,
}

impl RecapPeriod {
    pub const ALL: [RecapPeriod; 5] = [
        RecapPeriod::Day,
        RecapPeriod::Week,
        RecapPeriod::Month,
        RecapPeriod::Year,
        RecapPeriod::AllTime,
    ];

    /// What the busiest stretch of this period is measured in.
    pub fn peak_unit(self) -> RecapUnit {
        match self {
            RecapPeriod::Day => RecapUnit::Hour,
            RecapPeriod::Week | RecapPeriod::Month => RecapUnit::Day,
            RecapPeriod::Year | RecapPeriod::AllTime => RecapUnit::Month,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RecapUnit {
    /// An hour of the day, whatever the date.
    Hour,
    #[default]
    Day,
    Month,
}

/// The busiest stretch of a recap on the listener's local clock; fields finer than `unit` mean nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecapPeak {
    pub unit: RecapUnit,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub plays: u64,
}

/// One time bucket in the Recap activity timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecapPoint {
    pub label: String,
    pub plays: u64,
    pub listened_ms: u64,
}

/// Per-source share inside a unified Recap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecapSourceShare {
    pub source: String,
    pub source_name: String,
    pub service: String,
    pub plays: u64,
    pub listened_ms: u64,
}

/// The active source's listens over one [`RecapPeriod`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListeningRecap {
    pub period: RecapPeriod,
    pub listened_ms: u64,
    pub plays: u64,
    pub tracks: u64,
    pub artists: u64,
    pub albums: u64,
    pub top_tracks: Vec<RecapEntry>,
    pub top_artists: Vec<RecapEntry>,
    pub top_albums: Vec<RecapEntry>,
    /// `None` in a period without a listen.
    pub peak: Option<RecapPeak>,
    /// Calendar days in a row with a listen, inside the period.
    pub longest_streak_days: u32,
    /// Distinct calendar days with at least one listen inside the period.
    pub active_days: u32,
    /// Plays per hour of day (24 entries, 00..=23).
    pub by_hour: Vec<u64>,
    /// Plays per weekday (7 entries, Monday=0..=Sunday=6).
    pub by_weekday: Vec<u64>,
    /// Chronological activity buckets (hour / day / month) inside the period.
    pub timeline: Vec<RecapPoint>,
    /// Plays and listening time grouped by source, descending by plays.
    pub by_source: Vec<RecapSourceShare>,
}

/// One chronological entry in the Activity page's listening log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListenLogEntry {
    pub id: i64,
    /// Partition key (`local`, `server:<id>`, etc.).
    pub source: String,
    /// Human-readable source label (e.g. `Spotify`, `Apple Music`, `Local`).
    pub source_name: String,
    pub track_key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: String,
    pub duration_ms: u64,
    /// Unix seconds when the play was counted.
    pub played_at: i64,
    /// Local timezone offset from UTC in seconds at the time of play.
    pub utc_offset: i64,
    /// True when the upstream source reported no play timestamp.
    pub undated: bool,
    /// `"local"`, `"remote"` (pulled from a cloud provider), `"import"`, or `"sync"` (via Kopuzer).
    pub origin: String,
    pub artwork: Option<crate::ArtworkRef>,
}

/// A window into a filtered track listing. `total` always reflects the whole
/// filtered set so clients can paginate without a second count request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackPage {
    pub total: u32,
    pub offset: u32,
    pub items: Vec<TrackInfo>,
}

/// An album row on the wire. `artwork` is present when the daemon can resolve
/// a cover; clients fetch it through [`crate::ArtworkApi`] rather than
/// composing a URL, since the daemon holds the credentials that sign one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumInfo {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub genre: String,
    pub year: u16,
    pub artwork: Option<crate::ArtworkRef>,
    /// Absent only when the album bills nobody.
    pub artist_key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumPage {
    pub albums: Vec<AlbumInfo>,
    pub total: u32,
}

/// An artist and how many tracks the library holds for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistInfo {
    pub key: String,
    pub name: String,
    pub track_count: u32,
    /// The albums billed to the artist.
    pub album_count: u32,
    pub artwork: Option<crate::ArtworkRef>,
}

/// An artist page's header; its albums list through `albums` by artist key, its tracks page through `artist_tracks`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistDetail {
    pub info: ArtistInfo,
}

/// What the active source says about an artist, for the artist page's About section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtistInfoView {
    pub biography: Option<String>,
    pub image: Option<crate::ArtworkRef>,
    pub similar: Vec<SimilarArtist>,
    /// A page about the artist elsewhere.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtistPage {
    pub artists: Vec<ArtistInfo>,
    pub total: u32,
}

/// With no `filter` this is the plain search, answered with `tracks` and
/// `albums`; a filtered search is answered with `shelves`. A `continuation`
/// is sent with the filter of the page it continues.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchRequest {
    pub query: String,
    pub filter: Option<String>,
    pub continuation: Option<String>,
}

impl SearchRequest {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            ..Self::default()
        }
    }

    pub fn filtered(query: impl Into<String>, filter: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            filter: Some(filter.into()),
            continuation: None,
        }
    }
}

/// What a search turned up. Remote sources answer over the network, so this
/// is one call rather than a filter the caller composes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    pub tracks: Vec<TrackInfo>,
    pub albums: Vec<AlbumInfo>,
    pub shelves: Vec<crate::CatalogShelf>,
    pub continuation: Option<String>,
    /// What the source searched for instead, when it corrected the query.
    pub correction: Option<String>,
}

/// A query to run, or with `item`, a direct hit to open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchSuggestion {
    pub text: String,
    /// A query the account searched for before.
    pub from_history: bool,
    pub item: Option<crate::CatalogItem>,
}

impl TrackInfo {
    /// Whole seconds, which is how a duration is shown; `None` for a radio stream and for a track whose source gave none.
    pub fn duration_secs(&self) -> Option<u64> {
        match self.kind {
            TrackKind::Radio => None,
            TrackKind::Normal => self.duration_ms.map(|ms| ms / 1000),
        }
    }

    pub fn is_radio(&self) -> bool {
        self.kind == TrackKind::Radio
    }

    /// What is known of the audio, for a frontend to join: "FLAC", "24-bit", "96 kHz", and "2304 kbps" when `bitrate` asks for it.
    pub fn quality(&self, bitrate: bool) -> Vec<String> {
        let mut parts = Vec::new();
        if let Some(format) = self.format.as_deref().filter(|format| !format.is_empty()) {
            parts.push(format.to_owned());
        }
        if self.bit_depth > 0 {
            parts.push(format!("{}-bit", self.bit_depth));
        }
        if self.khz > 0 {
            // `khz` holds Hz; a rate that is not whole kHz keeps its tenth, as 44.1 does.
            let tenths = (self.khz + 50) / 100;
            parts.push(match tenths % 10 {
                0 => format!("{} kHz", tenths / 10),
                rest => format!("{}.{rest} kHz", tenths / 10),
            });
        }
        if bitrate && self.bitrate > 0 {
            parts.push(format!("{} kbps", self.bitrate));
        }
        parts
    }
}

/// The summed seconds of the tracks whose duration is known; `None` when none is.
pub fn total_duration_secs<'a>(tracks: impl IntoIterator<Item = &'a TrackInfo>) -> Option<u64> {
    tracks
        .into_iter()
        .filter_map(TrackInfo::duration_secs)
        .reduce(u64::saturating_add)
}

/// Where the first entry under one jump letter sits in a listing's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LetterOffset {
    pub letter: char,
    pub offset: u32,
}

/// An ASCII letter uppercased, anything else `#`, read off the lowercased first character.
pub fn jump_letter(text: &str) -> char {
    match text
        .chars()
        .next()
        .and_then(|first| first.to_lowercase().next())
    {
        Some(first) if first.is_ascii_alphabetic() => first.to_ascii_uppercase(),
        _ => '#',
    }
}

/// The first offset of each letter in `ordered`, ascending by offset.
pub fn letter_offsets<'a>(ordered: impl IntoIterator<Item = &'a str>) -> Vec<LetterOffset> {
    let mut seen = std::collections::HashSet::new();
    ordered
        .into_iter()
        .enumerate()
        .filter_map(|(at, text)| {
            let letter = jump_letter(text);
            seen.insert(letter).then_some(LetterOffset {
                letter,
                offset: at as u32,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        ArtistCredit, LetterOffset, TrackInfo, jump_letter, letter_offsets, total_duration_secs,
    };

    #[test]
    fn letter_offsets_keep_the_first_index_of_each_letter() {
        let ordered = ["1999", "apple", "Apple 2", "banana", "échelle"];
        let at = |letter, offset| LetterOffset { letter, offset };
        assert_eq!(
            letter_offsets(ordered),
            [at('#', 0), at('A', 1), at('B', 3)]
        );
        assert!(letter_offsets([]).is_empty());
    }

    #[test]
    fn a_jump_letter_is_read_off_the_lowercased_first_character() {
        assert_eq!(jump_letter("İstanbul"), 'I');
        assert_eq!(jump_letter("zebra"), 'Z');
        assert_eq!(jump_letter(""), '#');
        assert_eq!(jump_letter("(untitled)"), '#');
    }

    #[test]
    fn quality_names_what_is_known() {
        let hi_res = TrackInfo {
            format: Some("FLAC".into()),
            bit_depth: 24,
            khz: 96_000,
            bitrate: 2304,
            ..Default::default()
        };
        assert_eq!(
            hi_res.quality(true),
            ["FLAC", "24-bit", "96 kHz", "2304 kbps"]
        );
        assert_eq!(hi_res.quality(false), ["FLAC", "24-bit", "96 kHz"]);
        let cd = TrackInfo {
            khz: 44_100,
            bitrate: 320,
            ..Default::default()
        };
        assert_eq!(cd.quality(true), ["44.1 kHz", "320 kbps"]);
        assert!(TrackInfo::default().quality(true).is_empty());
    }

    #[test]
    fn a_total_skips_unknown_durations_and_is_none_without_any() {
        let known = |ms| TrackInfo {
            duration_ms: Some(ms),
            ..Default::default()
        };
        let unknown = TrackInfo::default();
        assert_eq!(
            total_duration_secs(&[known(60_000), unknown.clone(), known(30_000)]),
            Some(90)
        );
        assert_eq!(total_duration_secs(&[unknown.clone(), unknown]), None);
    }

    fn track(artist: &str, credits: &[(&str, &str)]) -> TrackInfo {
        TrackInfo {
            artist: artist.into(),
            credits: credits
                .iter()
                .map(|(name, key)| ArtistCredit {
                    name: (*name).into(),
                    key: Some((*key).into()),
                })
                .collect(),
            ..Default::default()
        }
    }

    fn primary(row: &TrackInfo) -> Option<&str> {
        row.primary_credit()?.key.as_deref()
    }

    #[test]
    fn the_billed_artist_is_matched_by_name() {
        let row = track("Boris", &[("Ada", "ada"), ("Boris", "b")]);

        assert_eq!(primary(&row), Some("b"));
    }

    #[test]
    fn the_billed_artist_is_matched_in_any_case() {
        let row = track("boris", &[("Ada", "ada"), ("Boris", "b")]);
        assert_eq!(primary(&row), Some("b"));

        let row = track("JÉJA", &[("Cartoon", "c"), ("Jéja", "j")]);
        assert_eq!(primary(&row), Some("j"));
    }

    /// A joined credit names no single artist, so the lead is the one to open.
    #[test]
    fn a_joined_billing_opens_its_lead() {
        let row = track("Ada, Boris", &[("Ada", "ada"), ("Boris", "b")]);

        assert_eq!(primary(&row), Some("ada"));
    }

    /// No string is parsed to find the lead; the source's own order says who it is.
    #[test]
    fn an_unmatched_billing_opens_the_first_credit() {
        let row = track("Ada & Boris", &[("Ada", "ada"), ("Boris", "b")]);

        assert_eq!(primary(&row), Some("ada"));
    }

    #[test]
    fn a_lone_credit_answers_whatever_the_billing_says() {
        let row = track("Ada feat. Boris", &[("Ada", "ada")]);

        assert_eq!(primary(&row), Some("ada"));
    }

    #[test]
    fn a_row_crediting_nobody_opens_nobody() {
        assert_eq!(primary(&track("", &[])), None);
    }
}
