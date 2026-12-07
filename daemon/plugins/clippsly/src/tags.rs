//! What an uploaded file's own tags say about it. Clippsly names a bare upload
//! after its file, so the upload carries these as form fields instead.

use std::io::Cursor;

use lofty::config::ParseOptions;
use lofty::file::TaggedFileExt;
use lofty::picture::{Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::ItemKey;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub track_number: Option<u32>,
    pub explicit: bool,
    pub cover: Option<Cover>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cover {
    pub data: Vec<u8>,
    pub filename: &'static str,
    pub content_type: &'static str,
}

/// An unreadable file has no tags; Clippsly still gets the audio.
pub fn read(content: &[u8]) -> Tags {
    let Ok(probe) = Probe::new(Cursor::new(content)).guess_file_type() else {
        return Tags::default();
    };
    let Ok(file) = probe
        .options(ParseOptions::new().read_properties(false))
        .read()
    else {
        return Tags::default();
    };
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Tags::default();
    };
    let text = |value: Option<std::borrow::Cow<'_, str>>| {
        value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let cover = file
        .tags()
        .iter()
        .find_map(|tag| best_picture(tag.pictures()))
        .and_then(cover);
    Tags {
        title: text(tag.title()),
        artist: text(tag.artist()),
        album: text(tag.album()),
        album_artist: text(tag.get_string(ItemKey::AlbumArtist).map(Into::into)),
        genre: text(tag.genre()),
        track_number: tag.track().filter(|number| *number > 0),
        explicit: tag
            .get_string(ItemKey::ParentalAdvisory)
            .is_some_and(is_explicit),
        cover,
    }
}

fn best_picture(pictures: &[Picture]) -> Option<&Picture> {
    pictures
        .iter()
        .find(|picture| picture.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())
}

/// Clippsly takes JPEG, PNG, WebP and GIF covers. Tag MIME types are often
/// wrong or missing, so the bytes decide.
fn cover(picture: &Picture) -> Option<Cover> {
    let data = picture.data();
    let (filename, content_type) = if data.starts_with(&[0xff, 0xd8, 0xff]) {
        ("cover.jpg", "image/jpeg")
    } else if data.starts_with(b"\x89PNG") {
        ("cover.png", "image/png")
    } else if data.starts_with(b"GIF8") {
        ("cover.gif", "image/gif")
    } else if data.len() > 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        ("cover.webp", "image/webp")
    } else {
        return None;
    };
    Some(Cover {
        data: data.to_vec(),
        filename,
        content_type,
    })
}

/// iTunes advisory: 1 (and 4 in some taggers) is explicit, 2 is clean.
fn is_explicit(value: &str) -> bool {
    matches!(value.trim(), "1" | "4")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::picture::MimeType;
    use lofty::tag::{Tag, TagType};

    /// A minimal MPEG frame header, enough for lofty to take the file as MP3.
    fn mp3_with(tag: Tag) -> Vec<u8> {
        let mut body = Vec::new();
        tag.dump_to(&mut body, WriteOptions::default()).unwrap();
        let frame = [0xff_u8, 0xfb, 0x90, 0x64];
        for _ in 0..8 {
            body.extend_from_slice(&frame);
            body.extend_from_slice(&[0; 413]);
        }
        body
    }

    #[test]
    fn id3_tags_become_upload_fields() {
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Song".into());
        tag.set_artist("Artist".into());
        tag.set_album("Album".into());
        tag.set_genre("Rock".into());
        tag.set_track(3);
        tag.insert_text(ItemKey::AlbumArtist, "Band".into());
        tag.insert_text(ItemKey::ParentalAdvisory, "1".into());
        tag.push_picture(
            Picture::unchecked(vec![0xff, 0xd8, 0xff, 0xe0, 1, 2])
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        let tags = read(&mp3_with(tag));
        assert_eq!(tags.title.as_deref(), Some("Song"));
        assert_eq!(tags.artist.as_deref(), Some("Artist"));
        assert_eq!(tags.album.as_deref(), Some("Album"));
        assert_eq!(tags.album_artist.as_deref(), Some("Band"));
        assert_eq!(tags.genre.as_deref(), Some("Rock"));
        assert_eq!(tags.track_number, Some(3));
        assert!(tags.explicit);
        let cover = tags.cover.unwrap();
        assert_eq!(cover.content_type, "image/jpeg", "the bytes beat the tag");
    }

    #[test]
    fn untagged_or_unreadable_files_have_no_tags() {
        assert_eq!(read(b"not audio at all"), Tags::default());
        assert_eq!(read(&[]), Tags::default());
    }

    #[test]
    fn clean_is_not_explicit() {
        assert!(is_explicit("1"));
        assert!(!is_explicit("2"));
        assert!(!is_explicit(""));
    }
}
