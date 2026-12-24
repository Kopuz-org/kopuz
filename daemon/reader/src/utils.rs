use std::fs;
use std::path::{Path, PathBuf};

const IMAGE_FORMATS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// The file extension an image's own bytes say it has; JPEG when they say nothing known.
pub fn detect_image_extension(data: &[u8]) -> &'static str {
    if data.len() >= 12 && &data[..8] == b"\x89PNG\r\n\x1a\n" {
        "png"
    } else if data.len() >= 3 && data[..3] == [0xFF, 0xD8, 0xFF] {
        "jpg"
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "webp"
    } else if data.len() >= 6 && (data[..6] == *b"GIF87a" || data[..6] == *b"GIF89a") {
        "gif"
    } else if data.len() >= 2 && data[..2] == [0x42, 0x4D] {
        "bmp"
    } else {
        "jpg"
    }
}

const TRACK_COVER: &str = "track-cover-";

/// What the file name of a picture kept for one track starts with.
pub fn track_cover_prefix(key: &str) -> String {
    format!("{TRACK_COVER}{}-", crate::metadata::fnv(key.as_bytes()))
}

/// Whether a picture is kept for a track, even where an album shows it.
pub fn is_track_cover(path: &Path) -> bool {
    named_like(path, TRACK_COVER)
}

fn named_like(path: &Path, prefix: &str) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(prefix))
}

/// The picture kept for this track itself; any other cover it shows is its album's.
pub fn own_cover(track: &crate::Track) -> Option<String> {
    let prefix = track_cover_prefix(&track.id.key());
    track.cover.clone().filter(|cover| {
        let path = Path::new(cover);
        named_like(path, &prefix) && path.exists()
    })
}

fn remove_stale_cover_variants(album_id: &str, cache_dir: &Path, keep_path: &Path) {
    for extension in ["jpg", "png", "webp", "gif", "bmp", "tif"] {
        let candidate = cache_dir.join(format!("{album_id}.{extension}"));
        if candidate != keep_path {
            let _ = fs::remove_file(candidate);
        }
    }
}

pub fn find_folder_cover(dir: &Path) -> Option<PathBuf> {
    let files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    let names = files
        .iter()
        .filter_map(|path| path.file_name().and_then(|name| name.to_str()));
    let chosen = folder_cover_name(names)?.to_string();
    files
        .into_iter()
        .find(|path| path.file_name().and_then(|name| name.to_str()) == Some(chosen.as_str()))
}

/// The album art among a folder's file `names`: a `cover`, `folder` or similar image, or the
/// folder's only other image when it has exactly one that is not plainly something else.
pub fn folder_cover_name<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let candidates = [
        "cover",
        "folder",
        "album",
        "thumbnail",
        "default",
        "hqdefault",
        "maxresdefault",
        "preview",
    ];

    let mut fallback_image = None;
    let mut has_multiple_fallbacks = false;
    let mut best: Option<(usize, &str)> = None;

    for name in names {
        // macOS writes `._name` metadata beside files on shares; it is not an image.
        if name.starts_with("._") {
            continue;
        }
        let path = Path::new(name);
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };

        if IMAGE_FORMATS.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
            if let Some(pos) = candidates.iter().position(|c| c.eq_ignore_ascii_case(stem)) {
                if best.is_none_or(|(held, _)| pos < held) {
                    best = Some((pos, name));
                }
            } else if is_safe_fallback_cover(stem) {
                if fallback_image.is_some() {
                    has_multiple_fallbacks = true;
                    fallback_image = None;
                } else if !has_multiple_fallbacks {
                    fallback_image = Some(name);
                }
            }
        }
    }
    best.map(|(_, name)| name).or(fallback_image)
}

fn is_safe_fallback_cover(stem: &str) -> bool {
    !matches!(
        stem.to_ascii_lowercase().as_str(),
        "artist"
            | "background"
            | "back"
            | "banner"
            | "booklet"
            | "cd"
            | "disc"
            | "label"
            | "logo"
            | "spine"
    )
}

/// Where an image's format comes in order of preference, or `None` for any other file.
pub(crate) fn image_format(path: &Path) -> Option<usize> {
    let extension = path.extension()?;
    IMAGE_FORMATS
        .iter()
        .position(|format| extension.eq_ignore_ascii_case(format))
}

pub fn is_artist_image_file(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("artist"))
        && image_format(path).is_some()
}

