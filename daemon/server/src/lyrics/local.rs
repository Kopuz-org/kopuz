use std::path::{Path, PathBuf};

use super::{LyricLine, Lyrics, has_usable_line_timing, lrc::parse_lrc, lrc_has_usable_timing};

pub(super) async fn fetch_local_lrc(audio_path: &str) -> Option<Lyrics> {
    let path = audio_path.to_string();
    tokio::task::spawn_blocking(move || read_local_lyrics_blocking(&path))
        .await
        .ok()?
}

fn lyrics_from_text(content: String) -> Option<Lyrics> {
    let trimmed = content.trim_start_matches('\u{feff}');
    if trimmed.trim().is_empty() {
        return None;
    }
    let lines = if lrc_has_usable_timing(trimmed) {
        parse_lrc(trimmed)
    } else {
        Vec::new()
    };
    if has_usable_line_timing(&lines) {
        Some(Lyrics::Synced(lines))
    } else {
        Some(Lyrics::Plain(trimmed.to_string()))
    }
}

fn read_local_lyrics_blocking(audio_path: &str) -> Option<Lyrics> {
    if let Some(content) = read_local_lrc(audio_path)
        && let Some(lyrics) = lyrics_from_text(content)
    {
        return Some(lyrics);
    }
    read_embedded_lyrics(audio_path)
}

fn read_id3v2_sylt(tag: &lofty::tag::Tag) -> Option<Lyrics> {
    use lofty::config::ParsingMode;
    use lofty::id3::v2::{
        Frame, Id3v2Tag, SyncTextContentType, SynchronizedTextFrame, TimestampFormat,
    };
    use lofty::tag::TagType;

    if tag.tag_type() != TagType::Id3v2 {
        return None;
    }
    let id3v2 = Id3v2Tag::from(tag.clone());
    for frame in &id3v2 {
        let Frame::Binary(binary) = frame else {
            continue;
        };
        if binary.id().as_str() != "SYLT" {
            continue;
        }
        let Ok(sylt) =
            SynchronizedTextFrame::parse(&binary.data, ParsingMode::Relaxed, binary.flags())
        else {
            continue;
        };
        if sylt.content_type != SyncTextContentType::Lyrics
            || sylt.timestamp_format != TimestampFormat::MS
        {
            continue;
        }
        let lines: Vec<LyricLine> = sylt
            .content
            .into_iter()
            .filter_map(|(ms, text)| {
                let trimmed = text.trim();
                (!trimmed.is_empty()).then(|| LyricLine {
                    start_time: f64::from(ms) / 1000.0,
                    end_time: None,
                    text: trimmed.to_string(),
                    chunks: Vec::new(),
                    parent_line_index: None,
                    background: false,
                    opposite_turn: false,
                })
            })
            .collect();
        if has_usable_line_timing(&lines) {
            return Some(Lyrics::Synced(lines));
        }
    }
    None
}

fn read_embedded_lyrics(audio_path: &str) -> Option<Lyrics> {
    use lofty::file::TaggedFileExt;
    use lofty::probe::Probe;
    use lofty::tag::{ItemKey, Tag};

    let tagged = Probe::open(audio_path).ok()?.read().ok()?;
    let primary = tagged.primary_tag();
    let tags: Vec<&Tag> = primary
        .into_iter()
        .chain(
            tagged
                .tags()
                .iter()
                .filter(|tag| !primary.is_some_and(|p| std::ptr::eq(p, *tag))),
        )
        .collect();

    for tag in &tags {
        if let Some(synced) = read_id3v2_sylt(tag) {
            return Some(synced);
        }
    }

    for tag in tags {
        for key in [ItemKey::Lyrics, ItemKey::UnsyncLyrics] {
            if let Some(text) = tag
                .get_string(key)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                && let Some(lyrics) = lyrics_from_text(text)
            {
                return Some(lyrics);
            }
        }
    }
    None
}

fn read_local_lrc(audio_path: &str) -> Option<String> {
    std::fs::read_to_string(sidecar(audio_path)?).ok()
}

