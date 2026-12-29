use super::models::{Album, CoverChange, Library, Track, TrackEdits, TrackId};
use super::native_tag::{NativeTag, is_bad_timestamp, read_generic};
use super::utils::{filename_disc_number, filename_track_number};
use lofty::config::{ParseOptions, ParsingMode};
use lofty::error::FileParseError;
use lofty::file::TaggedFileExt;
use lofty::picture::{Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::{ItemKey, ItemValue, Tag, TagItem, TagType};
use lofty::{file::TaggedFile, properties::FileProperties};
use std::path::Path;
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
    let title = title_key(album.trim());
    let artist = album_artist
        .map(|artist| title_key(artist.trim()))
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

/// Who an album is credited to: its album artist tag, else the one artist all its tracks share, else [`VARIOUS_ARTISTS`].
pub fn album_credit<'a>(album: &Album, tracks: impl IntoIterator<Item = &'a Track>) -> String {
    if !is_folder_album(&album.id) {
        return album.artist.clone();
    }
    let mut artists = tracks.into_iter().map(|track| track.artist.trim());
    let Some(first) = artists.next() else {
        return album.artist.clone();
    };
    if artists.all(|artist| artist.eq_ignore_ascii_case(first)) {
        first.to_string()
    } else {
        VARIOUS_ARTISTS.to_string()
    }
}