/// Parse `(disc, track)` from common audio filenames when tags omit track numbers:
/// `01 - Song.flac`, `11. Title.mp3`, `04_Intro.wav`, `2-03 Track.flac`, `CD1-05 Track.mp3`.
/// Four-digit prefixes (>= 1000, e.g. `1999 - Live.flac`) are treated as years, not tracks.
pub fn filename_disc_and_track(path: &Path) -> (Option<u32>, Option<u32>) {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return (None, None);
    };
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        return (None, None);
    }

    // Handle optional `CD1-05 ...` / `Disc 2 - 03 ...` prefix.
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["cd", "disc", "disk"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rest = rest.trim_start_matches([' ', '-', '_', '.']);
            let disc_digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(disc) = disc_digits.parse::<u32>()
                && (1..=99).contains(&disc)
            {
                let after_disc = &rest[disc_digits.len()..];
                if after_disc.starts_with(['-', '_', '.', ' ']) {
                    let after_sep = after_disc.trim_start_matches(['-', '_', '.', ' ']);
                    let track_digits: String =
                        after_sep.chars().take_while(char::is_ascii_digit).collect();
                    if (1..=3).contains(&track_digits.len())
                        && let Ok(track) = track_digits.parse::<u32>()
                        && (1..=999).contains(&track)
                    {
                        let tail = &after_sep[track_digits.len()..];
                        if tail.is_empty() || tail.starts_with([' ', '-', '_', '.', ')']) {
                            return (Some(disc), Some(track));
                        }
                    }
                }
            }
        }
    }

    // Handle leading digits: `2-03 Song` / `1.04 Song` (disc + track) or `11 - Song` (track).
    let first_digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    if first_digits.is_empty() || first_digits.len() > 3 {
        return (None, None);
    }
    let Ok(first) = first_digits.parse::<u32>() else {
        return (None, None);
    };
    if first == 0 {
        return (None, None);
    }
    let rest = &trimmed[first_digits.len()..];
    // Disc-Track form: `1-02 Title` or `2.05 Title` where first is 1..=99 and second is 2-3 digits.
    // Reject date patterns like `12-25-2024` where a third numeric segment follows `-` or `.`.
    if (rest.starts_with('-') || rest.starts_with('.')) && first <= 99 {
        let after_delim = &rest[1..];
        let second_digits: String = after_delim
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if (2..=3).contains(&second_digits.len())
            && let Ok(track) = second_digits.parse::<u32>()
            && (1..=999).contains(&track)
        {
            let tail = &after_delim[second_digits.len()..];
            let looks_like_date = tail
                .strip_prefix(['-', '.'])
                .is_some_and(|s| s.chars().next().is_some_and(|c| c.is_ascii_digit()));
            if !looks_like_date && (tail.is_empty() || tail.starts_with([' ', '-', '_', '.', ')']))
            {
                return (Some(first), Some(track));
            }
        }
    }
    // A digit after the delimiter makes it part of the title: `24-7 Love`, `3.5 Inches`, `9-5`.
    if rest.starts_with(['-', '.']) && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
        return (None, None);
    }
    // Require an explicit delimiter (`-`, `_`, `.`, `)`) or a zero-padded / space-then-dash
    // prefix (`01 Song`, `11 - Song`) so artist names like `50 Cent` or `21 Savage` aren't parsed as track numbers.
    if rest.starts_with(['-', '_', '.', ')'])
        || (rest.starts_with(' ')
            && (first_digits.starts_with('0') || rest.trim_start().starts_with(['-', '–', '—'])))
        || (rest.is_empty() && first_digits.len() == 2)
    {
        return (None, Some(first));
    }
    (None, None)
}

pub fn filename_track_number(path: &Path) -> Option<u32> {
    filename_disc_and_track(path).1
}

pub fn filename_disc_number(path: &Path) -> Option<u32> {
    filename_disc_and_track(path).0
}

