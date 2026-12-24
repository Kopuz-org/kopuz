use super::models::{Album, CoverChange, Library, Track, TrackEdits, TrackId};
use super::native_tag::{NativeTag, read_generic};
use super::utils::{filename_disc_number, filename_track_number};
use lofty::config::{ParseOptions, ParsingMode};
use lofty::error::ErrorKind;
use lofty::file::TaggedFileExt;
use lofty::picture::{Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::{ItemKey, ItemValue, TagItem, TagType};
use lofty::{file::TaggedFile, properties::FileProperties, tag::Tag};
use std::path::Path;
use std::time::Duration;
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, RawValue, StandardTag, Tag as SymphoniaTag};
use symphonia::core::units::Timestamp;

pub struct ScannedTrack {
    pub track: Track,
    pub album: Album,
}

fn slugify_album_key(value: &str) -> String {
    value
        .to_lowercase()
        .replace(' ', "_")
        .replace(|c: char| !c.is_alphanumeric() && c != '_', "")
}

/// A local album: its title and album artist, else its title and folder; a per-file MBID would split part-tagged releases.
pub fn make_album_id(album: &str, album_artist: Option<&str>, track_path: &Path) -> String {
    let title = title_key(album);
    let artist = album_artist
        .map(title_key)
        .filter(|artist| !artist.is_empty());
    match (title.is_empty(), artist) {
        (false, Some(artist)) => format!("alb3_{}_{artist}_{title}", artist.len()),
        (false, None) => format!("alb3_dir_{}_{title}", folder_key(track_path)),
        (true, _) => format!("alb3_dir_{}", folder_key(track_path)),
    }
}

/// The credit an album with no album artist tag gets when its tracks name more than one artist.
pub const VARIOUS_ARTISTS: &str = "Various Artists";

/// Whether an album id came from its folder because no file carried an album artist.
pub(crate) fn is_folder_album(album_id: &str) -> bool {
    album_id.starts_with("alb3_dir_")
}

/// The artist a track bills first, whoever it credits after them.
pub(crate) fn lead_artist(track: &Track) -> &str {
    track.artists.first().unwrap_or(&track.artist).trim()
}

/// Who an album is credited to: its album artist tag, else the artist or the first of several all its tracks share, else [`VARIOUS_ARTISTS`].
pub fn album_credit<'a>(album: &Album, tracks: impl IntoIterator<Item = &'a Track>) -> String {
    let tracks: Vec<&Track> = tracks.into_iter().collect();
    if !is_folder_album(&album.id) || tracks.is_empty() {
        return album.artist.clone();
    }
    let shared = |name: fn(&Track) -> &str| {
        let first = name(tracks.first()?);
        let same = |track: &&Track| name(track).eq_ignore_ascii_case(first);
        tracks.iter().all(same).then_some(first)
    };
    shared(|track| track.artist.trim())
        .or_else(|| shared(lead_artist))
        .unwrap_or(VARIOUS_ARTISTS)
        .to_string()
}

/// A title's slug, or a hash of it when it is all punctuation ("÷", "+") and the slug would come out empty.
pub fn title_key(title: &str) -> String {
    let title = title.trim();
    let slug = slugify_album_key(title);
    if slug.is_empty() && !title.is_empty() {
        format!("h{}", fnv(title.as_bytes()))
    } else {
        slug
    }
}

pub(crate) fn fnv(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The album folder a track sits in, a disc subfolder counting as its parent's.
pub(crate) fn album_folder(track_path: &Path) -> &Path {
    let Some(parent) = track_path.parent() else {
        return Path::new("");
    };
    match parent.file_name().and_then(|name| name.to_str()) {
        Some(name) if super::utils::disc_of(name).is_some() => parent.parent().unwrap_or(parent),
        _ => parent,
    }
}

/// Whether an album id is a folder's alone because its files carry no album tag, so its title is only the folder's name.
pub(crate) fn is_untitled_album(album_id: &str) -> bool {
    album_id
        .strip_prefix("alb3_dir_")
        .is_some_and(|folder| !folder.contains('_'))
}

/// The title a file with no album tag takes: its album folder's name.
fn folder_album_title(track_path: &Path) -> String {
    album_folder(track_path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Unknown Album".to_string())
}

/// A slug would merge folders that differ only in punctuation, so the path is hashed (FNV-1a) instead.
pub(crate) fn folder_key(track_path: &Path) -> String {
    fnv(album_folder(track_path).to_string_lossy().as_bytes())
}

pub fn album_id_is_current(album_id: &str) -> bool {
    album_id.starts_with("alb3_")
}

fn select_best_picture(pictures: &[Picture]) -> Option<&Picture> {
    pictures
        .iter()
        .find(|picture| picture.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())
}

/// Tempo range a track can plausibly have; tags outside it are noise.
const BPM_RANGE: std::ops::RangeInclusive<f32> = 30.0..=300.0;

/// A tagged tempo such as "127" or "127.6"; None for 0, text or an implausible value.
fn parse_bpm(raw: &str) -> Option<f32> {
    let bpm = raw.trim().parse::<f32>().ok()?;
    BPM_RANGE.contains(&bpm).then_some(bpm)
}

/// ID3v2 `TBPM` and MP4 `tmpo` fill `IntegerBpm`, Vorbis `BPM` fills `Bpm`.
fn tagged_bpm(tag: &Tag) -> Option<f32> {
    [ItemKey::Bpm, ItemKey::IntegerBpm]
        .into_iter()
        .find_map(|key| tag.get_string(key).and_then(parse_bpm))
}

/// Full ISO release date (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`) from tags, when present.
pub fn release_date(tag: Option<&Tag>) -> Option<String> {
    tag.and_then(|tag| {
        [
            ItemKey::RecordingDate,
            ItemKey::ReleaseDate,
            ItemKey::Year,
            ItemKey::OriginalReleaseDate,
        ]
        .into_iter()
        .filter_map(|key| tag.get_string(key))
        .find_map(normalize_iso_date)
    })
}

fn days_in_month(year: u16, month: u8) -> u8 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Normalize a raw tag date string (`2024-05-19T00:00:00Z`, `2024/5/19`, `2024-05`, `2024`)
/// into a clean ISO date (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`), up to the first part that is not a date.
pub fn normalize_iso_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let year: u16 = trimmed.get(..4)?.parse().ok()?;
    if !(1000..=9999).contains(&year) {
        return None;
    }
    let rest = trimmed[4..].strip_prefix(['-', '/']).unwrap_or("");
    let mut parts = rest.splitn(2, ['-', '/']).map(|part| {
        let digits = part.find(|c: char| !c.is_ascii_digit());
        part[..digits.unwrap_or(part.len())].parse::<u8>().ok()
    });
    let month = parts.next().flatten().filter(|m| (1..=12).contains(m));
    let Some(month) = month else {
        return Some(format!("{year:04}"));
    };
    let days = 1..=days_in_month(year, month);
    Some(match parts.next().flatten().filter(|d| days.contains(d)) {
        Some(day) => format!("{year:04}-{month:02}-{day:02}"),
        None => format!("{year:04}-{month:02}"),
    })
}

fn release_year(tag: Option<&Tag>) -> u16 {
    release_date(tag)
        .and_then(|date| date.get(..4)?.parse::<u16>().ok())
        .unwrap_or(0)
}

pub fn extract_embedded_cover<'a>(
    tagged_file: &'a TaggedFile,
    tag: Option<&'a Tag>,
) -> Option<&'a Picture> {
    let candidate_tags = tag
        .into_iter()
        .chain(tagged_file.tags().iter())
        .collect::<Vec<_>>();

    candidate_tags
        .iter()
        .find_map(|tag| tag.get_picture_type(PictureType::CoverFront))
        .or_else(|| {
            candidate_tags
                .iter()
                .find_map(|tag| select_best_picture(tag.pictures()))
        })
}

