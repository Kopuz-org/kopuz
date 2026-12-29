//! A file's main tag in its own format, since lofty's generic [`Tag`] drops what it has no name for.

use std::error::Error as _;
use std::fs::File;
use std::io::{BufReader, Read, Seek as _};
use std::path::Path;

use lofty::TextEncoding;
use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::error::FileParseError;
use lofty::file::{FileType, TaggedFile};
use lofty::flac::FlacFile;
use lofty::id3::v2::{
    BinaryFrame, ExtendedUrlFrame, Frame, FrameFlags, FrameId, Id3v2Tag, Id3v2Version,
    TextInformationFrame, UrlLinkFrame,
};
use lofty::iff::wav::WavFile;
use lofty::mp4::{AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OggPictureStorage, OpusFile, VorbisFile};
use lofty::picture::{Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::items::timestamp::TimestampParseError;
use lofty::tag::{ItemValue, Tag, TagItem, TagType};

pub(crate) fn is_bad_timestamp(err: &FileParseError) -> bool {
    let mut source = err.source();
    while let Some(s) = source {
        if s.is::<TimestampParseError>() {
            return true;
        }
        source = s.source();
    }
    false
}

/// Numbers that one frame, atom or `3/12` comment can hold together.
const NUMBER_PAIRS: [[ItemKey; 2]; 2] = [
    [ItemKey::TrackNumber, ItemKey::TrackTotal],
    [ItemKey::DiscNumber, ItemKey::DiscTotal],
];

pub(crate) enum NativeTag {
    Vorbis(VorbisComments),
    Mp4(Ilst),
    Id3v2(Id3v2Tag),
}

impl NativeTag {
    /// The main tag of a `file_type` file, empty when it has none yet.
    pub(crate) fn read(
        path: &Path,
        file_type: FileType,
        options: ParseOptions,
    ) -> std::result::Result<NativeTag, FileParseError> {
        let mut file = BufReader::new(File::open(path)?);
        let mut unchanged = options;
        unchanged.implicit_conversions(false);
        Ok(match file_type {
            FileType::Flac => {
                let mut flac = FlacFile::read_from(&mut file, unchanged)?;
                let mut tag = flac.remove_vorbis_comments().unwrap_or_default();
                for (picture, information) in flac.remove_pictures() {
                    let _ = tag.insert_picture(picture, Some(information));
                }
                NativeTag::Vorbis(tag)
            }
            FileType::Opus => NativeTag::Vorbis(
                OpusFile::read_from(&mut file, unchanged)?
                    .vorbis_comments()
                    .clone(),
            ),
            FileType::Vorbis => NativeTag::Vorbis(
                VorbisFile::read_from(&mut file, unchanged)?
                    .vorbis_comments()
                    .clone(),
            ),
            FileType::Mp4 => NativeTag::Mp4(
                Mp4File::read_from(&mut file, unchanged)?
                    .remove_ilst()
                    .unwrap_or_default(),
            ),
            FileType::Mpeg => {
                let mut mpeg = MpegFile::read_from(&mut file, options)?;
                let mut tag = decoded(mpeg.remove_id3v2().unwrap_or_default());
                file.rewind()?;
                for frame in raw_frames(&mut file)? {
                    restore(&mut tag, frame)?;
                }
                NativeTag::Id3v2(tag)
            }
            FileType::Wav => NativeTag::Id3v2(decoded(
                WavFile::read_from(&mut file, options)?
                    .remove_id3v2()
                    .unwrap_or_default(),
            )),
            _ => return Err(std::io::Error::other("unsupported tag format").into()),
        })
    }

    /// Bring over what `after` changes of `before`, leaving every other field as it is.
    pub(crate) fn update(&mut self, before: Option<&Tag>, after: &Tag) {
        let mut keys: Vec<ItemKey> = before
            .into_iter()
            .chain([after])
            .flat_map(Tag::items)
            .map(TagItem::key)
            .filter(|key| {
                let was = before.into_iter().flat_map(|tag| tag.get_items(*key));
                !was.eq(after.get_items(*key))
            })
            .collect();
        for pair in NUMBER_PAIRS {
            if pair.iter().any(|key| keys.contains(key)) && self.shares(pair[0]) {
                keys.extend(pair);
            }
        }
        if keys.is_empty() {
            return;
        }

        let mut edited = Tag::new(after.tag_type());
        for item in after.items().filter(|item| keys.contains(&item.key())) {
            edited.push(item.clone());
        }
        let replaced = |key: Option<ItemKey>| key.is_some_and(|key| keys.contains(&key));
        match self {
            NativeTag::Vorbis(tag) => {
                let kept: Vec<(String, String)> = tag
                    .take_items()
                    .filter(|(name, _)| !replaced(ItemKey::from_key(TagType::VorbisComments, name)))
                    .collect();
                for (name, value) in kept
                    .into_iter()
                    .chain(VorbisComments::from(edited).take_items())
                {
                    tag.push(name, value);
                }
            }
            NativeTag::Mp4(tag) => {
                tag.retain(|atom| !replaced(atom_key(atom.ident())));
                for atom in Ilst::from(edited) {
                    tag.insert(atom);
                }
            }
            NativeTag::Id3v2(tag) => {
                tag.retain(|frame| !replaced(frame_key(frame)));
                for frame in Id3v2Tag::from(edited) {
                    tag.insert(frame);
                }
            }
        }
    }

    /// Whether `number` and its total are one field here, so one cannot be written without the other.
    fn shares(&self, number: ItemKey) -> bool {
        match self {
            NativeTag::Vorbis(tag) => number
                .map_key(TagType::VorbisComments)
                .and_then(|name| tag.get(name))
                .is_some_and(|value| value.contains('/')),
            NativeTag::Mp4(_) | NativeTag::Id3v2(_) => true,
        }
    }

    /// Put `cover` in place of the picture shown for the file, or just take that one out, leaving its others.
    pub(crate) fn set_cover(&mut self, cover: Option<Picture>) -> std::result::Result<(), String> {
        match self {
            NativeTag::Vorbis(tag) => {
                let held = tag.pictures().len();
                tag.remove_picture_type(PictureType::CoverFront);
                if tag.pictures().len() == held && held > 0 {
                    tag.remove_picture(0);
                }
            }
            NativeTag::Mp4(tag) => {
                let others: Vec<Picture> = tag
                    .pictures()
                    .into_iter()
                    .flatten()
                    .skip(1)
                    .cloned()
                    .collect();
                tag.remove_pictures();
                for picture in cover.into_iter().chain(others) {
                    tag.insert_picture(picture);
                }
                return Ok(());
            }
            NativeTag::Id3v2(tag) => {
                let held = tag.len();
                tag.remove_picture_type(PictureType::CoverFront);
                if tag.len() == held {
                    let mut first = true;
                    tag.retain(|frame| {
                        !matches!(frame, Frame::Picture(_)) || !std::mem::take(&mut first)
                    });
                }
            }
        }
        cover.map_or(Ok(()), |cover| self.add_picture(cover))
    }

    pub(crate) fn add_picture(&mut self, picture: Picture) -> std::result::Result<(), String> {
        match self {
            NativeTag::Vorbis(tag) => {
                tag.insert_picture(picture, None)
                    .map_err(|e| e.to_string())?;
            }
            NativeTag::Mp4(tag) => tag.insert_picture(picture),
            NativeTag::Id3v2(tag) => {
                tag.insert_picture(picture);
            }
        }
        Ok(())
    }

    pub(crate) fn save(&self, path: &Path) -> std::result::Result<(), String> {
        let options = WriteOptions::default();
        match self {
            NativeTag::Vorbis(tag) => tag.save_to_path(path, options).map_err(|e| e.to_string()),
            NativeTag::Mp4(tag) => tag.save_to_path(path, options).map_err(|e| e.to_string()),
            NativeTag::Id3v2(tag) => tag.save_to_path(path, options).map_err(|e| e.to_string()),
        }
    }
}

/// An ID3v2 tag as lofty can write it back whole.
fn decoded(tag: Id3v2Tag) -> Id3v2Tag {
    let mut decoded = Id3v2Tag::default();
    for mut frame in tag {
        if let Frame::Timestamp(date) = &frame
            && date.as_bytes(WriteOptions::default()).is_err()
            && let Ok(id) = FrameId::new(frame.id_str().to_string())
        {
            let text = date.timestamp.to_string();
            frame = Frame::Text(TextInformationFrame::new(id, date.encoding, text));
        }
        if let Frame::UserUrl(link) = &mut frame
            && link.encoding != TextEncoding::Latin1
        {
            link.encoding = TextEncoding::UTF8;
        }
        let flags = frame.flags();
        if flags.encryption.is_none() {
            frame.set_flags(FrameFlags {
                unsynchronisation: false,
                compression: false,
                data_length_indicator: None,
                ..flags
            });
        }
        decoded.insert(frame);
    }
    decoded
}

/// Put back a frame that lofty leaves out or cuts short: a date like `17.05.2020` or `2005-5-7`, or all but the last of several `WCOM` links.
fn restore(
    tag: &mut Id3v2Tag,
    raw: BinaryFrame<'static>,
) -> std::result::Result<(), FileParseError> {
    let id = raw.id().as_str();
    let (flags, version) = (FrameFlags::default(), Id3v2Version::V4);
    let content = &mut &*raw.data;
    let date = match id {
        "TDRC" | "TYER" => "TDRC",
        "TDOR" | "TORY" => "TDOR",
        "TDRL" => "TDRL",
        _ if id.starts_with('W') => {
            let Ok(id) = FrameId::new(id.to_string()) else {
                return Ok(());
            };
            let link = match id.as_str() {
                "WXXX" => ExtendedUrlFrame::parse(content, ParsingMode::Relaxed, flags, version)
                    .map(|link| link.map(Frame::UserUrl)),
                _ => UrlLinkFrame::parse(content, ParsingMode::Relaxed, id, flags)
                    .map(|link| link.map(Frame::Url)),
            };
            if let Ok(Some(link)) = link {
                tag.retain(|frame| *frame != link);
                tag.insert(Frame::Binary(raw));
            }
            return Ok(());
        }
        _ => return Ok(()),
    };
    let Ok(date) = FrameId::new(date) else {
        return Ok(());
    };
    let read = match tag.get(&date) {
        Some(Frame::Timestamp(date)) => date.timestamp.to_string(),
        Some(Frame::Text(date)) => date.value.to_string(),
        _ => String::new(),
    };
    if let Ok(Some(text)) =
        TextInformationFrame::parse(content, ParsingMode::Relaxed, date, flags, version)
        && (read.is_empty() || !read.starts_with(text.value.trim()))
    {
        tag.retain(|frame| frame.id() != text.id());
        tag.insert(Frame::Text(text));
    }
    Ok(())
}

/// The text and link frames of an ID3v2.3 or 2.4 tag with their bytes in the file.
fn raw_frames(
    file: &mut impl Read,
) -> std::result::Result<Vec<BinaryFrame<'static>>, FileParseError> {
    let mut header = [0; 10];
    file.read_exact(&mut header)?;
    let version = match header[3] {
        3 => Id3v2Version::V3,
        4 => Id3v2Version::V4,
        _ => return Ok(Vec::new()),
    };
    let encoded = header[5] & 0b1100_0000 != 0;
    if !header.starts_with(b"ID3") || encoded {
        return Ok(Vec::new());
    }
    let mut tag = Vec::new();
    file.take(synchsafe(&header[6..])).read_to_end(&mut tag)?;

    let mut frames = Vec::new();
    let mut rest = tag.as_slice();
    while let Some((head, tail)) = rest.split_first_chunk::<10>() {
        let size = match version {
            Id3v2Version::V4 => synchsafe(&head[4..8]),
            _ => head[4..8]
                .iter()
                .fold(0, |size, byte| size << 8 | u64::from(*byte)),
        };
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        let Some((content, next)) = tail.split_at_checked(size) else {
            break;
        };
        rest = next;
        match head[0] {
            0 => break,
            b'T' | b'W' => {}
            _ => continue,
        }
        if head[9] == 0
            && let Ok(id) = std::str::from_utf8(&head[..4])
            && let Ok(id) = FrameId::new(id.to_string())
        {
            frames.push(BinaryFrame::new(id, content.to_vec()));
        }
    }
    Ok(frames)
}

