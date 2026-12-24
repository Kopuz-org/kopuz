use std::path::{Path, PathBuf};

use super::{Lyrics, has_usable_line_timing, lrc::parse_lrc, lrc_has_usable_timing};

pub(super) async fn fetch_local_lrc(audio_path: &str) -> Option<Lyrics> {
    let content = read_local_lrc(audio_path).or_else(|| read_embedded_lyrics(audio_path))?;
    // Some editors start a file with a byte order mark, which would hide the first line's time.
    let content = content.trim_start_matches('\u{feff}');
    if content.trim().is_empty() {
        return None;
    }
    let lines = if lrc_has_usable_timing(content) {
        parse_lrc(content)
    } else {
        Vec::new()
    };
    if has_usable_line_timing(&lines) {
        Some(Lyrics::Synced(lines))
    } else {
        Some(Lyrics::Plain(content.to_string()))
    }
}

fn read_embedded_lyrics(audio_path: &str) -> Option<String> {
    use lofty::file::TaggedFileExt;
    use lofty::probe::Probe;
    use lofty::tag::ItemKey;

    let tagged = Probe::open(audio_path).ok()?.read().ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.get_string(ItemKey::Lyrics)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
}

fn read_local_lrc(audio_path: &str) -> Option<String> {
    std::fs::read_to_string(sidecar(audio_path)?).ok()
}

/// When the `.lrc` beside a track was last written, in nanoseconds; `None` for a track without one.
pub(super) fn sidecar_written(audio_path: &str) -> Option<u128> {
    let written = sidecar(audio_path)?.metadata().ok()?.modified().ok()?;
    let since = written.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_nanos())
}

/// The `.lrc` beside a track, `song.lrc` or `song.flac.lrc` in any case.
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

    #[tokio::test]
    async fn a_byte_order_mark_does_not_cost_the_first_line() {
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
