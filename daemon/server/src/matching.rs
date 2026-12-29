//! Whether a row is the song or album someone else named, for share links and Jam, and the text folding search and lyrics share.

use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

const FEATURED: [&str; 4] = [" feat. ", " feat ", " ft. ", " featuring "];
const GUEST: &[&str] = &["feat", "ft", "featuring"];

/// Lowercased alphanumeric words without Latin accents or punctuation; empty when no letters or digits appear.
pub(crate) fn fold_words(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut gap = false;
    let spelled = text.replace(['\'', '’', '‘', 'ʼ', '`', '´'], "");
    let spelled = spelled.replace(['&', '+'], " and ");
    for c in spelled.nfkd().flat_map(char::to_lowercase) {
        if matches!(c, '\u{300}'..='\u{36f}') {
            continue;
        }
        if !c.is_alphanumeric() && !is_combining_mark(c) {
            gap = true;
            continue;
        }
        if std::mem::take(&mut gap) && !folded.is_empty() {
            folded.push(' ');
        }
        folded.push(if c == 'ı' { 'i' } else { c });
    }
    folded
}

/// Lowercased words without Latin accents or punctuation, keeping symbol-only names intact.
pub fn fold(text: &str) -> String {
    let folded = fold_words(text);
    if folded.is_empty() {
        return text.trim().to_lowercase();
    }
    folded
}

/// Split `text` into unbracketed and balanced bracketed slices, including fullwidth brackets.
pub(crate) fn split_bracketed(text: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(['(', '[', '{', '（', '［', '【']) {
        if open > 0 {
            out.push((&rest[..open], false));
        }
        let inside = &rest[open..];
        let mut depth = 0usize;
        let end = inside
            .char_indices()
            .find_map(|(index, c)| {
                if matches!(c, '(' | '[' | '{' | '（' | '［' | '【') {
                    depth += 1;
                } else if matches!(c, ')' | ']' | '}' | '）' | '］' | '】') {
                    depth -= 1;
                }
                (depth == 0).then_some(index + c.len_utf8())
            })
            .unwrap_or(inside.len());
        out.push((&inside[..end], true));
        rest = &inside[end..];
    }
    if !rest.is_empty() {
        out.push((rest, false));
    }
    out
}

/// Split `text` at whitespace-bounded ASCII, en, and em dashes.
pub(crate) fn split_at_dashes(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut from = 0;
    for (at, dash) in text.match_indices(['-', '–', '—']) {
        let after = at + dash.len();
        if text[..at].ends_with(char::is_whitespace)
            && text[after..].starts_with(char::is_whitespace)
        {
            pieces.push(&text[from..at]);
            from = after;
        }
    }
    pieces.push(&text[from..]);
    pieces
}

/// Byte offset of the first whitespace-delimited featured-artist marker in `text`.
pub(crate) fn guest_at(text: &str) -> Option<usize> {
    let mut at = 0;
    text.split_inclusive(char::is_whitespace).find_map(|word| {
        let start = at;
        at += word.len();
        let clean = word.trim().trim_end_matches('.').to_ascii_lowercase();
        GUEST.contains(&clean.as_str()).then_some(start)
    })
}

/// Folded and without spaces, since "AC/DC" and "ACDC" are one name.
fn key(text: &str) -> String {
    fold(text).replace(' ', "")
}

/// What a service adds to a title that names no other recording: a credit, a remaster, a video's or release's kind.
fn is_label(text: &str) -> bool {
    let folded = fold(text);
    let words: Vec<&str> = folded.split(' ').collect();
    if matches!(words[0], "feat" | "ft" | "featuring") {
        return words.len() > 1;
    }
    let numbered = |word: &str| word.starts_with(|c: char| c.is_ascii_digit());
    let remaster = |word: &str| matches!(word, "remaster" | "remastered");
    let video = |word: &str| {
        matches!(
            word,
            "official" | "lyric" | "lyrics" | "video" | "audio" | "visualizer" | "visualiser"
        )
    };
    matches!(folded.as_str(), "single" | "ep")
        || (words.iter().any(|word| remaster(word))
            && words.iter().all(|word| {
                remaster(word)
                    || numbered(word)
                    || matches!(
                        *word,
                        "digital" | "digitally" | "stereo" | "version" | "edition" | "anniversary"
                    )
            }))
        || (words.iter().any(|word| video(word))
            && words
                .iter()
                .all(|word| video(word) || matches!(*word, "music" | "hd" | "hq" | "4k")))
}