/// Disc number from a "Disc 2", "CD2 - Live", "Disc 1 of 2" or "[CD1]" directory name; past 99 it is a year, not a disc.
pub fn disc_of(dir_name: &str) -> Option<u32> {
    let lower = dir_name
        .trim()
        .trim_start_matches(['[', '('])
        .to_ascii_lowercase();
    let rest = lower
        .strip_prefix("disc")
        .or_else(|| lower.strip_prefix("disk"))
        .or_else(|| lower.strip_prefix("cd"))?;
    let digits: String = rest
        .trim_start_matches([' ', '-', '_', '.'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<u32>().ok().filter(|n| (1..=99).contains(n))
}

/// The disc a file in a disc folder ("CD1", "Disc 2 of 2") belongs to, for a file whose tags name none.
pub fn folder_disc(track_path: &Path) -> Option<u32> {
    disc_of(track_path.parent()?.file_name()?.to_str()?)
}

pub fn save_cover(
    album_id: &str,
    data: &[u8],
    extension: Option<&str>,
    cache_dir: &Path,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(cache_dir)?;
    let extension = extension.unwrap_or_else(|| detect_image_extension(data));
    let path = cache_dir.join(format!("{album_id}.{extension}"));

    remove_stale_cover_variants(album_id, cache_dir, &path);
    fs::write(&path, data)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_cover_is_chosen_by_name() {
        assert_eq!(
            folder_cover_name(["01.flac", "Front.PNG", "cover.jpg"]),
            Some("cover.jpg")
        );
        assert_eq!(folder_cover_name(["01.flac", "scan.jpg"]), Some("scan.jpg"));
        assert_eq!(folder_cover_name(["back.jpg", "01.flac"]), None);
        assert_eq!(folder_cover_name(["a.jpg", "b.jpg"]), None);
        assert_eq!(folder_cover_name(["._cover.jpg", "01.flac"]), None);
    }
    use std::fs::File;

    #[test]
    fn disc_of_parses_disc_folder_names() {
        assert_eq!(disc_of("Disc 2"), Some(2));
        assert_eq!(disc_of("disk3"), Some(3));
        assert_eq!(disc_of("CD-1"), Some(1));
        assert_eq!(disc_of("Live in Tokyo"), None);
        assert_eq!(disc_of("Disc"), None);
        assert_eq!(disc_of("CD1 - Live"), Some(1));
        assert_eq!(disc_of("Disc 1 of 2"), Some(1));
        assert_eq!(disc_of("[CD2]"), Some(2));
        assert_eq!(disc_of("Disco Inferno"), None);
        assert_eq!(disc_of("CD 2000"), None);
    }

    #[test]
    fn filename_track_and_disc_fallback_and_year_guard() {
        assert_eq!(
            filename_track_number(Path::new("/m/11 - Title.flac")),
            Some(11)
        );
        assert_eq!(
            filename_track_number(Path::new("/m/01. Intro.mp3")),
            Some(1)
        );
        assert_eq!(
            filename_track_number(Path::new("/m/04_Interlude.wav")),
            Some(4)
        );
        assert_eq!(
            filename_disc_number(Path::new("/m/2-03 Song.flac")),
            Some(2)
        );
        assert_eq!(
            filename_track_number(Path::new("/m/2-03 Song.flac")),
            Some(3)
        );
        assert_eq!(
            filename_disc_number(Path::new("/m/CD1-05 Track.mp3")),
            Some(1)
        );
        assert_eq!(
            filename_track_number(Path::new("/m/CD1-05 Track.mp3")),
            Some(5)
        );
        // 4-digit year must not be misread as a track number.
        assert_eq!(
            filename_track_number(Path::new("/m/1999 - Live.flac")),
            None
        );
        assert_eq!(filename_track_number(Path::new("/m/NoNumber.flac")), None);
        for title in [
            "24-7 Love",
            "3.5 Inches",
            "9-5",
            "1-800-273-8255",
            "12-25-2024 Live",
        ] {
            let path = format!("/m/{title}.flac");
            assert_eq!(filename_track_number(Path::new(&path)), None, "{title}");
        }
    }

    #[test]
    fn only_a_picture_named_artist_is_the_artists() {
        let taken = |name: &str| is_artist_image_file(Path::new(name));
        assert!(taken("/m/Ada/Artist.JPG") && taken("/m/Ada/artist.webp"));
        assert!(!taken("/m/Ada/artist.txt") && !taken("/m/Ada/artist"));
        assert!(!taken("/m/Ada/banner.jpg"), "too wide for a portrait");
    }

    #[test]
    fn an_artist_folder_with_several_images_has_one_favorite() {
        let mut images = ["artist.webp", "artist.png", "Artist.JPG", "artist.jpeg"];
        images.sort_by_key(|name| image_format(Path::new(name)));
        assert_eq!(
            images,
            ["Artist.JPG", "artist.jpeg", "artist.png", "artist.webp"]
        );
    }

    #[test]
    fn test_find_folder_cover() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir_path = std::env::temp_dir().join(format!("kopuz_test_dir_{nanos}"));
        std::fs::create_dir_all(&dir_path).unwrap();

        assert!(find_folder_cover(&dir_path).is_none());

        File::create(dir_path.join("song.mp3")).unwrap();
        File::create(dir_path.join("readme.txt")).unwrap();
        assert!(find_folder_cover(&dir_path).is_none());

        let random_image = dir_path.join("random_picture.jpg");
        File::create(&random_image).unwrap();
        assert_eq!(find_folder_cover(&dir_path), Some(random_image.clone()));

        let cover_image = dir_path.join("cover.png");
        File::create(&cover_image).unwrap();

        assert_eq!(find_folder_cover(&dir_path), Some(cover_image.clone()));

        std::fs::remove_file(cover_image).unwrap();
        std::fs::remove_file(random_image).unwrap();
        let hq_image = dir_path.join("hqdefault.webp");
        File::create(&hq_image).unwrap();
        assert_eq!(find_folder_cover(&dir_path), Some(hq_image));

        std::fs::remove_file(dir_path.join("hqdefault.webp")).unwrap();
        File::create(dir_path.join("random_picture.jpg")).unwrap();
        File::create(dir_path.join("other_picture.png")).unwrap();
        assert!(find_folder_cover(&dir_path).is_none());

        let _ = std::fs::remove_dir_all(&dir_path);
    }
}