pub(super) fn sidecar_written(audio_path: &str) -> Option<u128> {
    let written = sidecar(audio_path)?.metadata().ok()?.modified().ok()?;
    let since = written.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_nanos())
}

fn sidecar(audio_path: &str) -> Option<PathBuf> {
    let audio = Path::new(audio_path);

    let stem_lrc = audio.with_extension("lrc");
    if stem_lrc.is_file() {
        return Some(stem_lrc);
    }

    let appended = PathBuf::from(format!("{audio_path}.lrc"));
    if appended.is_file() {
        return Some(appended);
    }

    let parent = audio.parent()?;
    let file_name = audio.file_name()?.to_string_lossy().to_lowercase();
    let stem = audio
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase());

    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        let path = entry.path();
        if path
            .extension()
            .map(|e| !e.eq_ignore_ascii_case("lrc"))
            .unwrap_or(true)
        {
            continue;
        }
        let Some(cand_name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
            continue;
        };
        let matches_appended = cand_name == format!("{file_name}.lrc");
        let matches_stem = stem
            .as_ref()
            .is_some_and(|s| cand_name == format!("{s}.lrc"));
        if matches_appended || matches_stem {
            return Some(path);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::TextEncoding;
    use lofty::config::WriteOptions;
    use lofty::id3::v2::{
        BinaryFrame, Frame, FrameId, Id3v2Tag, SyncTextContentType, SynchronizedTextFrame,
        TimestampFormat,
    };
    use lofty::tag::{ItemKey, Tag, TagExt, TagType};
    use std::borrow::Cow;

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
    fn reads_id3v2_uslt_lyrics_from_wav_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav_path = dir.path().join("track.wav");
        std::fs::write(&wav_path, silent_wav()).expect("wav");

        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::UnsyncLyrics, "Line one\nLine two".to_string());
        tag.save_to_path(&wav_path, WriteOptions::default())
            .expect("save tag");

        let lyrics = read_local_lyrics_blocking(wav_path.to_str().expect("utf8"));
        assert_eq!(
            lyrics,
            Some(Lyrics::Plain("Line one\nLine two".to_string()))
        );
    }

    #[test]
    fn reads_id3v2_sylt_synced_lyrics_from_wav_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav_path = dir.path().join("synced.wav");
        std::fs::write(&wav_path, silent_wav()).expect("wav");

        let sylt = SynchronizedTextFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            TimestampFormat::MS,
            SyncTextContentType::Lyrics,
            None,
            vec![
                (1_000, "First line".to_string()),
                (3_500, "Second line".to_string()),
            ],
        );
        let bytes = sylt.as_bytes(WriteOptions::default()).expect("encode sylt");
        let mut id3v2 = Id3v2Tag::new();
        id3v2.insert(Frame::Binary(BinaryFrame::new(
            FrameId::Valid(Cow::Borrowed("SYLT")),
            bytes,
        )));
        id3v2
            .save_to_path(&wav_path, WriteOptions::default())
            .expect("save id3v2");

        let lyrics = read_local_lyrics_blocking(wav_path.to_str().expect("utf8"));
        match lyrics {
            Some(Lyrics::Synced(lines)) => {
                assert_eq!(lines.len(), 2);
                assert_eq!(lines[0].text, "First line");
                assert!((lines[0].start_time - 1.0).abs() < 1e-6);
                assert_eq!(lines[1].text, "Second line");
                assert!((lines[1].start_time - 3.5).abs() < 1e-6);
            }
            other => panic!("expected synced lyrics from SYLT, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn bom_does_not_hide_first_line_timestamp() {
        let dir = tempfile::tempdir().expect("tempdir");
        let song = dir.path().join("song.flac");
        std::fs::write(
            song.with_extension("lrc"),
            "\u{feff}[00:01.00]First line\n[00:05.00]Second line\n",
        )
        .expect("lrc");
        let Some(Lyrics::Synced(lines)) = fetch_local_lrc(&song.to_string_lossy()).await else {
            panic!("synced lyrics");
        };
        let words: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(words, ["First line", "Second line"]);
    }
}