/// `title` without the labels services add to it.
fn plain_title(title: &str) -> String {
    let mut kept = String::with_capacity(title.len());
    for (segment, bracketed) in split_bracketed(title.trim()) {
        if bracketed {
            if !is_label(segment) {
                kept.push_str(segment);
            }
            continue;
        }
        let pieces: Vec<&str> = split_at_dashes(segment)
            .into_iter()
            .map(|piece| {
                let cut = guest_at(piece).filter(|&at| at > 0).unwrap_or(piece.len());
                &piece[..cut]
            })
            .collect();
        kept.push_str(&pieces.join(" - "));
    }
    let mut pieces = split_at_dashes(&kept);
    while pieces.len() > 1 && pieces.last().is_some_and(|tail| is_label(tail)) {
        pieces.pop();
    }
    let joined = pieces
        .into_iter()
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>()
        .join(" - ");
    let plain = joined.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.is_empty() {
        title.trim().to_string()
    } else {
        plain
    }
}

/// Everyone an artist line credits, however the service joins them.
fn credited(artist: &str) -> Vec<String> {
    let mut names = artist.to_lowercase();
    for mark in FEATURED.iter().chain(&[" x ", " vs. ", " vs ", " and "]) {
        names = names.replace(mark, ",");
    }
    names
        .split([',', ';', '&', '+', '/', '、', '×'])
        .map(artist_key)
        .filter(|name| !name.is_empty())
        .collect()
}

fn artist_key(name: &str) -> String {
    let folded = fold(name);
    folded
        .strip_prefix("the ")
        .unwrap_or(&folded)
        .replace(' ', "")
}

/// Whether both are one artist's name.
pub fn same_artist(have: &str, want: &str) -> bool {
    let want = artist_key(want);
    !want.is_empty() && artist_key(have) == want
}

/// Whether the artist line `have` credits the one artist `name`.
pub fn credits_artist(have: &str, name: &str) -> bool {
    same_artist(have, name) || credited(have).contains(&artist_key(name))
}

/// Whether both lines name the same artists; one may leave out guests the other credits.
fn artists_agree(have: &str, want: &str) -> bool {
    if same_artist(have, want) {
        return true;
    }
    let (have, want) = (credited(have), credited(want));
    let within = |some: &[String], all: &[String]| {
        !some.is_empty() && some.iter().all(|name| all.contains(name))
    };
    within(&want, &have) || within(&have, &want)
}

/// How well a row fits the title and artist asked for, higher being closer.
/// `None` unless there is a title and every name given agrees: a near miss is another song.
pub fn rank(title: &str, artist: &str, want_title: &str, want_artist: &str) -> Option<u8> {
    let wanted = key(&plain_title(want_title));
    if wanted.is_empty() || key(&plain_title(title)) != wanted {
        return None;
    }
    if !want_artist.trim().is_empty() && !artists_agree(artist, want_artist) {
        return None;
    }
    let same = |have: &str, want: &str| u8::from(key(have) == key(want));
    Some(same(title, want_title) * 2 + same(artist, want_artist))
}