/// Read a file, and once more without its dates when an ID3 one that will not parse fails the whole read.
fn past_bad_dates<T>(
    mut options: ParseOptions,
    read: impl Fn(ParseOptions) -> lofty::error::Result<T>,
) -> lofty::error::Result<T> {
    read(options).or_else(|error| match error.kind() {
        ErrorKind::BadTimestamp(_) => read(options.parsing_mode(ParsingMode::Relaxed)),
        _ => Err(error),
    })
}

/// A file's tags.
pub(crate) fn read_tagged(
    track_path: &Path,
    options: ParseOptions,
) -> lofty::error::Result<TaggedFile> {
    past_bad_dates(options, |options| read_generic(track_path, options))
}

/// The picture a local file carries for its cover, read straight from its tags.
pub fn embedded_cover_bytes(track_path: &Path) -> Option<Vec<u8>> {
    let tagged = read_tagged(track_path, ParseOptions::new()).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    extract_embedded_cover(&tagged, tag).map(|picture| picture.data().to_vec())
}

/// A length to the nearest second, since encoder padding puts many files just past a whole one.
fn whole_seconds(length: Duration) -> u64 {
    match length.is_zero() {
        true => 0,
        false => (length + Duration::from_millis(500)).as_secs().max(1),
    }
}

/// Each artist a tag credits: its artist list, else its artist tags, either of which may hold several names.
fn credited_artists(tag: &Tag) -> Vec<String> {
    [ItemKey::TrackArtists, ItemKey::TrackArtist]
        .into_iter()
        .map(|key| -> Vec<String> {
            tag.get_strings(key)
                .flat_map(values)
                .map(str::to_string)
                .collect()
        })
        .find(|artists| !artists.is_empty())
        .unwrap_or_default()
}

