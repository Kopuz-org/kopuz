//! Title matching and normalization across editions and featured artists.

use unicode_script::{Script, UnicodeScript as _};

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
    /// Identical except for a bracketed alias on one side (e.g. `晴天` vs `晴天 (Sunny Day)`).
    Aliased,
    Same,
}

/// Compare two song titles, returning `None` when they refer to different songs.
pub(super) fn match_titles(a: &str, b: &str) -> Option<TitleMatch> {
    let (a, b) = (Title::parse(a), Title::parse(b));
    if a.full == b.full {
        return Some(TitleMatch::Same);
    }
    let aliased = a.aliased != b.aliased && !a.name.is_empty() && a.name == b.name;
    aliased.then_some(TitleMatch::Aliased)
}

/// Strip edition and guest suffixes for provider search queries.
pub(super) fn search_title(title: &str) -> String {
    let kept: Vec<&str> = split_parts(title)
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
    name: String,
    full: String,
    aliased: bool,
}

impl Title {
    fn parse(title: &str) -> Self {
        let mut parsed = Self {
            name: String::new(),
            full: String::new(),
            aliased: false,
        };
        for (text, kind) in split_parts(title) {
            let letters = words(text).concat();
            match kind {
                Part::Edition => continue,
                Part::Name => parsed.name.push_str(&letters),
                Part::Alias => parsed.aliased |= !letters.is_empty(),
            }
            parsed.full.push_str(&letters);
        }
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

fn split_parts(title: &str) -> Vec<(&str, Part)> {
    let mut out = Vec::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{', '（', '［', '【']) {
        push_unbracketed(&rest[..open], &mut out);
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
        let text = &inside[..end];
        out.push((text, aside_kind(text).unwrap_or(Part::Alias)));
        rest = &inside[end..];
    }
    push_unbracketed(rest, &mut out);
    out
}

fn push_unbracketed<'a>(text: &'a str, out: &mut Vec<(&'a str, Part)>) {
    for (index, piece) in split_at_dashes(text).into_iter().enumerate() {
        let piece = piece.trim();
        if index > 0 {
            if let Some(kind) = aside_kind(piece) {
                out.push((piece, kind));
                continue;
            }
            if words(piece).first().is_some_and(|word| word == "from") {
                out.push((piece, Part::Edition));
                continue;
            }
        }
        let guest = guest_at(piece).filter(|&at| at > 0).unwrap_or(piece.len());
        for (segment, kind) in [
            (piece[..guest].trim(), Part::Name),
            (&piece[guest..], Part::Edition),
        ] {
            if !segment.is_empty() {
                out.push((segment, kind));
            }
        }
    }
}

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

fn aside_kind(text: &str) -> Option<Part> {
    let tokens = words(text);
    let has = |marks: &[&str]| tokens.iter().any(|word| marks.contains(&word.as_str()));
    if tokens
        .first()
        .is_some_and(|word| GUEST.contains(&word.as_str()))
    {
        Some(Part::Edition)
    } else if has(OTHER_SONG) {
        Some(Part::Name)
    } else {
        has(EDITION).then_some(Part::Edition)
    }
}

fn guest_at(text: &str) -> Option<usize> {
    let mut at = 0;
    text.split_inclusive(char::is_whitespace).find_map(|word| {
        let start = at;
        at += word.len();
        let clean = word.trim().trim_end_matches('.').to_lowercase();
        GUEST.contains(&clean.as_str()).then_some(start)
    })
}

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
    fn search_title_strips_editions_and_guests() {
        assert_eq!(search_title("Rain - Remastered 2011"), "Rain");
        assert_eq!(search_title("Rain (Remix) [feat. Someone]"), "Rain (Remix)");
        assert_eq!(search_title("(Live)"), "(Live)");
    }
}