fn synchsafe(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |size, byte| size << 7 | u64::from(byte & 0x7f))
}

fn frame_key(frame: &Frame<'_>) -> Option<ItemKey> {
    let name = match frame {
        Frame::UserText(text) => &*text.description,
        frame => frame.id_str(),
    };
    ItemKey::from_key(TagType::Id3v2, name)
}

fn atom_key(ident: &AtomIdent<'_>) -> Option<ItemKey> {
    let name = match ident {
        AtomIdent::Fourcc(code) => code.iter().copied().map(char::from).collect(),
        AtomIdent::Freeform { mean, name } => format!("----:{mean}:{name}"),
    };
    ItemKey::from_key(TagType::Mp4Ilst, &name)
}

/// A file's tags with what lofty's conversion to generic ones leaves out: impossible ID3v2 dates and further MP4 values.
pub(crate) fn read_generic(
    path: &Path,
    options: ParseOptions,
) -> std::result::Result<TaggedFile, FileParseError> {
    let probe = Probe::open(path)?.options(options);
    Ok(match probe.file_type() {
        Some(FileType::Mpeg) => {
            let mut file = MpegFile::read_from(&mut probe.into_inner(), options)?;
            if let Some(tag) = file.remove_id3v2() {
                file.set_id3v2(decoded(tag));
            }
            file.into()
        }
        Some(FileType::Wav) => {
            let mut file = WavFile::read_from(&mut probe.into_inner(), options)?;
            if let Some(tag) = file.remove_id3v2() {
                file.set_id3v2(decoded(tag));
            }
            file.into()
        }
        Some(FileType::Mp4) => {
            let file = Mp4File::read_from(&mut probe.into_inner(), options)?;
            let further = file.ilst().map(further_values).unwrap_or_default();
            let mut tagged = TaggedFile::from(file);
            if let Some(tag) = tagged.primary_tag_mut() {
                for item in further {
                    tag.push(item);
                }
            }
            tagged
        }
        _ => probe.read()?,
    })
}