pub fn extract_metadata(
    tag: Option<&Tag>,
    properties: &FileProperties,
    track_path: &Path,
    file_size: u64,
) -> Track {
    let artist = tag
        .map(|t| t.get_strings(ItemKey::TrackArtist).collect::<Vec<_>>())
        .filter(|artists| !artists.is_empty())
        .map_or_else(
            || "Unknown Artist".to_string(),
            |artists| artists.join(", "),
        );

    let artists = tag
        .map(credited_artists)
        .filter(|artists| !artists.is_empty())
        .unwrap_or_else(|| vec![artist.clone()]);

    let album_title = tag.and_then(|t| t.album().map(|a| a.to_string()));

    let album_artist = tag
        .and_then(|t| t.get_string(ItemKey::AlbumArtist))
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string);

    let tagged_title = tag.and_then(|t| t.title().map(|t| t.to_string()));
    // An untagged rip is numbered by its filename; a tagged file without a number has none.
    let untitled = tagged_title.is_none();
    let title = tagged_title
        .or_else(|| {
            track_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Unknown Title".to_string());

    let musicbrainz_release_id = tag
        .and_then(|t| t.get_string(ItemKey::MusicBrainzReleaseId))
        .map(|s| s.to_string());

    let musicbrainz_recording_id = tag
        .and_then(|t| t.get_string(ItemKey::MusicBrainzRecordingId))
        .map(|s| s.to_string());

    let musicbrainz_track_id = tag
        .and_then(|t| t.get_string(ItemKey::MusicBrainzTrackId))
        .map(|s| s.to_string());

    let sample_rate = properties.sample_rate().unwrap_or(0);
    let duration_secs = properties.duration().as_secs().max(1);
    let bitrate_kbps =
        (file_size.saturating_mul(8) / duration_secs / 1000).min(u16::MAX as u64) as u16;

    Track {
        id: TrackId::Local(track_path.to_path_buf()),
        cover: None,
        album_id: make_album_id(
            album_title.as_deref().unwrap_or(""),
            album_artist.as_deref(),
            track_path,
        ),
        title,
        artist,
        artists,
        credits: Vec::new(),
        album: album_title.unwrap_or_else(|| folder_album_title(track_path)),
        khz: sample_rate,
        bitrate: bitrate_kbps,
        bit_depth: properties.bit_depth().unwrap_or(0),
        bpm: tag.and_then(tagged_bpm),
        duration: whole_seconds(properties.duration()),
        track_number: tag
            .and_then(|t| t.track())
            // A total with no number is stored as `0/12`.
            .filter(|number| *number > 0)
            .or_else(|| filename_track_number(track_path).filter(|_| untitled)),
        disc_number: tag
            .and_then(|t| t.disk())
            .filter(|number| *number > 0)
            .or_else(|| filename_disc_number(track_path).filter(|_| untitled))
            .or_else(|| super::utils::folder_disc(track_path)),
        musicbrainz_release_id,
        musicbrainz_recording_id,
        musicbrainz_track_id,
        playlist_item_id: None,
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

pub fn read_isrc(track_path: &Path) -> Option<String> {
    let options = ParseOptions::new()
        .read_cover_art(false)
        .read_properties(false);
    let tagged_file = read_tagged(track_path, options).ok()?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())?;
    tag.get_string(ItemKey::Isrc)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn read_metadata(track_path: &Path) -> Option<ScannedTrack> {
    let options = ParseOptions::new().read_cover_art(false);
    let tagged_file = match read_tagged(track_path, options) {
        Ok(tagged_file) => tagged_file,
        Err(_) if is_matroska_audio(track_path) => {
            let file = std::fs::File::open(track_path).ok()?;
            return read_with_symphonia(Box::new(file), track_path).ok();
        }
        Err(_) => return None,
    };
    let file_size = std::fs::metadata(track_path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    Some(from_tagged_file(&tagged_file, track_path, file_size))
}

pub fn from_tagged_file(
    tagged_file: &TaggedFile,
    track_path: &Path,
    file_size: u64,
) -> ScannedTrack {
    let properties = tagged_file.properties();
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());

    let track = extract_metadata(tag, properties, track_path, file_size);
    let album_artist = tag
        .and_then(|t| t.get_string(ItemKey::AlbumArtist))
        .map(|s| s.to_string())
        .unwrap_or_else(|| track.artist.clone());
    let genre = tag
        .and_then(|t| t.genre().map(|g| g.to_string()))
        .unwrap_or_else(|| "Unknown".to_string());
    let year = release_year(tag);
    let album = Album {
        id: track.album_id.clone(),
        title: track.album.clone(),
        artist: album_artist,
        genre,
        year,
        cover_path: None,
        manual_cover: false,
        artist_id: None,
        artist_key: None,
    };

    ScannedTrack { track, album }
}

pub fn read(track_path: &Path, _cover_cache: &Path, library: &mut Library) -> Option<Track> {
    let scanned = read_metadata(track_path)?;
    library.add_album(scanned.album);
    library.add_track(scanned.track.clone());
    Some(scanned.track)
}

/// FLAC and Ogg files tagged by ffmpeg name their comment a description.
fn comment_key(tag: &Tag) -> ItemKey {
    let description_only =
        tag.get(ItemKey::Comment).is_none() && tag.get(ItemKey::Description).is_some();
    match tag.tag_type() {
        TagType::VorbisComments if description_only => ItemKey::Description,
        _ => ItemKey::Comment,
    }
}

/// The comment a person reads: one with a description, such as `iTunNORM`, holds a program's data.
fn user_comment(tag: &Tag) -> Option<&TagItem> {
    tag.get_items(comment_key(tag))
        .filter(|item| item.description().is_empty())
        // By language, since a rewrite can reorder the frames.
        .min_by_key(|item| (item.lang() != b"eng", *item.lang()))
}

/// Replace what [`user_comment`] finds, leaving described comments and those in other languages.
fn set_user_comment(tag: &mut Tag, comment: &str) {
    let key = comment_key(tag);
    let shown = user_comment(tag).cloned();
    // Not `Tag::take`, which moves the first item of the tag and so reorders an artist list.
    let kept: Vec<TagItem> = tag
        .get_items(key)
        .filter(|item| {
            !item.description().is_empty()
                || shown
                    .as_ref()
                    .is_none_or(|shown| item.value() != shown.value())
        })
        .cloned()
        .collect();
    tag.remove_key(key);
    if !comment.is_empty() {
        let mut item = TagItem::new(key, ItemValue::Text(comment.to_string()));
        if let Some(shown) = shown {
            item.set_lang(*shown.lang());
        }
        // First, so it is the one read back.
        tag.push(item);
    }
    for item in kept {
        tag.push(item);
    }
}

/// The tags the library keeps no copy of, as an editor shows them; several values are joined by `; `.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackTags {
    pub album_artist: String,
    pub track_total: Option<u32>,
    pub disc_total: Option<u32>,
    pub composer: String,
    pub publisher: String,
    pub isrc: String,
    pub comment: String,
    pub release_date: String,
}

pub fn read_tags(track_path: &Path) -> Result<TrackTags, String> {
    let options = ParseOptions::new()
        .read_cover_art(false)
        .read_properties(false);
    let tagged = read_tagged(track_path, options).map_err(|e| e.to_string())?;
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(TrackTags::default());
    };
    let text = |key| {
        let values: Vec<&str> = tag
            .get_strings(key)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect();
        values.join("; ")
    };
    let album_artists = text(ItemKey::AlbumArtists);
    // The original release date is a tag of its own, which an edit leaves alone.
    let dates = [ItemKey::RecordingDate, ItemKey::ReleaseDate, ItemKey::Year].map(text);
    let release_date = dates
        .iter()
        .find_map(|date| normalize_iso_date(date))
        .or_else(|| dates.iter().find(|date| !date.is_empty()).cloned());
    Ok(TrackTags {
        album_artist: match album_artists.is_empty() {
            true => text(ItemKey::AlbumArtist),
            false => album_artists,
        },
        track_total: tag.track_total().filter(|total| *total > 0),
        disc_total: tag.disk_total().filter(|total| *total > 0),
        composer: text(ItemKey::Composer),
        publisher: text(publisher_key(tag)),
        isrc: text(ItemKey::Isrc),
        comment: user_comment(tag)
            .and_then(|item| item.value().text())
            .unwrap_or_default()
            .to_string(),
        release_date: release_date.unwrap_or_default(),
    })
}

/// The values in a text that [`read_tags`] joined.
fn values(text: &str) -> Vec<&str> {
    text.split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect()
}

/// MP4 files name the publisher in their label field, and so do many FLAC and Ogg files.
fn publisher_key(tag: &Tag) -> ItemKey {
    let label_only = tag.get(ItemKey::Publisher).is_none() && tag.get(ItemKey::Label).is_some();
    match tag.tag_type() {
        TagType::Mp4Ilst => ItemKey::Label,
        TagType::VorbisComments if label_only => ItemKey::Label,
        _ => ItemKey::Publisher,
    }
}

/// Write `edits` back into the audio file's primary tag, as [`TrackEdits`]
/// reads them. A file without one gets the format's default type, holding what
/// its other tag did. This rewrites the file in place — there's no undo.
pub fn write_tags(track_path: &Path, edits: &TrackEdits) -> Result<(), String> {
    let release_date = match edits.release_date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => {
            Some(normalize_iso_date(raw).ok_or_else(|| format!("not a release date: {raw}"))?)
        }
        cleared => cleared.map(str::to_string),
    };

    let saved_mtime = if edits.keep_dates {
        std::fs::metadata(track_path)
            .ok()
            .and_then(|meta| meta.modified().ok())
    } else {
        None
    };

    let tagged = read_tagged(track_path, ParseOptions::new()).map_err(|e| e.to_string())?;
    let mut native = past_bad_dates(ParseOptions::new().read_properties(false), |options| {
        NativeTag::read(track_path, tagged.file_type(), options)
    })
    .map_err(|e| e.to_string())?;
    let before = tagged.primary_tag();
    let mut tag = match before {
        Some(tag) => tag.clone(),
        None => {
            // The new tag hides the one the file was read by, so it starts from that one's values.
            let mut tag = tagged
                .first_tag()
                .cloned()
                .unwrap_or_else(|| Tag::new(tagged.primary_tag_type()));
            // ID3v2 has no field for an ID3v1 year, so the re-map drops it.
            let year = tag.get_string(ItemKey::Year).and_then(normalize_iso_date);
            tag.re_map(tagged.primary_tag_type());
            if let Some(year) = year
                && tag.get_string(ItemKey::RecordingDate).is_none()
            {
                tag.insert_text(ItemKey::RecordingDate, year);
            }
            for picture in tag.pictures() {
                native
                    .add_picture(picture.clone())
                    .map_err(|e| e.to_string())?;
            }
            tag
        }
    };

    let title = edits.title.as_deref().map(str::trim);
    // Only an untitled file is numbered by its name, so a first title writes those numbers.
    let first_title = tag.title().is_none() && title.is_some_and(|title| !title.is_empty());
    let unnumbered = |held: Option<u32>| first_title && held.is_none_or(|number| number == 0);
    let track_number = edits.track_number.or_else(|| {
        let wanted = edits.keep_track_number && unnumbered(tag.track());
        filename_track_number(track_path).filter(|_| wanted)
    });
    let disc_number = edits.disc_number.or_else(|| {
        let wanted = edits.keep_disc_number && unnumbered(tag.disk());
        filename_disc_number(track_path).filter(|_| wanted)
    });
    match title {
        None => {}
        Some("") => tag.remove_title(),
        Some(title) => tag.set_title(title.to_string()),
    }

    // Several names go into the list tag as well, so they are read back as several.
    let credit = |tag: &mut Tag, one: ItemKey, list: ItemKey, names: Vec<&str>| {
        tag.remove_key(one);
        tag.remove_key(list);
        if !names.is_empty() {
            tag.insert_text(one, names.join(", "));
        }
        if names.len() > 1 {
            for name in names {
                tag.push(TagItem::new(list, ItemValue::Text(name.to_string())));
            }
        }
    };
    if let Some(artist) = &edits.artist {
        let names = values(artist);
        if names != credited_artists(&tag) {
            credit(&mut tag, ItemKey::TrackArtist, ItemKey::TrackArtists, names);
        }
    }

    match edits.album.as_deref().map(str::trim) {
        None => {}
        Some("") => tag.remove_album(),
        Some(album) => tag.set_album(album.to_string()),
    }

    match track_number {
        Some(n) => tag.set_track(n),
        None if edits.keep_track_number => {}
        None => tag.remove_track(),
    }
    match disc_number {
        Some(n) => tag.set_disk(n),
        None if edits.keep_disc_number => {}
        None => tag.remove_disk(),
    }

    if edits.clear_track_total {
        tag.remove_track_total();
    } else if let Some(total) = edits.track_total {
        tag.set_track_total(total);
    }
    if edits.clear_disc_total {
        tag.remove_disk_total();
    } else if let Some(total) = edits.disc_total {
        tag.set_disk_total(total);
    }

    if let Some(album_artist) = &edits.album_artist {
        credit(
            &mut tag,
            ItemKey::AlbumArtist,
            ItemKey::AlbumArtists,
            values(album_artist),
        );
    }

    let replace = |tag: &mut Tag, key: ItemKey, texts: Vec<&str>| {
        tag.remove_key(key);
        for text in texts {
            tag.push(TagItem::new(key, ItemValue::Text(text.to_string())));
        }
    };
    if let Some(composer) = &edits.composer {
        replace(&mut tag, ItemKey::Composer, values(composer));
    }
    if let Some(publisher) = &edits.publisher {
        let key = publisher_key(&tag);
        replace(&mut tag, key, values(publisher));
    }
    if let Some(isrc) = edits.isrc.as_deref().map(str::trim) {
        tag.remove_key(ItemKey::Isrc);
        // As one text: of two ISRC frames, an ID3v2 reader keeps one.
        if !isrc.is_empty() {
            tag.insert_text(ItemKey::Isrc, isrc.to_string());
        }
    }
    if let Some(comment) = &edits.comment {
        set_user_comment(&mut tag, comment.trim());
    }
    if let Some(iso) = &release_date {
        tag.remove_key(ItemKey::RecordingDate);
        tag.remove_key(ItemKey::ReleaseDate);
        tag.remove_key(ItemKey::Year);
        if let Some(year) = iso.get(..4) {
            tag.insert_text(ItemKey::RecordingDate, iso.clone());
            tag.insert_text(ItemKey::ReleaseDate, iso.clone());
            tag.insert_text(ItemKey::Year, year.to_string());
        }
    }

    native.update(before, &tag);

    match &edits.cover {
        CoverChange::Keep => {}
        CoverChange::Remove => native.set_cover(None).map_err(|e| e.to_string())?,
        CoverChange::Set(bytes) => {
            let mut picture = Picture::from_reader(&mut &bytes[..]).map_err(|e| e.to_string())?;
            picture.set_pic_type(PictureType::CoverFront);
            native.set_cover(Some(picture)).map_err(|e| e.to_string())?;
        }
    }

    native.save(track_path).map_err(|e| e.to_string())?;

    if let Some(mtime) = saved_mtime
        && let Ok(file) = std::fs::OpenOptions::new().write(true).open(track_path)
    {
        let _ = file.set_modified(mtime);
    }

    Ok(())
}