/// A title's slug, or a hash of it when it is all punctuation ("÷", "+") and the slug would come out empty.
pub(crate) fn title_key(title: &str) -> String {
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
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// Normalize a raw tag date string (`2024-05-19T00:00:00Z`, `2024/5/19`, `2024-05`, `2024`)
/// into a clean ISO date (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`).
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

fn past_bad_dates<T>(
    mut options: ParseOptions,
    read: impl Fn(ParseOptions) -> Result<T, FileParseError>,
) -> Result<T, FileParseError> {
    read(options).or_else(|error| {
        if is_bad_timestamp(&error) {
            read(options.parsing_mode(ParsingMode::Relaxed))
        } else {
            Err(error)
        }
    })
}

pub(crate) fn read_tagged(
    track_path: &Path,
    options: ParseOptions,
) -> Result<TaggedFile, FileParseError> {
    past_bad_dates(options, |options| read_generic(track_path, options))
}

/// The picture a local file carries for its cover, read straight from its tags.
pub fn embedded_cover_bytes(track_path: &Path) -> Option<Vec<u8>> {
    let tagged = read_tagged(track_path, ParseOptions::new()).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    extract_embedded_cover(&tagged, tag).map(|picture| picture.data().to_vec())
}

pub fn extract_metadata(
    tag: Option<&Tag>,
    properties: &FileProperties,
    track_path: &Path,
    file_size: u64,
) -> Track {
    let artist = tag
        .and_then(|t| t.artist().map(|a| a.to_string()))
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let artists: Vec<String> = tag
        .map(|t| {
            let from_tag: Vec<String> = t
                .get_strings(ItemKey::TrackArtists)
                .flat_map(|s| s.split(';').map(|a| a.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect();
            if !from_tag.is_empty() {
                from_tag
            } else if artist.contains(';') {
                artist
                    .split(';')
                    .map(|a| a.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            } else {
                vec![artist.clone()]
            }
        })
        .unwrap_or_else(|| vec![artist.clone()]);

    let album_title = tag.and_then(|t| t.album().map(|a| a.to_string()));

    let album_artist = tag
        .and_then(|t| t.get_string(ItemKey::AlbumArtist))
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string);

    let title = tag
        .and_then(|t| t.title().map(|t| t.to_string()))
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
    let bitrate_kbps = properties
        .audio_bitrate()
        .filter(|&kbps| kbps > 0)
        .map(|kbps| kbps.min(u32::from(u16::MAX)) as u16)
        .unwrap_or_else(|| {
            (file_size.saturating_mul(8) / duration_secs / 1000).min(u16::MAX as u64) as u16
        });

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
        duration: properties.duration().as_secs()
            + u64::from(properties.duration().subsec_nanos() > 0),
        track_number: tag
            .and_then(|t| t.track())
            .filter(|&n| n > 0)
            .or_else(|| filename_track_number(track_path)),
        disc_number: tag
            .and_then(|t| t.disk())
            .filter(|&n| n > 0)
            .or_else(|| filename_disc_number(track_path))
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
        .filter(|value| !value.trim().is_empty())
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

pub fn read(track_path: &Path, cover_cache: &Path, library: &mut Library) -> Option<Track> {
    let mut scanned = read_metadata(track_path)?;
    if is_untitled_album(&scanned.track.album_id)
        && let Ok(Some(cover)) = crate::cover_indexer::resolve_track_cover(track_path, cover_cache)
    {
        scanned.track.cover = Some(cover.to_string_lossy().into_owned());
    }
    library.add_album(scanned.album);
    library.add_track(scanned.track.clone());
    Some(scanned.track)
}

fn comment_key(tag: &Tag) -> ItemKey {
    let description_only =
        tag.get(ItemKey::Comment).is_none() && tag.get(ItemKey::Description).is_some();
    match tag.tag_type() {
        TagType::VorbisComments if description_only => ItemKey::Description,
        _ => ItemKey::Comment,
    }
}

fn user_comment(tag: &Tag) -> Option<&TagItem> {
    tag.get_items(comment_key(tag))
        .filter(|item| item.description().is_empty())
        .min_by_key(|item| (item.lang() != b"eng", *item.lang()))
}

fn set_user_comment(tag: &mut Tag, comment: &str) {
    let key = comment_key(tag);
    let shown = user_comment(tag).cloned();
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

fn values(text: &str) -> Vec<&str> {
    text.split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect()
}

fn publisher_key(tag: &Tag) -> ItemKey {
    let label_only = tag.get(ItemKey::Publisher).is_none() && tag.get(ItemKey::Label).is_some();
    match tag.tag_type() {
        TagType::Mp4Ilst => ItemKey::Label,
        TagType::VorbisComments if label_only => ItemKey::Label,
        _ => ItemKey::Publisher,
    }
}

/// Write `edits` back into the audio file's primary tag, preserving unknown native frames.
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
            let mut tag = tagged
                .first_tag()
                .cloned()
                .unwrap_or_else(|| Tag::new(tagged.primary_tag_type()));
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

    if !edits.preserve_artist
        && let Some(raw_artist) = edits.artist.as_deref()
    {
        let artist = raw_artist.trim();
        let explicit_artists: Vec<String> = edits
            .artists
            .iter()
            .map(|a| a.trim())
            .filter(|a| !a.is_empty())
            .map(str::to_string)
            .collect();

        if explicit_artists.len() > 1 {
            tag.remove_key(ItemKey::TrackArtists);
            let mut wrote_track_artists = false;
            for name in &explicit_artists {
                if tag.push(TagItem::new(
                    ItemKey::TrackArtists,
                    ItemValue::Text(name.clone()),
                )) {
                    wrote_track_artists = true;
                }
            }
            if wrote_track_artists {
                let display = if artist.is_empty() {
                    explicit_artists.join(", ")
                } else {
                    artist.to_string()
                };
                tag.set_artist(display);
            } else {
                tag.set_artist(explicit_artists.join("; "));
            }
        } else if explicit_artists.len() == 1 {
            let display = if artist.is_empty() {
                explicit_artists[0].as_str()
            } else {
                artist
            };
            tag.set_artist(display.to_string());
            tag.remove_key(ItemKey::TrackArtists);
        } else {
            let split = values(artist);
            if split.len() > 1 {
                credit(&mut tag, ItemKey::TrackArtist, ItemKey::TrackArtists, split);
            } else if artist.is_empty() {
                tag.remove_artist();
                tag.remove_key(ItemKey::TrackArtists);
            } else {
                let existing_display = tag
                    .artist()
                    .map(|a| a.trim().to_string())
                    .unwrap_or_default();
                if artist != existing_display {
                    tag.set_artist(artist.to_string());
                    tag.remove_key(ItemKey::TrackArtists);
                }
            }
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
            .map(|time| time.as_secs_f64().ceil().max(0.0) as u64)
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

    let title = find_symphonia_tag(
        &tags,
        |t| matches!(t, StandardTag::TrackTitle(_)),
        &["TITLE"],
    )
    .and_then(symphonia_tag_to_string)
    .or_else(|| {
        track_path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
    })
    .unwrap_or_else(|| "Unknown Title".to_string());

    let bitrate_kbps = file_size
        .saturating_mul(8)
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
        .and_then(|value| value.parse().ok()),
        disc_number: find_symphonia_tag(
            &tags,
            |t| matches!(t, StandardTag::DiscNumber(_)),
            &["DISCNUMBER"],
        )
        .and_then(symphonia_tag_to_string)
        .and_then(|value| value.parse().ok())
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
    fn release_year_reads_common_recording_date_tag() {
        let mut tag = Tag::new(lofty::tag::TagType::VorbisComments);
        tag.insert_text(ItemKey::RecordingDate, "2011-01-24".to_string());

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
    fn write_tags_preserves_multiple_artists_on_round_trip() {
        let dir = std::env::temp_dir().join(format!("kopuz-multi-artist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("collab.wav");
        std::fs::write(&path, silent_wav()).expect("wav");

        let edits = TrackEdits {
            title: Some("Bonito Jingle".to_string()),
            artist: Some("Kero Kero Bonito, Douglas Lobban, Sarah Perry".to_string()),
            artists: vec![
                "Kero Kero Bonito".to_string(),
                "Douglas Lobban".to_string(),
                "Sarah Perry".to_string(),
            ],
            album: Some("Intro Bonito".to_string()),
            track_number: Some(1),
            disc_number: None,
            cover: CoverChange::Keep,
            ..Default::default()
        };
        write_tags(&path, &edits).expect("write tags");

        let scanned = read_metadata(&path).expect("read metadata");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(scanned.track.title, "Bonito Jingle");
        assert_eq!(
            scanned.track.artists,
            vec![
                "Kero Kero Bonito".to_string(),
                "Douglas Lobban".to_string(),
                "Sarah Perry".to_string(),
            ]
        );
    }

    #[test]
    fn write_tags_preserves_track_artists_on_title_only_edit_with_primary_display_artist() {
        let dir = std::env::temp_dir().join(format!(
            "kopuz-primary-display-artist-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("duet.wav");
        std::fs::write(&path, silent_wav()).expect("wav");

        let initial = TrackEdits {
            title: Some("Original Title".to_string()),
            artist: Some("Ada".to_string()),
            artists: vec!["Ada".to_string(), "Boris".to_string()],
            album: Some("Duet Album".to_string()),
            track_number: Some(1),
            disc_number: None,
            cover: CoverChange::Keep,
            ..Default::default()
        };
        write_tags(&path, &initial).expect("write initial tags");

        let first = read_metadata(&path).expect("read initial metadata");
        assert_eq!(first.track.artist, "Ada");
        assert_eq!(
            first.track.artists,
            vec!["Ada".to_string(), "Boris".to_string()]
        );

        let title_only = TrackEdits {
            title: Some("Renamed Title".to_string()),
            artist: Some("Ada".to_string()),
            artists: Vec::new(),
            album: Some("Duet Album".to_string()),
            track_number: Some(1),
            disc_number: None,
            cover: CoverChange::Keep,
            ..Default::default()
        };
        write_tags(&path, &title_only).expect("write title-only edit");

        let after_title_edit = read_metadata(&path).expect("read metadata after title edit");
        assert_eq!(after_title_edit.track.title, "Renamed Title");
        assert_eq!(after_title_edit.track.artist, "Ada");
        assert_eq!(
            after_title_edit.track.artists,
            vec!["Ada".to_string(), "Boris".to_string()]
        );

        let artist_change = TrackEdits {
            title: Some("Renamed Title".to_string()),
            artist: Some("Charlie".to_string()),
            artists: Vec::new(),
            album: Some("Duet Album".to_string()),
            track_number: Some(1),
            disc_number: None,
            cover: CoverChange::Keep,
            ..Default::default()
        };
        write_tags(&path, &artist_change).expect("write artist change");

        let after_artist_change = read_metadata(&path).expect("read metadata after artist change");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(after_artist_change.track.artist, "Charlie");
        assert_eq!(
            after_artist_change.track.artists,
            vec!["Charlie".to_string()]
        );
    }
}
