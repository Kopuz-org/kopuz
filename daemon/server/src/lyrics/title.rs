//! Whether two titles name the same song, whatever edition or guest either one mentions.

use unicode_script::{Script, UnicodeScript as _};

/// Words marking an edition of a recording, which has the same lyrics as the song itself.
const EDITION: &[&str] = &[
    "remaster",
    "remastered",
    "live",
    "version",
    "edit",
    "mix",
    "mono",
    "stereo",
    "acoustic",
    "demo",
    "unplugged",
    "session",
    "sessions",
    "deluxe",
    "bonus",
    "explicit",
    "clean",
    "extended",
    "anniversary",
    "soundtrack",
    "feat",
    "ft",
    "featuring",
];
/// Words marking another song, or the song in other words, even beside one from [`EDITION`].
const OTHER_SONG: &[&str] = &[
    "remix",
    "part",
    "vol",
    "interlude",
    "intro",
    "outro",
    "reprise",
    "skit",
    "medley",
    "mashup",
    "instrumental",
    "karaoke",
    "translation",
    "translated",
    "romanized",
    "english",
    "spanish",
    "french",
    "german",
    "italian",
    "portuguese",
    "russian",
    "japanese",
    "korean",
    "chinese",
    "mandarin",
    "cantonese",
];
const GUEST: &[&str] = &["feat", "ft", "featuring"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TitleMatch {
    /// Alike but for a bracketed name only one of them gives, like `晴天` and `晴天 (Sunny Day)`.
    Aliased,
    Same,
}

/// How two titles match, or `None` when they name different songs.
pub(super) fn match_titles(a: &str, b: &str) -> Option<TitleMatch> {
    let (a, b) = (Title::of(a), Title::of(b));
    if a.full == b.full {
        return Some(TitleMatch::Same);
    }
    let aliased = a.aliased != b.aliased && !a.name.is_empty() && a.name == b.name;
    aliased.then_some(TitleMatch::Aliased)
}

/// The title as a search should ask for it, without the edition and the guests.
pub(super) fn search_title(title: &str) -> String {
    let kept: Vec<&str> = parts(title)
        .into_iter()
        .filter(|(_, kind)| *kind != Part::Edition)
        .map(|(text, _)| text)
        .collect();
    if kept.is_empty() {
        title.trim().to_string()
    } else {
        kept.join(" ")
    }
}

struct Title {
    /// The letters of the title without editions and bracketed names.
    name: String,
    /// The letters of the title without editions.
    full: String,
    aliased: bool,
}

impl Title {
    fn of(title: &str) -> Self {
        let mut parsed = Self {
            name: String::new(),
            full: String::new(),
            aliased: false,
        };
        for (text, kind) in parts(title) {
            let letters = words(text).concat();
            match kind {
                Part::Edition => continue,
                Part::Name => parsed.name.push_str(&letters),
                Part::Alias => parsed.aliased |= !letters.is_empty(),
            }
            parsed.full.push_str(&letters);
        }
        // A title of symbols, or of nothing but an edition, still has to match itself.
        if parsed.full.is_empty() {
            parsed.full = title.trim().to_lowercase();
        }
        parsed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Name,
    Alias,
    Edition,
}

/// The title cut at its brackets, spaced dashes and guests, each piece with what it says.
fn parts(title: &str) -> Vec<(&str, Part)> {
    let mut parts = Vec::new();
    let mut rest = title;
    while let Some(open) = rest.find(is_open) {
        push_unbracketed(&rest[..open], &mut parts);
        let inside = &rest[open..];
        let mut depth = 0usize;
        let end = inside
            .char_indices()
            .find_map(|(index, c)| {
                if is_open(c) {
                    depth += 1;
                } else if is_close(c) {
                    depth -= 1;
                }
                (depth == 0).then_some(index + c.len_utf8())
            })
            .unwrap_or(inside.len());
        let text = &inside[..end];
        let kind = aside_kind(text).unwrap_or(Part::Alias);
        parts.push((text, kind));
        rest = &inside[end..];
    }
    push_unbracketed(rest, &mut parts);
    parts
}

fn push_unbracketed<'a>(text: &'a str, parts: &mut Vec<(&'a str, Part)>) {
    for (index, piece) in split_at_dashes(text).into_iter().enumerate() {
        let piece = piece.trim();
        // Only what follows a dash can be an edition: `Live Forever` and `From Me to You` are names.
        if index > 0
            && let Some(kind) = aside_kind(piece)
        {
            parts.push((piece, kind));
            continue;
        }
        if index > 0 && words(piece).first().is_some_and(|word| word == "from") {
            parts.push((piece, Part::Edition));
            continue;
        }
        let guest = guest_at(piece).filter(|&at| at > 0).unwrap_or(piece.len());
        for (piece, kind) in [
            (piece[..guest].trim(), Part::Name),
            (&piece[guest..], Part::Edition),
        ] {
            if !piece.is_empty() {
                parts.push((piece, kind));
            }
        }
    }
}

/// Cut at the dashes set off by spaces, so `Ob-La-Di` stays whole.
fn split_at_dashes(text: &str) -> Vec<&str> {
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

/// What a bracket or the words after a dash say, or `None` for words that mark nothing.
fn aside_kind(text: &str) -> Option<Part> {
    let words = words(text);
    let says = |marks: &[&str]| words.iter().any(|word| marks.contains(&word.as_str()));
    if words
        .first()
        .is_some_and(|word| GUEST.contains(&word.as_str()))
    {
        Some(Part::Edition)
    } else if says(OTHER_SONG) {
        Some(Part::Name)
    } else {
        says(EDITION).then_some(Part::Edition)
    }
}

fn guest_at(text: &str) -> Option<usize> {
    let mut at = 0;
    text.split_inclusive(char::is_whitespace).find_map(|word| {
        let start = at;
        at += word.len();
        let word = word.trim().trim_end_matches('.').to_lowercase();
        GUEST.contains(&word.as_str()).then_some(start)
    })
}

fn is_open(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '（' | '［' | '【')
}

fn is_close(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '）' | '］' | '】')
}

/// The lowercase words of `text`, with Latin accents and typographic variants folded away.
fn words(text: &str) -> Vec<String> {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '&' {
            folded.push_str(" and ");
        } else if c.script() == Script::Latin {
            folded.push_str(any_ascii::any_ascii_char(c));
        } else {
            folded.push(c);
        }
    }
    folded
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| if word == "pt" { "part" } else { word }.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &str, b: &str) {
        assert_eq!(match_titles(a, b), Some(TitleMatch::Same), "{a} / {b}");
        assert_eq!(match_titles(b, a), Some(TitleMatch::Same), "{b} / {a}");
    }

    fn different(a: &str, b: &str) {
        assert_eq!(match_titles(a, b), None, "{a} / {b}");
        assert_eq!(match_titles(b, a), None, "{b} / {a}");
    }

    #[test]
    fn editions_and_guests_are_the_same_song() {
        same("Bohemian Rhapsody - Remastered 2011", "Bohemian Rhapsody");
        same(
            "Bohemian Rhapsody - Remastered 2011",
            "Bohemian Rhapsody (2011 Remaster)",
        );
        same("Rain - Live", "Rain");
        same("Rain - Live at Wembley Stadium / 1986", "Rain");
        same("Rain [Live]", "Rain");
        same("Rain (feat. Someone)", "Rain");
        same("Rain feat. Someone", "Rain (Ft. Someone & Other)");
        same("Rain (feat. The English Choir) - Radio Edit", "Rain");
        same("Rain – Single Version", "Rain");
        same("Rain (Taylor's Version)", "Rain");
        same("Rain - From \"The Film\" Soundtrack", "Rain");
        same("Rain, Pt. 2 - 2011 Remaster", "Rain (Part 2)");
    }

    #[test]
    fn punctuation_case_and_accents_do_not_matter() {
        same("DON'T STOP", "Don’t Stop");
        same("Dont Stop", "Don't Stop!");
        same("Rock & Roll", "Rock and Roll");
        same("Déjà Vu", "Deja vu");
        same("(Sittin' On) The Dock", "Sittin’ On the Dock");
        same("Ob-La-Di, Ob-La-Da", "Ob La Di Ob La Da");
        same("???", "???");
        same("(Live)", "(Live)");
    }

    #[test]
    fn non_latin_titles_match_with_and_without_a_reading() {
        same("晴天", "晴天");
        same("夜に駆ける - Live", "夜に駆ける");
        same("Группа крови", "ГРУППА КРОВИ");
        for (plain, aliased) in [
            ("晴天", "晴天 (Sunny Day)"),
            ("夜に駆ける", "夜に駆ける (Yoru Ni Kakeru)"),
            ("晴天", "晴天（Qing Tian）"),
            ("밤편지", "밤편지 (Through the Night)"),
        ] {
            assert_eq!(match_titles(plain, aliased), Some(TitleMatch::Aliased));
            assert_eq!(match_titles(aliased, plain), Some(TitleMatch::Aliased));
        }
    }

    #[test]
    fn another_song_is_not_a_match() {
        different("Rain", "Rain Song");
        different("Rain", "Midnight Rain");
        different("Rain", "Come In With the Rain");
        different("Rain (Part 1)", "Rain (Part 2)");
        different("Rain (Part 1)", "Rain");
        different("Rain", "Rain (Interlude)");
        different("Rain", "Rain (Remix)");
        different("Rain", "Rain (Japanese Version)");
        different("Rain (Go Away)", "Rain (Come Back)");
        different("晴天", "雨天");
        different("雨", "魚");
        different("Live Forever", "Forever");
        different("From Me to You", "Me to You");
        different("???", "!!!");
        different("夜に駆ける", "YOASOBI - 夜に駆ける (Romanized)");
    }

    #[test]
    fn a_search_leaves_out_the_edition_and_the_guests() {
        assert_eq!(search_title("Rain - Remastered 2011"), "Rain");
        assert_eq!(search_title("Rain (Remix) [feat. Someone]"), "Rain (Remix)");
        assert_eq!(search_title("(Live)"), "(Live)");
    }
}