fn is_matroska_audio(track_path: &Path) -> bool {
    track_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mka"))
}

fn symphonia_tag_to_string(tag: &SymphoniaTag) -> Option<String> {
    match &tag.raw.value {
        RawValue::String(value) => {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        }
        RawValue::StringList(values) => {
            let joined = values.join(", ");
            let joined = joined.trim();
            (!joined.is_empty()).then(|| joined.to_string())
        }
        RawValue::UnsignedInt(value) => Some(value.to_string()),
        RawValue::SignedInt(value) => Some(value.to_string()),
        RawValue::Float(value) => Some(value.to_string()),
        RawValue::Boolean(value) => Some(value.to_string()),
        _ => None,
    }
}

fn find_symphonia_tag<'a>(
    tags: &'a [SymphoniaTag],
    matches_std: impl Fn(&StandardTag) -> bool,
    fallback_keys: &[&str],
) -> Option<&'a SymphoniaTag> {
    tags.iter()
        .find(|tag| tag.std.as_ref().is_some_and(&matches_std))
        .or_else(|| {
            tags.iter().find(|tag| {
                fallback_keys
                    .iter()
                    .any(|key| tag.raw.key.eq_ignore_ascii_case(key))
            })
        })
}

pub fn read_with_symphonia(
    stream: Box<dyn symphonia::core::io::MediaSource>,
    track_path: &Path,
) -> symphonia::core::errors::Result<ScannedTrack> {
    let file_size = stream.byte_len().unwrap_or(0);

    let mut hint = Hint::new();
    if let Some(ext) = track_path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(ext);
    }

    let mut tags = Vec::new();
    let mut sample_rate = 0;
    let mut bit_depth = 0;
    let mut duration = 0;

    let mss = MediaSourceStream::new(stream, Default::default());
    let mut format = symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;
    {
        let mut metadata = format.metadata();
        if let Some(revision) = metadata.skip_to_latest() {
            tags.extend(revision.media.tags.iter().cloned());
        }
    }

    if let Some(track_info) = format
        .tracks()
        .iter()
        .find(|track| {
            track
                .codec_params
                .as_ref()
                .and_then(|p| p.audio())
                .is_some()
        })
        .or_else(|| format.tracks().first())
    {
        if let Some(audio) = track_info.codec_params.as_ref().and_then(|p| p.audio()) {
            sample_rate = audio.sample_rate.unwrap_or(0);
            bit_depth = audio
                .bits_per_sample
                .and_then(|bits| u8::try_from(bits).ok())
                .unwrap_or(0);
        }
        duration = track_info
            .time_base
            .zip(track_info.num_frames)
            .and_then(|(time_base, n_frames)| time_base.calc_time(Timestamp::from(n_frames as i64)))
            .and_then(|time| Duration::try_from_secs_f64(time.as_secs_f64()).ok())
            .map(whole_seconds)
            .unwrap_or(0);
    }

    let artist = find_symphonia_tag(&tags, |t| matches!(t, StandardTag::Artist(_)), &["ARTIST"])
        .and_then(symphonia_tag_to_string)
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let album_title = find_symphonia_tag(&tags, |t| matches!(t, StandardTag::Album(_)), &["ALBUM"])
        .and_then(symphonia_tag_to_string);

    let tagged_album_artist = find_symphonia_tag(
        &tags,
        |t| matches!(t, StandardTag::AlbumArtist(_)),
        &["ALBUMARTIST"],
    )
    .and_then(symphonia_tag_to_string)
    .filter(|value| !value.trim().is_empty());
    let album_artist = tagged_album_artist
        .clone()
        .unwrap_or_else(|| artist.clone());
    let musicbrainz_release_id = find_symphonia_tag(
        &tags,
        |t| matches!(t, StandardTag::MusicBrainzAlbumId(_)),
        &["MUSICBRAINZ_ALBUMID"],
    )
    .and_then(symphonia_tag_to_string);

    let tagged_title = find_symphonia_tag(
        &tags,
        |t| matches!(t, StandardTag::TrackTitle(_)),
        &["TITLE"],
    )
    .and_then(symphonia_tag_to_string);
    let untitled = tagged_title.is_none();
    let title = tagged_title
        .or_else(|| {
            track_path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Unknown Title".to_string());

    let bitrate_kbps = (file_size * 8)
        .checked_div(duration)
        .map(|bps| (bps / 1000).min(u16::MAX as u64) as u16)
        .unwrap_or(0);

    let track = Track {
        id: TrackId::Local(track_path.to_path_buf()),
        cover: None,
        album_id: make_album_id(
            album_title.as_deref().unwrap_or(""),
            tagged_album_artist.as_deref(),
            track_path,
        ),
        title,
        artist: artist.clone(),
        artists: vec![artist],
        credits: Vec::new(),
        album: album_title.unwrap_or_else(|| folder_album_title(track_path)),
        khz: sample_rate,
        bitrate: bitrate_kbps,
        bit_depth,
        bpm: find_symphonia_tag(&tags, |t| matches!(t, StandardTag::Bpm(_)), &["BPM"])
            .and_then(symphonia_tag_to_string)
            .and_then(|raw| parse_bpm(&raw)),
        duration,
        track_number: find_symphonia_tag(
            &tags,
            |t| matches!(t, StandardTag::TrackNumber(_)),
            &["TRACKNUMBER"],
        )
        .and_then(symphonia_tag_to_string)
        .and_then(|value| value.parse().ok())
        .or_else(|| filename_track_number(track_path).filter(|_| untitled)),
        disc_number: find_symphonia_tag(
            &tags,
            |t| matches!(t, StandardTag::DiscNumber(_)),
            &["DISCNUMBER"],
        )
        .and_then(symphonia_tag_to_string)
        .and_then(|value| value.parse().ok())
        .or_else(|| filename_disc_number(track_path).filter(|_| untitled))
        .or_else(|| super::utils::folder_disc(track_path)),
        musicbrainz_release_id,
        musicbrainz_recording_id: find_symphonia_tag(
            &tags,
            |t| matches!(t, StandardTag::MusicBrainzRecordingId(_)),
            &["MUSICBRAINZ_TRACKID"],
        )
        .and_then(symphonia_tag_to_string),
        musicbrainz_track_id: find_symphonia_tag(
            &tags,
            |t| matches!(t, StandardTag::MusicBrainzTrackId(_)),
            &["MUSICBRAINZ_RELEASETRACKID"],
        )
        .and_then(symphonia_tag_to_string),
        playlist_item_id: None,
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    };

    let genre = find_symphonia_tag(&tags, |t| matches!(t, StandardTag::Genre(_)), &["GENRE"])
        .and_then(symphonia_tag_to_string)
        .unwrap_or_else(|| "Unknown".to_string());
    let year = find_symphonia_tag(
        &tags,
        |t| matches!(t, StandardTag::ReleaseDate(_) | StandardTag::ReleaseYear(_)),
        &["DATE", "YEAR"],
    )
    .and_then(symphonia_tag_to_string)
    .and_then(|value| value.get(..4).and_then(|prefix| prefix.parse::<u16>().ok()))
    .unwrap_or(0);
    let album = Album {
        id: track.album_id.clone(),
        title: track.album.clone(),
        artist: album_artist,
        genre,
        year,
        cover_path: None,
        manual_cover: false,
        artist_id: None,
        artist_key: None,
    };

    Ok(ScannedTrack { track, album })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
    use lofty::probe::Probe;

    #[test]
    fn a_length_is_rounded_to_the_nearest_second() {
        let seconds = |millis| whole_seconds(Duration::from_millis(millis));
        assert_eq!(seconds(20_035), 20, "encoder padding");
        assert_eq!(seconds(20_600), 21);
        assert_eq!(seconds(120), 1, "a clip still has a length");
        assert_eq!(seconds(0), 0, "an unknown one has none");
    }

    /// The album id a file with these tags is filed under.
    fn album_of(path: &str, tags: &[(ItemKey, &str)]) -> String {
        let mut tag = Tag::new(lofty::tag::TagType::VorbisComments);
        for (key, value) in tags {
            tag.insert_text(*key, value.to_string());
        }
        extract_metadata(Some(&tag), &FileProperties::default(), Path::new(path), 0).album_id
    }

    #[test]
    fn an_untagged_file_takes_its_album_folder_as_the_title() {
        let untagged =
            |path: &str| extract_metadata(None, &FileProperties::default(), Path::new(path), 0);
        let track = untagged("/music/Untagged/Syn Cole - Feel Good.flac");
        assert_eq!(track.album, "Untagged");
        assert_eq!(track.artist, "Unknown Artist");
        assert!(
            is_untitled_album(&track.album_id),
            "no cover is looked up by the folder's name"
        );
        assert!(!is_untitled_album(&album_of(
            "/music/Untagged/01.flac",
            &[(ItemKey::AlbumTitle, "Hits")]
        )));
        assert_eq!(untagged("/music/Untagged/CD2/01.flac").album, "Untagged");
    }

    #[test]
    fn album_ids_distinguish_artists_with_the_same_album_title() {
        let path = Path::new("/music/divane.flac");
        let yasar = make_album_id("Divane", Some("Yaşar"), path);
        let resul_dindar = make_album_id("Divane", Some("Resul Dindar"), path);

        assert_ne!(yasar, resul_dindar);
        assert_eq!(
            yasar,
            make_album_id(" divane ", Some(" YAŞAR "), Path::new("/elsewhere/d.flac"))
        );
        assert!(album_id_is_current(&yasar));
        assert!(!album_id_is_current("alb2_6_yaşar_divane"));
    }

    #[test]
    fn punctuation_only_titles_and_artists_keep_their_identity() {
        let path = Path::new("/music/ed/x.flac");
        let divide = make_album_id("÷", Some("Ed Sheeran"), path);
        let multiply = make_album_id("×", Some("Ed Sheeran"), path);
        assert_ne!(divide, multiply);
        assert_ne!(divide, make_album_id("", Some("Ed Sheeran"), path));
        assert_ne!(
            make_album_id("Louden Up Now", Some("!!!"), path),
            make_album_id("Louden Up Now", None, path),
            "an all-punctuation album artist still counts"
        );
    }

    /// Filing by each track's own artist split a compilation into one album per artist.
    #[test]
    fn a_compilation_without_an_album_artist_is_one_album() {
        let ada = album_of(
            "/music/Hits/01.flac",
            &[(ItemKey::TrackArtist, "Ada"), (ItemKey::AlbumTitle, "Hits")],
        );
        let bo = album_of(
            "/music/Hits/02.flac",
            &[
                (ItemKey::TrackArtist, "Bo"),
                (ItemKey::AlbumTitle, "Hits"),
                (ItemKey::AlbumArtist, "  \t"),
            ],
        );
        let namesake = album_of(
            "/music/Other Hits/01.flac",
            &[(ItemKey::TrackArtist, "Ada"), (ItemKey::AlbumTitle, "Hits")],
        );

        assert_eq!(ada, bo, "one folder, one title, one album");
        assert_ne!(
            ada, namesake,
            "the same title in another folder is another album"
        );
    }

    #[test]
    fn a_release_tagged_with_its_mbid_on_some_tracks_stays_one_album() {
        let tagged = album_of(
            "/music/a/01.flac",
            &[
                (ItemKey::AlbumTitle, "Hits"),
                (ItemKey::AlbumArtist, "Ada"),
                (
                    ItemKey::MusicBrainzReleaseId,
                    "0b7d5fd4-2a5c-4bd2-8b3e-1c8f2e0d9a11",
                ),
            ],
        );
        let untagged = album_of(
            "/music/a/02.flac",
            &[(ItemKey::AlbumTitle, "Hits"), (ItemKey::AlbumArtist, "Ada")],
        );

        assert_eq!(tagged, untagged);
    }

    #[test]
    fn disc_subfolders_belong_to_their_album_folder() {
        let tags = [(ItemKey::TrackArtist, "Ada"), (ItemKey::AlbumTitle, "Hits")];
        let one = album_of("/music/Hits/Disc 1/01.flac", &tags);
        let two = album_of("/music/Hits/CD2/01.flac", &tags);
        let loose = album_of("/music/Hits/03.flac", &tags);

        assert_eq!(one, two);
        assert_eq!(one, loose);
        assert_eq!(
            album_of("/music/Hits/Disc 1/01.flac", &[]),
            album_of("/music/Hits/Disc 2/02.flac", &[]),
            "an untitled disc is filed by its album folder too"
        );
    }

    #[test]
    fn a_tagged_tempo_is_read_whole_or_decimal_and_junk_is_dropped() {
        let bpm_of = |key: ItemKey, value: &str| {
            let tag_type = match key {
                ItemKey::IntegerBpm => lofty::tag::TagType::Id3v2,
                _ => lofty::tag::TagType::VorbisComments,
            };
            let mut tag = Tag::new(tag_type);
            tag.insert_text(key, value.to_string());
            extract_metadata(
                Some(&tag),
                &FileProperties::default(),
                Path::new("/m/a.flac"),
                0,
            )
            .bpm
        };
        assert_eq!(bpm_of(ItemKey::Bpm, "127.6"), Some(127.6));
        assert_eq!(bpm_of(ItemKey::IntegerBpm, "128"), Some(128.0));
        assert_eq!(bpm_of(ItemKey::Bpm, " 90 "), Some(90.0));
        assert_eq!(bpm_of(ItemKey::Bpm, "0"), None);
        assert_eq!(bpm_of(ItemKey::Bpm, "fast"), None);
        assert_eq!(bpm_of(ItemKey::Bpm, "29.9"), None);
        assert_eq!(bpm_of(ItemKey::Bpm, "301"), None);
        assert_eq!(bpm_of(ItemKey::Bpm, "NaN"), None);

        let untagged =
            extract_metadata(None, &FileProperties::default(), Path::new("/m/a.flac"), 0);
        assert_eq!(untagged.bpm, None);
    }

    /// A mono 16-bit PCM WAV with no tags.
    fn silent_wav() -> Vec<u8> {
        let samples = [0u8; 1600];
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&samples);
        wav
    }

    #[test]
    fn a_tempo_tagged_in_a_file_is_read_back() {
        let dir = std::env::temp_dir().join(format!("kopuz-bpm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let bpm_of = |name: &str, tagged: &str| {
            let path = dir.join(name);
            std::fs::write(&path, silent_wav()).expect("wav");
            let mut tag = Tag::new(lofty::tag::TagType::Id3v2);
            tag.insert_text(ItemKey::IntegerBpm, tagged.to_string());
            tag.save_to_path(&path, lofty::config::WriteOptions::default())
                .expect("tag");
            read_metadata(&path).expect("readable").track.bpm
        };
        let decimal = bpm_of("decimal.wav", "127.6");
        let integer = bpm_of("integer.wav", "128");
        let zero = bpm_of("zero.wav", "0");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(decimal, Some(127.6));
        assert_eq!(integer, Some(128.0));
        assert_eq!(zero, None);
    }

    #[test]
    fn a_date_that_is_not_one_leaves_the_file_alone() {
        let dir = std::env::temp_dir().join(format!("kopuz-bad-date-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("song.wav");
        std::fs::write(&path, silent_wav()).expect("wav");
        for date in ["17.05.2020", "17/05/2020", "05-2020", "soon"] {
            let edits = TrackEdits {
                release_date: Some(date.into()),
                ..Default::default()
            };
            assert!(write_tags(&path, &edits).is_err(), "{date}");
            assert_eq!(std::fs::read(&path).expect("read"), silent_wav(), "{date}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_with_a_broken_date_is_read_and_an_edit_repairs_it() {
        let dir = std::env::temp_dir().join(format!("kopuz-broken-date-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("song.wav");
        std::fs::write(&path, silent_wav()).expect("wav");
        let mut tag = Tag::new(lofty::tag::TagType::Id3v2);
        tag.set_title("Song".into());
        tag.insert_text(ItemKey::RecordingDate, "17.05.2020".into());
        tag.save_to_path(&path, lofty::config::WriteOptions::default())
            .expect("tag");
        let plain_read = || Probe::open(&path).expect("open").read();
        assert!(plain_read().is_err(), "the date breaks an ordinary read");

        assert_eq!(read_metadata(&path).expect("readable").track.title, "Song");
        let edits = TrackEdits {
            release_date: Some("2020-05-17".into()),
            ..Default::default()
        };
        write_tags(&path, &edits).expect("repair");
        let repaired = plain_read().expect("read").primary_tag().cloned();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            release_date(repaired.as_ref()).as_deref(),
            Some("2020-05-17")
        );
    }

    #[test]
    fn a_date_tag_keeps_as_much_as_it_got_right() {
        for (tagged, date) in [
            ("2005-00-00", "2005"),
            ("2005-13-01", "2005"),
            ("2005/2006", "2005"),
            ("2005-1-5", "2005-01-05"),
            ("2005-02-30", "2005-02"),
            ("2005-02-", "2005-02"),
            ("2005-é", "2005"),
            ("20050517", "2005"),
        ] {
            assert_eq!(
                normalize_iso_date(tagged).as_deref(),
                Some(date),
                "{tagged}"
            );
        }
        for junk in ["", "99", "17.05.2020", "0000-00-00", "Spring 2005", "200é"] {
            assert_eq!(normalize_iso_date(junk), None, "{junk}");
        }
    }

    /// Edits that name nothing, so every tag stays.
    fn no_edits() -> TrackEdits {
        TrackEdits {
            keep_track_number: true,
            keep_disc_number: true,
            ..Default::default()
        }
    }

    #[test]
    fn an_edit_writes_only_what_it_names() {
        let dir = std::env::temp_dir().join(format!("kopuz-guesses-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("1-05 Song.wav");
        std::fs::write(&path, silent_wav()).expect("wav");
        let numbers = || {
            let track = read_metadata(&path).expect("readable").track;
            (track.disc_number, track.track_number)
        };
        let edit = |edits: TrackEdits| {
            write_tags(&path, &edits).expect("write");
            let tagged = Probe::open(&path).expect("open").read().expect("read");
            tagged.primary_tag().expect("tag").clone()
        };
        assert_eq!(numbers(), (Some(1), Some(5)), "guessed from the name");

        let tag = edit(TrackEdits {
            composer: Some("Bach".into()),
            ..no_edits()
        });
        assert_eq!(tag.item_count(), 1, "only the composer");
        assert_eq!(numbers(), (Some(1), Some(5)), "still guessed");

        edit(TrackEdits {
            title: Some("Song".into()),
            ..no_edits()
        });
        assert_eq!(numbers(), (Some(1), Some(5)), "a title does not lose them");

        edit(TrackEdits {
            track_total: Some(12),
            ..Default::default()
        });
        assert_eq!(numbers(), (None, None), "a total alone is no number");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_title_edit_leaves_the_numbers_of_a_titled_file_alone() {
        let dir = tempfile::tempdir().expect("folder");
        let folder = dir.path().join("CD2");
        std::fs::create_dir(&folder).expect("disc folder");
        let path = folder.join("2-07 Song.flac");
        tagged_flac(
            &path,
            &[(ItemKey::TrackTitle, "Old"), (ItemKey::TrackNumber, "3")],
        );
        let edits = TrackEdits {
            title: Some("New".into()),
            ..no_edits()
        };
        write_tags(&path, &edits).expect("write");
        let tagged = Probe::open(&path).expect("open").read().expect("read");
        let tag = tagged.primary_tag().expect("tag");
        assert_eq!(tag.title().as_deref(), Some("New"));
        assert_eq!(tag.get_string(ItemKey::TrackNumber), Some("3"));
        assert_eq!(tag.get_string(ItemKey::DiscNumber), None);
        let disc = read_metadata(&path).expect("readable").track.disc_number;
        assert_eq!(disc, Some(2), "still read from the folder");
    }

    #[test]
    fn a_first_id3_tag_takes_over_what_riff_info_held() {
        let dir = std::env::temp_dir().join(format!("kopuz-riff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("song.wav");
        std::fs::write(&path, silent_wav()).expect("wav");
        let mut info = Tag::new(lofty::tag::TagType::RiffInfo);
        info.set_title("Song".into());
        info.set_artist("Ada".into());
        info.save_to_path(&path, lofty::config::WriteOptions::default())
            .expect("tag");

        write_tags(
            &path,
            &TrackEdits {
                composer: Some("Bach".into()),
                ..no_edits()
            },
        )
        .expect("write");
        let track = read_metadata(&path).expect("readable").track;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (track.title.as_str(), track.artist.as_str()),
            ("Song", "Ada")
        );
    }

    #[test]
    fn a_first_id3v2_tag_takes_over_what_id3v1_held() {
        let mut mp3 = Vec::new();
        for _ in 0..4 {
            mp3.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
            mp3.resize(mp3.len() + 413, 0);
        }
        mp3.extend_from_slice(b"TAG");
        for (text, width) in [
            ("Song", 30),
            ("Ada", 30),
            ("Hits", 30),
            ("1999", 4),
            ("", 30),
        ] {
            mp3.extend_from_slice(text.as_bytes());
            mp3.resize(mp3.len() + width - text.len(), 0);
        }
        mp3.push(17);

        let dir = std::env::temp_dir().join(format!("kopuz-id3v1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("song.mp3");
        std::fs::write(&path, mp3).expect("mp3");
        let edits = TrackEdits {
            composer: Some("Bach".into()),
            ..no_edits()
        };
        write_tags(&path, &edits).expect("write");
        let ScannedTrack { track, album } = read_metadata(&path).expect("readable");
        let date = read_tags(&path).expect("tags").release_date;
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(
            (track.title.as_str(), track.artist.as_str()),
            ("Song", "Ada")
        );
        assert_eq!(
            (album.title.as_str(), album.genre.as_str()),
            ("Hits", "Rock")
        );
        assert_eq!((album.year, date.as_str()), (1999, "1999"));
    }

    #[test]
    fn several_artist_tags_are_several_credits() {
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.m4a");
        std::fs::write(&path, include_bytes!("testdata/tone.m4a")).expect("m4a");
        let mut tag = Ilst::new();
        let names = ["Ana", "Bob", "Cy"].map(|name| AtomData::UTF8(name.into()));
        let artists = Atom::from_collection(AtomIdent::Fourcc(*b"\xa9ART"), names.into());
        tag.insert(artists.expect("names"));
        tag.save_to_path(&path, lofty::config::WriteOptions::default())
            .expect("tag");
        let track = read_metadata(&path).expect("readable").track;
        assert_eq!(track.artists, ["Ana", "Bob", "Cy"]);
        assert_eq!(track.artist, "Ana, Bob, Cy");

        let credits = |fields: &[(ItemKey, &str)]| {
            let path = dir.path().join("song.flac");
            tagged_flac(&path, fields);
            read_metadata(&path).expect("readable").track.artists
        };
        let (artist, artists) = (ItemKey::TrackArtist, ItemKey::TrackArtists);
        assert_eq!(credits(&[(artist, "Ana"), (artist, "Bob")]), ["Ana", "Bob"]);
        assert_eq!(credits(&[(artist, "Ana; Bob")]), ["Ana", "Bob"]);
        assert_eq!(
            credits(&[
                (artist, "Ana feat. Bob"),
                (artists, "Ana"),
                (artists, "Bob")
            ]),
            ["Ana", "Bob"]
        );
        assert_eq!(credits(&[]), ["Unknown Artist"]);
    }

    #[test]
    fn extending_an_artist_list_adds_a_credit() {
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("song.flac");
        let artists = ItemKey::TrackArtists;
        tagged_flac(&path, &[(artists, "Ana"), (artists, "Bob")]);
        for (typed, credits) in [
            ("Ana; Bob; Cy", vec!["Ana", "Bob", "Cy"]),
            ("Tyler, The Creator", vec!["Tyler, The Creator"]),
        ] {
            let edits = TrackEdits {
                artist: Some(typed.into()),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            let track = read_metadata(&path).expect("readable").track;
            assert_eq!(track.artists, credits);
            assert_eq!(track.artist, credits.join(", "));
        }
    }

    /// A FLAC file of no samples, tagged with `fields`.
    fn tagged_flac(path: &Path, fields: &[(ItemKey, &str)]) {
        let mut flac = b"fLaC\x80\x00\x00\x22".to_vec();
        // 4096-sample blocks of 44.1 kHz stereo at 16 bits, then an unset length and checksum.
        flac.extend_from_slice(&[0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0x0a, 0xc4, 0x42, 0xf0]);
        flac.resize(flac.len() + 20, 0);
        std::fs::write(path, flac).expect("flac");
        let mut tag = Tag::new(TagType::VorbisComments);
        for (key, value) in fields {
            tag.push(TagItem::new(*key, ItemValue::Text(value.to_string())));
        }
        tag.save_to_path(path, lofty::config::WriteOptions::default())
            .expect("tag");
    }

    #[test]
    fn a_flac_label_is_its_publisher() {
        let dir = std::env::temp_dir().join(format!("kopuz-label-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("song.flac");
        tagged_flac(&path, &[(ItemKey::Label, "Archiv")]);
        assert_eq!(read_tags(&path).expect("tags").publisher, "Archiv");

        let edits = TrackEdits {
            publisher: Some("Decca".into()),
            ..no_edits()
        };
        write_tags(&path, &edits).expect("write");
        let tagged = Probe::open(&path).expect("open").read().expect("read");
        let _ = std::fs::remove_dir_all(&dir);
        let tag = tagged.primary_tag().expect("tag");
        assert_eq!(tag.get_string(ItemKey::Label), Some("Decca"));
        assert_eq!(tag.get_string(ItemKey::Publisher), None);
    }

    #[test]
    fn a_vorbis_description_is_shown_and_replaced_as_the_comment() {
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("song.flac");
        tagged_flac(&path, &[(ItemKey::Description, "by ffmpeg")]);
        assert_eq!(read_tags(&path).expect("tags").comment, "by ffmpeg");
        for comment in ["mine", ""] {
            let edits = TrackEdits {
                comment: Some(comment.into()),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            let tagged = Probe::open(&path).expect("open").read().expect("read");
            let texts: Vec<&str> = tagged
                .primary_tag()
                .into_iter()
                .flat_map(|tag| {
                    tag.get_strings(ItemKey::Comment)
                        .chain(tag.get_strings(ItemKey::Description))
                })
                .collect();
            assert_eq!(texts.concat(), comment);
        }
    }

    #[test]
    fn editing_one_of_several_composers_keeps_them_apart() {
        let dir = std::env::temp_dir().join(format!("kopuz-composers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let (flac, wav) = (dir.join("song.flac"), dir.join("song.wav"));
        tagged_flac(&flac, &[]);
        std::fs::write(&wav, silent_wav()).expect("wav");
        for path in [&flac, &wav] {
            for composer in ["Bach; Buzoni", "Bach; Busoni"] {
                let edits = TrackEdits {
                    composer: Some(composer.into()),
                    ..no_edits()
                };
                write_tags(path, &edits).expect("write");
                assert_eq!(read_tags(path).expect("tags").composer, composer);
            }
            let tagged = Probe::open(path).expect("open").read().expect("read");
            let tag = tagged.primary_tag().expect("tag");
            let composers: Vec<&str> = tag.get_strings(ItemKey::Composer).collect();
            assert_eq!(composers, ["Bach", "Busoni"]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_comment_edit_keeps_an_artist_list_in_order() {
        let artists = ["Ada", "Bob", "Cy"];
        let mut tag = Tag::new(TagType::Id3v2);
        for artist in artists {
            let name = ItemValue::Text(artist.into());
            tag.push(TagItem::new(ItemKey::AlbumArtists, name));
        }
        tag.set_comment("Mine".into());
        set_user_comment(&mut tag, "");
        let kept: Vec<&str> = tag.get_strings(ItemKey::AlbumArtists).collect();
        assert_eq!(kept, artists);
    }

    #[test]
    fn a_comment_or_date_edit_leaves_its_neighbours() {
        let dir = std::env::temp_dir().join(format!("kopuz-neighbours-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("song.wav");
        std::fs::write(&path, silent_wav()).expect("wav");
        let mut tag = Tag::new(lofty::tag::TagType::Id3v2);
        for (lang, description, text) in [
            (*b"eng", "iTunNORM", " 00000A"),
            (*b"eng", "", "Mine"),
            (*b"deu", "", "Deutsch"),
        ] {
            let mut item = TagItem::new(ItemKey::Comment, ItemValue::Text(text.into()));
            item.set_lang(lang);
            item.set_description(description.into());
            tag.push(item);
        }
        tag.insert_text(ItemKey::RecordingDate, "2011".into());
        tag.insert_text(ItemKey::OriginalReleaseDate, "1971".into());
        tag.save_to_path(&path, lofty::config::WriteOptions::default())
            .expect("tag");

        let edit = |comment: &str, date: &str| {
            let edits = TrackEdits {
                comment: Some(comment.into()),
                release_date: Some(date.into()),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            let tagged = Probe::open(&path).expect("open").read().expect("read");
            let tag = tagged.primary_tag().expect("tag").clone();
            assert_eq!(tag.get_string(ItemKey::OriginalReleaseDate), Some("1971"));
            if !comment.is_empty() {
                let shown = user_comment(&tag).and_then(|item| item.value().text());
                assert_eq!(shown, Some(comment));
            }
            let date = tag.get_string(ItemKey::RecordingDate).map(str::to_string);
            let mut comments: Vec<String> = tag
                .get_strings(ItemKey::Comment)
                .map(str::to_string)
                .collect();
            comments.sort();
            (date, comments)
        };
        assert_eq!(
            edit("Yours", "2020-05"),
            (
                Some("2020-05".into()),
                vec![" 00000A".into(), "Deutsch".into(), "Yours".into()]
            )
        );
        assert_eq!(
            edit("", ""),
            (None, vec![" 00000A".into(), "Deutsch".into()])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_year_reads_common_recording_date_tag() {
        let mut tag = Tag::new(lofty::tag::TagType::VorbisComments);
        tag.insert_text(ItemKey::RecordingDate, "2011-01-24".to_string());

        assert_eq!(release_year(Some(&tag)), 2011);
    }

    #[test]
    fn a_reissue_is_filed_under_its_own_year() {
        let mut tag = Tag::new(TagType::VorbisComments);
        tag.insert_text(ItemKey::OriginalReleaseDate, "1971".into());
        assert_eq!(release_year(Some(&tag)), 1971);
        tag.insert_text(ItemKey::Year, "2011".into());
        assert_eq!(release_year(Some(&tag)), 2011);
    }

    #[test]
    fn a_disc_folder_names_the_disc_its_tags_leave_out() {
        let disc = |path: &str, tagged: Option<&str>| {
            let mut tag = Tag::new(lofty::tag::TagType::VorbisComments);
            if let Some(number) = tagged {
                tag.insert_text(ItemKey::DiscNumber, number.to_string());
            }
            extract_metadata(Some(&tag), &FileProperties::default(), Path::new(path), 0).disc_number
        };
        assert_eq!(disc("/music/Live Set/Disc 2 of 2/01.flac", None), Some(2));
        assert_eq!(
            disc("/music/Live Set/CD1 - Live/01.flac", Some("3")),
            Some(3)
        );
        assert_eq!(disc("/music/Live Set/01.flac", None), None);
    }

    #[test]
    fn iso_release_date_and_extended_tags_with_keep_dates_round_trip() {
        assert_eq!(
            normalize_iso_date("2024-05-19T12:00:00Z").as_deref(),
            Some("2024-05-19")
        );
        assert_eq!(normalize_iso_date("2024/05").as_deref(), Some("2024-05"));
        assert_eq!(normalize_iso_date("2024").as_deref(), Some("2024"));

        let dir = std::env::temp_dir().join(format!("kopuz-ext-tags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let (wav, flac) = (
            dir.join("07 - Extended.wav"),
            dir.join("07 - Extended.flac"),
        );
        std::fs::write(&wav, silent_wav()).expect("wav");
        tagged_flac(&flac, &[]);
        extended_tags_round_trip(&wav);
        extended_tags_round_trip(&flac);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn extended_tags_round_trip(path: &Path) {
        let backdated =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open")
            .set_modified(backdated)
            .expect("set mtime");

        let edits = TrackEdits {
            title: Some("Extended".into()),
            artist: Some("Solo".into()),
            album: Some("Record".into()),
            track_number: Some(7),
            keep_track_number: false,
            disc_number: Some(1),
            keep_disc_number: false,
            cover: CoverChange::Keep,
            album_artist: Some("Solo; Guest".into()),
            track_total: Some(12),
            clear_track_total: false,
            disc_total: Some(2),
            clear_disc_total: false,
            composer: Some("Bach".into()),
            publisher: Some("Archiv".into()),
            isrc: Some("USRC17607839".into()),
            comment: Some("Remastered".into()),
            release_date: Some("2024-05-19".into()),
            keep_dates: true,
        };
        write_tags(path, &edits).expect("write extended tags");

        let after_mtime = std::fs::metadata(path)
            .expect("meta")
            .modified()
            .expect("mtime");
        assert_eq!(after_mtime, backdated, "keep_dates must preserve mtime");

        let tagged = Probe::open(path).expect("open").read().expect("read");
        let tag = tagged.primary_tag().expect("primary tag");
        assert_eq!(tag.track_total(), Some(12));
        assert_eq!(tag.disk_total(), Some(2));
        assert_eq!(tag.get_string(ItemKey::Composer), Some("Bach"));
        assert_eq!(tag.get_string(ItemKey::Publisher), Some("Archiv"));
        assert_eq!(tag.get_string(ItemKey::Isrc), Some("USRC17607839"));
        assert_eq!(tag.comment().as_deref(), Some("Remastered"));
        assert_eq!(release_date(Some(tag)).as_deref(), Some("2024-05-19"));
        assert_eq!(read_isrc(path).as_deref(), Some("USRC17607839"));

        let written = TrackTags {
            album_artist: "Solo; Guest".into(),
            track_total: Some(12),
            disc_total: Some(2),
            composer: "Bach".into(),
            publisher: "Archiv".into(),
            isrc: "USRC17607839".into(),
            comment: "Remastered".into(),
            release_date: "2024-05-19".into(),
        };
        assert_eq!(read_tags(path), Ok(written));
        let cleared = TrackEdits {
            album_artist: Some(String::new()),
            clear_track_total: true,
            clear_disc_total: true,
            composer: Some(String::new()),
            publisher: Some(String::new()),
            isrc: Some(String::new()),
            comment: Some(String::new()),
            release_date: Some(String::new()),
            ..no_edits()
        };
        write_tags(path, &cleared).expect("clear");
        assert_eq!(read_tags(path), Ok(TrackTags::default()));
    }
}