/// Every text an atom holds after its first.
fn further_values(tag: &Ilst) -> Vec<TagItem> {
    let mut further = Vec::new();
    for atom in tag {
        let Some(key) = atom_key(atom.ident()) else {
            continue;
        };
        for data in atom.data().skip(1) {
            if let AtomData::UTF8(text) | AtomData::UTF16(text) = data {
                further.push(TagItem::new(key, ItemValue::Text(text.clone())));
            }
        }
    }
    further
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{embedded_cover_bytes, read_metadata, read_tags, write_tags};
    use crate::models::{CoverChange, TrackEdits};
    use lofty::config::ParsingMode;
    use lofty::id3::v2::{CommentFrame, ExtendedTextFrame, PrivateFrame};
    use lofty::mp4::Atom;
    use lofty::picture::MimeType;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::io::MediaSourceStream;

    const FLAC: &[u8] = include_bytes!("testdata/tone.flac");
    const M4A: &[u8] = include_bytes!("testdata/tone.m4a");
    const MP3: &[u8] = include_bytes!("testdata/tone.mp3");
    const OPUS: &[u8] = include_bytes!("../../player/src/engine/testdata/tone_replaygain.opus");

    fn picture(kind: PictureType, bytes: &'static [u8]) -> Picture {
        Picture::unchecked(bytes.to_vec())
            .pic_type(kind)
            .mime_type(MimeType::Png)
            .build()
    }

    fn vorbis() -> NativeTag {
        let mut tag = VorbisComments::new();
        for (name, value) in [
            ("TITLE", "Old"),
            ("ARTIST", "Ana"),
            ("ARTIST", "Bob"),
            ("TRACKNUMBER", "3/12"),
            ("TOTALTRACKS", "12"),
            ("DISCNUMBER", "1"),
            ("MYCUSTOM", "keep"),
            ("MyRating", "5"),
            ("CUESHEET", "FILE x\nTRACK 01"),
            ("R128_TRACK_GAIN", "-900"),
            ("R128_ALBUM_GAIN", "-800"),
            ("RATING:me@example.com", "80"),
            ("DATE", "20050517"),
        ] {
            tag.push(name.into(), value.into());
        }
        let mut tag = NativeTag::Vorbis(tag);
        add_two_pictures(&mut tag);
        tag
    }

    fn mp4() -> NativeTag {
        let mut tag = Ilst::new();
        let texts = |values: &[&str]| {
            let values = values.iter().map(|value| AtomData::UTF8((*value).into()));
            values.collect::<Vec<_>>()
        };
        let freeform = |mean: &'static str, name: &'static str| AtomIdent::Freeform {
            mean: mean.into(),
            name: name.into(),
        };
        for (ident, data) in [
            (AtomIdent::Fourcc(*b"\xa9nam"), texts(&["Old"])),
            (AtomIdent::Fourcc(*b"\xa9ART"), texts(&["Ana", "Bob", "Cy"])),
            (AtomIdent::Fourcc(*b"\xa9gen"), texts(&["Rock", "Pop"])),
            (AtomIdent::Fourcc(*b"\xa9wrt"), texts(&["W1", "W2"])),
            (AtomIdent::Fourcc(*b"\xa9grp"), texts(&["Group"])),
            (
                AtomIdent::Fourcc(*b"stik"),
                vec![AtomData::SignedInteger(1)],
            ),
            (AtomIdent::Fourcc(*b"cpil"), vec![AtomData::Bool(true)]),
            (
                freeform("com.apple.iTunes", "MYOWN"),
                texts(&["mine", "too"]),
            ),
            (freeform("com.other", "Thing"), texts(&["other"])),
        ] {
            tag.insert(Atom::from_collection(ident, data).expect("values"));
        }
        tag.set_track(4);
        tag.set_track_total(9);
        let mut tag = NativeTag::Mp4(tag);
        add_two_pictures(&mut tag);
        tag
    }

    fn id3v2() -> NativeTag {
        let encoding = TextEncoding::UTF8;
        let text = |id: &'static str, value: &'static str| {
            let id = FrameId::new(id).expect("frame id");
            Frame::Text(TextInformationFrame::new(id, encoding, value))
        };
        let comment = |lang: [u8; 3], description: &'static str, value: &'static str| {
            Frame::Comment(CommentFrame::new(encoding, lang, description, value))
        };
        let user = |description: &'static str, value: &'static str| {
            Frame::UserText(ExtendedTextFrame::new(encoding, description, value))
        };
        let mut tag = Id3v2Tag::new();
        for frame in [
            text("TIT2", "Old"),
            text("TPE1", "Ana\0Bob"),
            text("TRCK", "3/9"),
            text("TCON", "Rock\0Pop"),
            text("TKEY", "Am"),
            comment(*b"eng", "", "main"),
            comment(*b"eng", "iTunNORM", " 00000A"),
            user("MYOWN", "mine"),
            Frame::Private(PrivateFrame::new("own", vec![1, 2, 3])),
        ] {
            tag.insert(frame);
        }
        let mut tag = NativeTag::Id3v2(tag);
        add_two_pictures(&mut tag);
        tag
    }

    fn add_two_pictures(tag: &mut NativeTag) {
        for (kind, bytes) in [
            (PictureType::CoverFront, b"front cover".as_slice()),
            (PictureType::CoverBack, b"back cover".as_slice()),
        ] {
            tag.add_picture(picture(kind, bytes)).expect("picture");
        }
    }

    /// Each kind of file with a tag full of fields, on disk.
    fn files(test: &str) -> (tempfile::TempDir, Vec<std::path::PathBuf>) {
        let dir = tempfile::Builder::new()
            .prefix(test)
            .tempdir()
            .expect("folder");
        let paths = [
            ("tone.flac", FLAC, vorbis()),
            ("tone.opus", OPUS, vorbis()),
            ("tone.m4a", M4A, mp4()),
            ("tone.mp3", MP3, id3v2()),
        ]
        .into_iter()
        .map(|(name, bytes, tag)| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).expect("audio");
            tag.save(&path).expect("tag");
            path
        })
        .collect();
        (dir, paths)
    }

    fn native(path: &Path) -> NativeTag {
        let file_type = FileType::from_path(path).expect("known type");
        let mut options = ParseOptions::new();
        options.parsing_mode(ParsingMode::Relaxed);
        NativeTag::read(path, file_type, options).expect("native tag")
    }

    /// Everything a file's tag holds, one entry per field.
    fn fields(path: &Path) -> Vec<String> {
        let mut fields: Vec<String> = match native(path) {
            NativeTag::Vorbis(tag) => tag
                .items()
                .map(|(name, value)| format!("{name}={value}"))
                .chain(tag.pictures().iter().map(|picture| format!("{picture:?}")))
                .collect(),
            NativeTag::Mp4(tag) => tag
                .into_iter()
                .map(|atom| format!("{:?}", (atom_key(atom.ident()), &atom)))
                .collect(),
            NativeTag::Id3v2(tag) => tag
                .into_iter()
                .map(|frame| format!("{:?}", (frame_key(&frame), &frame)))
                .collect(),
        };
        fields.sort();
        fields
    }

    fn packets(path: &Path) -> Vec<Box<[u8]>> {
        let mut hint = Hint::new();
        hint.with_extension(path.extension().and_then(|ext| ext.to_str()).expect("ext"));
        let file = File::open(path).expect("open");
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .expect("probe");
        std::iter::from_fn(|| format.next_packet().ok().flatten())
            .map(|packet| packet.data)
            .collect()
    }

    fn no_edits() -> TrackEdits {
        TrackEdits {
            keep_track_number: true,
            keep_disc_number: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_title_edit_changes_the_title_alone() {
        let (_dir, paths) = files("title");
        for path in paths {
            let (before, audio) = (fields(&path), packets(&path));
            assert!(!audio.is_empty(), "{path:?}");
            let edits = TrackEdits {
                title: Some("New".into()),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            let expected: Vec<String> = before
                .into_iter()
                .map(|field| field.replace("Old", "New"))
                .collect();
            assert_eq!(fields(&path), expected, "{path:?}");
            assert_eq!(packets(&path), audio, "{path:?}");
            assert_eq!(read_metadata(&path).expect("readable").track.title, "New");
        }
    }

    #[test]
    fn a_track_number_edit_keeps_the_total() {
        let (_dir, paths) = files("number");
        for path in paths {
            let total = read_tags(&path).expect("tags").track_total;
            assert!(total.is_some(), "{path:?}");
            let edits = TrackEdits {
                track_number: Some(7),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            assert_eq!(read_tags(&path).expect("tags").track_total, total);
            let track = read_metadata(&path).expect("readable").track;
            assert_eq!(track.track_number, Some(7), "{path:?}");
        }
    }

    fn pictures(path: &Path) -> Vec<Vec<u8>> {
        let mut pictures: Vec<Vec<u8>> = match native(path) {
            NativeTag::Vorbis(tag) => {
                let pictures = tag.pictures().iter();
                pictures.map(|(held, _)| held.data().to_vec()).collect()
            }
            NativeTag::Mp4(tag) => {
                let pictures = tag.pictures().into_iter().flatten();
                pictures.map(|held| held.data().to_vec()).collect()
            }
            NativeTag::Id3v2(tag) => tag
                .into_iter()
                .filter_map(|frame| match frame {
                    Frame::Picture(held) => Some(held.picture.data().to_vec()),
                    _ => None,
                })
                .collect(),
        };
        pictures.sort();
        pictures
    }

    #[test]
    fn a_new_cover_replaces_the_one_shown() {
        const NEW: &[u8] = b"\x89PNG\r\n\x1a\nnew cover";
        let (_dir, paths) = files("cover");
        for path in paths {
            let edits = TrackEdits {
                cover: CoverChange::Set(NEW.to_vec()),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            assert_eq!(embedded_cover_bytes(&path).as_deref(), Some(NEW));
            assert_eq!(pictures(&path), [b"back cover", NEW], "{path:?}");
        }
    }

    #[test]
    fn removing_the_cover_takes_only_the_picture_shown() {
        let (_dir, paths) = files("cover");
        for path in paths {
            let edits = TrackEdits {
                cover: CoverChange::Remove,
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            assert_eq!(pictures(&path), [b"back cover"], "{path:?}");
            write_tags(&path, &edits).expect("write");
            assert!(pictures(&path).is_empty(), "{path:?}");
        }
    }

    #[test]
    fn an_impossible_date_neither_blocks_an_edit_nor_gets_lost() {
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.mp3");
        std::fs::write(&path, MP3).expect("mp3");
        let mut tag = Id3v2Tag::new();
        let recorded = FrameId::new("TDRC").expect("frame id");
        tag.insert(Frame::Text(TextInformationFrame::new(
            recorded.clone(),
            TextEncoding::UTF8,
            "2005-13-01",
        )));
        tag.save_to_path(&path, WriteOptions::default())
            .expect("tag");
        let edit = |edits: TrackEdits| {
            write_tags(&path, &edits).expect("write");
            read_tags(&path).expect("tags").release_date
        };

        let titled = edit(TrackEdits {
            title: Some("New".into()),
            ..no_edits()
        });
        assert_eq!(titled, "2005");
        let NativeTag::Id3v2(tag) = native(&path) else {
            unreachable!("an MP3 holds an ID3v2 tag");
        };
        assert_eq!(tag.get_text(&recorded), Some("2005-13-01"));

        for date in ["2006-03-01", ""] {
            let edits = TrackEdits {
                release_date: Some(date.into()),
                ..no_edits()
            };
            assert_eq!(edit(edits), date);
        }
    }

    #[test]
    fn a_date_read_in_part_or_not_at_all_survives_an_edit_of_another_field() {
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.mp3");
        let recorded = FrameId::new("TDRC").expect("frame id");
        for text in [
            "17.05.2020",
            "Spring 2005",
            "2020 é",
            "2005-5-7",
            "2005-03-04 10:11:12",
            "2005-2006",
        ] {
            std::fs::write(&path, MP3).expect("mp3");
            let mut tag = Id3v2Tag::new();
            let date = TextInformationFrame::new(recorded.clone(), TextEncoding::UTF8, text);
            tag.insert(Frame::Text(date));
            tag.set_title("Old".into());
            tag.save_to_path(&path, WriteOptions::default())
                .expect("tag");
            for date in [None, Some("2020-05-17")] {
                let edits = TrackEdits {
                    title: Some("New".into()),
                    release_date: date.map(str::to_string),
                    ..no_edits()
                };
                write_tags(&path, &edits).expect("write");
                let NativeTag::Id3v2(tag) = native(&path) else {
                    unreachable!("an MP3 holds an ID3v2 tag");
                };
                assert_eq!(tag.title().as_deref(), Some("New"));
                match date {
                    None => assert_eq!(tag.get_text(&recorded), Some(text)),
                    Some(date) => assert_eq!(read_tags(&path).expect("tags").release_date, date),
                }
            }
        }
    }

    /// An ID3v2.3 tag of `frames`, in front of the audio.
    fn id3v23(frames: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut tag = Vec::new();
        for (id, content) in frames {
            tag.extend_from_slice(*id);
            tag.extend_from_slice(&(content.len() as u32).to_be_bytes());
            tag.extend_from_slice(&[0, 0]);
            tag.extend_from_slice(content);
        }
        let size = tag.len() as u32;
        let size = [21, 14, 7, 0].map(|shift| (size >> shift & 0x7f) as u8);
        [b"ID3\x03\x00\x00", size.as_slice(), &tag, MP3].concat()
    }

    fn utf16(text: &str) -> Vec<u8> {
        let words = [0xfeff].into_iter().chain(text.encode_utf16());
        words.flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn an_id3v23_date_in_two_frames_is_kept_whole() {
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.mp3");
        let mp3 = id3v23(&[
            (b"TYER", b"\x002005".to_vec()),
            (b"TDAT", b"\x000703".to_vec()),
        ]);
        std::fs::write(&path, mp3).expect("mp3");
        let edits = TrackEdits {
            title: Some("New".into()),
            ..no_edits()
        };
        write_tags(&path, &edits).expect("write");
        assert_eq!(read_tags(&path).expect("tags").release_date, "2005-03-07");
    }

    #[test]
    fn links_survive_an_edit_of_another_field() {
        let title = [&[1], utf16("Old").as_slice()].concat();
        let described = |description: &str, link: &[u8]| {
            [&[1], utf16(description).as_slice(), &[0, 0], link].concat()
        };
        let homepage = described("homepage", b"http://example.org/x");
        let shop = described("mağaza", b"http://example.org/y");
        let [first, second] = [b"http://example.org/a", b"http://example.org/b"];
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.mp3");
        let held = [homepage, first.to_vec(), shop, second.to_vec()];
        let mp3 = id3v23(&[
            (b"TIT2", title),
            (b"WXXX", held[0].clone()),
            (b"WCOM", held[1].clone()),
            (b"WXXX", held[2].clone()),
            (b"WCOM", held[3].clone()),
        ]);
        std::fs::write(&path, mp3).expect("mp3");
        for comment in ["One", "Two"] {
            let edits = TrackEdits {
                comment: Some(comment.into()),
                ..no_edits()
            };
            write_tags(&path, &edits).expect("write");
            assert_eq!(read_tags(&path).expect("tags").comment, comment);
            let mut file = File::open(&path).expect("open");
            let links: Vec<Vec<u8>> = raw_frames(&mut file)
                .expect("frames")
                .into_iter()
                .filter(|frame| frame.id().as_str().starts_with('W'))
                .map(|frame| frame.data.into_owned())
                .collect();
            assert_eq!(links, held);
        }
    }

    #[test]
    fn a_link_in_an_unsynchronised_tag_stays_latin1() {
        let description = utf16("homepage");
        let link = [&[1], &*description, &[0, 0], b"http://example.org/x"].concat();
        let mut mp3 = id3v23(&[(b"WXXX", link)]);
        mp3[5] = 0x80;
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.mp3");
        std::fs::write(&path, mp3).expect("mp3");
        let edits = TrackEdits {
            comment: Some("One".into()),
            ..no_edits()
        };
        write_tags(&path, &edits).expect("write");
        let mut file = File::open(&path).expect("open");
        let frames = raw_frames(&mut file).expect("frames");
        let link = frames.iter().find(|frame| frame.id().as_str() == "WXXX");
        let link = link.map(|frame| &*frame.data);
        assert_eq!(link, Some(b"\x03homepage\0http://example.org/x".as_slice()));
    }

    #[test]
    fn frames_written_unsynchronised_are_read_back_whole() {
        let mut mp3 = b"ID3\x04\x00\x80\x00\x00\x00\x1b".to_vec();
        mp3.extend_from_slice(b"TIT2\x00\x00\x00\x08\x00\x03\x00\x00\x00\x04\x03Old");
        mp3.extend_from_slice(b"TKEY\x00\x00\x00\x07\x00\x03\x00\x00\x00\x03\x03Am");
        let length = (mp3.len() - 10) as u8;
        mp3[9] = length;
        mp3.extend_from_slice(MP3);
        let dir = tempfile::tempdir().expect("folder");
        let path = dir.path().join("tone.mp3");
        std::fs::write(&path, mp3).expect("mp3");
        let edits = TrackEdits {
            composer: Some("Bach".into()),
            ..no_edits()
        };
        write_tags(&path, &edits).expect("write");
        let NativeTag::Id3v2(tag) = native(&path) else {
            unreachable!("an MP3 holds an ID3v2 tag");
        };
        let text = |id: &'static str| tag.get_text(&FrameId::new(id).expect("frame id"));
        assert_eq!(text("TIT2"), Some("Old"));
        assert_eq!(text("TKEY"), Some("Am"));
        assert_eq!(text("TCOM"), Some("Bach"));
    }
}