/// What to search for to find a song or album: as named, then by its first artist and plain title.
pub fn queries(artist: &str, title: &str) -> Vec<String> {
    let lower = artist.to_ascii_lowercase();
    let lead = FEATURED
        .iter()
        .chain(&[",", ";", " & "])
        .filter_map(|mark| lower.find(mark))
        .min()
        .map_or(artist, |end| &artist[..end]);
    let mut queries = Vec::new();
    for query in [
        format!("{} {}", artist.trim(), title.trim()),
        format!("{} {}", lead.trim(), plain_title(title)),
    ] {
        let query = query.trim().to_string();
        if !query.is_empty() && !queries.contains(&query) {
            queries.push(query);
        }
    }
    queries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_drops_case_accents_and_punctuation() {
        assert_eq!(
            fold("İçimdeki Çocuk Ağlıyor"),
            fold("içimdeki çocuk ağlıyor")
        );
        assert_eq!(fold("Sil Baştan"), "sil bastan");
        assert_eq!(fold("Don’t  Stop!"), fold("dont stop"));
        assert_eq!(fold("Rock & Roll"), "rock and roll");
        assert_eq!(fold("Ｆｕｌｌ"), "full");
        assert_eq!(fold(" !!! "), "!!!");
        assert_eq!(fold("محمد عبد الوهاب"), "محمد عبد الوهاب");
        assert_ne!(fold("ハハ"), fold("ババ"));
    }

    #[test]
    fn the_same_song_matches_however_a_service_writes_it() {
        for (title, artist, want_title, want_artist) in [
            (
                "Long Player One",
                "Aurora Fixture",
                "long player one",
                "AURORA FIXTURE",
            ),
            (
                "Hey Jude",
                "The Beatles",
                "Hey Jude - Remastered 2015",
                "Beatles",
            ),
            (
                "Hey Jude (2015 Remaster)",
                "The Beatles",
                "Hey Jude",
                "The Beatles",
            ),
            (
                "Under Pressure",
                "Queen & David Bowie",
                "Under Pressure",
                "Queen, David Bowie",
            ),
            (
                "Get Lucky",
                "Daft Punk",
                "Get Lucky (feat. Pharrell Williams)",
                "Daft Punk, Pharrell Williams",
            ),
            (
                "Get Lucky ft. Pharrell Williams",
                "Daft Punk",
                "Get Lucky",
                "Daft Punk",
            ),
            (
                "Thunderstruck (Official Video)",
                "AC/DC",
                "Thunderstruck",
                "ACDC",
            ),
            ("Halo", "Beyonce", "Halo", "Beyoncé"),
            ("Evermore - Single", "Ada", "Evermore", "Ada"),
            ("Song", "Anyone", "Song", ""),
        ] {
            assert!(
                rank(title, artist, want_title, want_artist).is_some(),
                "{title} by {artist} should be {want_title} by {want_artist}"
            );
        }
    }

    #[test]
    fn a_different_song_never_matches() {
        for (title, artist, want_title, want_artist) in [
            (
                "Yeniden Doğup Gelsem",
                "Şebnem Ferah",
                "Qxzzv Nonexistent Song Title",
                "Şebnem Ferah",
            ),
            (
                "The Last Light",
                "Aurora",
                "Long Player One",
                "Aurora Fixture",
            ),
            (
                "Long Player One",
                "Aurora",
                "Long Player One",
                "Aurora Fixture",
            ),
            ("Son Kez", "Tufan Derince", "", ""),
            ("Any Song", "Ada", "", "Ada"),
            ("", "", "Long Player Two", "Aurora Fixture"),
            ("Long Player Two", "", "Long Player Two", "Aurora Fixture"),
            ("Hello (Live)", "Adele", "Hello", "Adele"),
            ("Hello - Live / Remastered", "Adele", "Hello", "Adele"),
            ("Hello Again", "Adele", "Hello", "Adele"),
            (
                "Under Pressure",
                "Queen, Adam Lambert",
                "Under Pressure",
                "Queen, David Bowie",
            ),
        ] {
            assert_eq!(
                rank(title, artist, want_title, want_artist),
                None,
                "{title} by {artist} is not {want_title} by {want_artist}"
            );
        }
    }

    #[test]
    fn the_closest_spelling_ranks_highest() {
        let exact = rank("Hey Jude", "The Beatles", "Hey Jude", "The Beatles");
        assert!(
            exact
                > rank(
                    "Hey Jude (2015 Remaster)",
                    "The Beatles",
                    "Hey Jude",
                    "The Beatles"
                )
        );
        assert!(exact > rank("Hey Jude", "The Beatles, Guest", "Hey Jude", "The Beatles"));
    }

    #[test]
    fn labels_are_only_cut_where_they_are_labels() {
        assert_eq!(plain_title("Song (Remix) [feat. Ada]"), "Song (Remix)");
        assert_eq!(plain_title("Song feat. Ada (Remix)"), "Song (Remix)");
        assert_eq!(
            plain_title("Song - Acoustic - 2011 Remaster"),
            "Song - Acoustic"
        );
        assert_eq!(
            plain_title("Video Killed the Radio Star"),
            "Video Killed the Radio Star"
        );
        assert_eq!(plain_title("(Remastered)"), "(Remastered)");
        assert_eq!(plain_title("Broken (feat. Ada"), "Broken");
    }

    #[test]
    fn an_artist_is_found_in_a_line_but_not_in_part_of_a_name() {
        assert!(credits_artist("Queen & David Bowie", "David Bowie"));
        assert!(credits_artist("Earth, Wind & Fire", "Earth, Wind & Fire"));
        assert!(!credits_artist("Şebnem Ferah", "Ferah"));
        assert!(!same_artist("Fire", "Earth, Wind & Fire"));
        assert!(!same_artist("", ""));
    }

    #[test]
    fn a_search_falls_back_to_the_first_artist_and_plain_title() {
        assert_eq!(
            queries("Queen & David Bowie", "Under Pressure - Remastered 2011"),
            [
                "Queen & David Bowie Under Pressure - Remastered 2011",
                "Queen Under Pressure"
            ]
        );
        assert_eq!(queries("Ada", "Song"), ["Ada Song"]);
        assert!(queries("", " ").is_empty());
    }
}
