//! Genius plain lyrics lookup via Genius's public search endpoint and song page
//! `data-lyrics-container` extraction.

use serde::Deserialize;
use std::time::{Duration, Instant};

use super::title::{match_titles, search_title};
use super::{Lyrics, ProviderReach, lyrics_match_score, word_overlap};

const SEARCH_URL: &str = "https://genius.com/api/search/multi";
const GENIUS_TIMEOUT: Duration = Duration::from_secs(6);
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";

#[derive(Debug, Deserialize)]
struct GeniusSearchResponse {
    response: Option<GeniusResponseBody>,
}

#[derive(Debug, Deserialize)]
struct GeniusResponseBody {
    #[serde(default)]
    sections: Vec<GeniusSection>,
}

#[derive(Debug, Deserialize)]
struct GeniusSection {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    hits: Vec<GeniusHit>,
}

#[derive(Debug, Deserialize)]
struct GeniusHit {
    result: Option<GeniusSong>,
}

#[derive(Debug, Deserialize)]
struct GeniusSong {
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist_names: String,
    #[serde(default)]
    url: String,
}

pub(super) async fn fetch_from_genius(
    artist: &str,
    title: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    // Genius gives no duration, so without both names nothing tells one song from another.
    if title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }
    let query = format!("{} {}", search_title(title), artist.trim());
    let started = Instant::now();
    let client = utils::http::client();
    let search_resp = client
        .get(SEARCH_URL)
        .query(&[("per_page", "5"), ("q", query.as_str())])
        .header("User-Agent", USER_AGENT)
        .timeout(GENIUS_TIMEOUT)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(
                target: "kopuz::lyrics",
                "genius search failed={}",
                error.without_url()
            );
            reach.unreachable();
        })
        .ok()?;
    if !search_resp.status().is_success() {
        return None;
    }
    let search: GeniusSearchResponse = search_resp.json().await.ok()?;

    let url = best_song_url(&search, artist, title)?;
    let page_resp = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .timeout(GENIUS_TIMEOUT)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(
                target: "kopuz::lyrics",
                "genius page failed={}",
                error.without_url()
            );
            reach.unreachable();
        })
        .ok()?;
    if !page_resp.status().is_success() {
        return None;
    }
    let html = page_resp.text().await.ok()?;

    tracing::info!(
        target: "kopuz::lyrics",
        "genius request elapsed_ms={}",
        started.elapsed().as_millis()
    );
    let plain = extract_lyrics_from_html(&html)?;
    Some(Lyrics::Plain(plain))
}

/// The page of the song `title` names, when `artist` is among the ones it is by.
fn best_song_url(search: &GeniusSearchResponse, artist: &str, title: &str) -> Option<String> {
    let artist = main_artists(artist);
    let sections = &search.response.as_ref()?.sections;
    sections
        .iter()
        .filter(|section| section.kind == "song" || section.kind == "top_hit")
        .flat_map(|section| section.hits.iter())
        .filter_map(|hit| hit.result.as_ref())
        .filter(|song| {
            song.url.starts_with("https://genius.com/")
                && (song.url.ends_with("-lyrics") || !song.artist_names.trim().is_empty())
        })
        .filter_map(|song| {
            let title_match = match_titles(&song.title, title)?;
            let by = main_artists(&song.artist_names);
            (word_overlap(&by, &artist) > 0.5).then(|| {
                let rank = (title_match, lyrics_match_score(&by, &artist));
                (rank, song.url.clone())
            })
        })
        // A tie goes to the earlier hit: Genius lists its best guess first.
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, url)| url)
}

/// The artists without their guests, in ASCII so `周杰伦` is also found as `周杰倫 (Jay Chou)`.
fn main_artists(names: &str) -> String {
    any_ascii::any_ascii(&search_title(names))
}

/// Extract plain lyrics from Genius HTML `data-lyrics-container="true"` div blocks.
pub(super) fn extract_lyrics_from_html(html: &str) -> Option<String> {
    const MARKER: &str = "data-lyrics-container=\"true\"";
    let mut blocks = Vec::new();
    let mut rest = html;

    while let Some(pos) = rest.find(MARKER) {
        let after_marker = &rest[pos + MARKER.len()..];
        let Some(open_end) = after_marker.find('>') else {
            break;
        };
        let content_start = &after_marker[open_end + 1..];
        let block_end = div_end(content_start);

        let text = strip_html_fragment(&without_excluded(&content_start[..block_end]));
        if !text.is_empty() {
            blocks.push(text);
        }
        rest = &content_start[block_end..];
    }

    let joined = blocks.join("\n").trim().to_string();
    (!joined.is_empty()).then_some(joined)
}

/// Where the div that `content` starts inside of is closed, or its length when it never is.
fn div_end(content: &str) -> usize {
    let mut depth: usize = 1;
    for (idx, _) in content.match_indices('<') {
        let tail = &content[idx..];
        if tail.starts_with("<div")
            && tail
                .as_bytes()
                .get(4)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            depth += 1;
        } else if tail.starts_with("</div>") {
            depth -= 1;
            if depth == 0 {
                return idx;
            }
        }
    }
    content.len()
}

/// The fragment without the divs Genius marks as not part of the words, like the page header.
fn without_excluded(fragment: &str) -> String {
    const EXCLUDED: &str = "data-exclude-from-selection=\"true\"";
    let mut out = String::with_capacity(fragment.len());
    let mut rest = fragment;
    while let Some(at) = rest.find(EXCLUDED) {
        let after = &rest[at + EXCLUDED.len()..];
        let (Some(open), Some(tag_end)) = (rest[..at].rfind("<div"), after.find('>')) else {
            break;
        };
        out.push_str(&rest[..open]);
        let content = &after[tag_end + 1..];
        rest = content[div_end(content)..]
            .strip_prefix("</div>")
            .unwrap_or_default();
    }
    out.push_str(rest);
    out
}

fn strip_html_fragment(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut chars = fragment.chars().peekable();
    let mut skip_until: Option<&'static str> = None;
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let mut tag = String::new();
            let mut quote: Option<char> = None;
            for next in chars.by_ref() {
                if let Some(q) = quote {
                    if next == q {
                        quote = None;
                    }
                    tag.push(next);
                    continue;
                }
                if next == '"' || next == '\'' {
                    quote = Some(next);
                    tag.push(next);
                    continue;
                }
                if next == '>' {
                    break;
                }
                tag.push(next);
            }
            let lower = tag.trim().to_ascii_lowercase();
            if let Some(closing) = skip_until {
                if lower.starts_with(closing) {
                    skip_until = None;
                }
                continue;
            }
            if lower == "script" || lower.starts_with("script ") {
                skip_until = Some("/script");
                continue;
            }
            if lower == "style" || lower.starts_with("style ") {
                skip_until = Some("/style");
                continue;
            }
            if lower == "br"
                || lower.starts_with("br ")
                || lower.starts_with("br/")
                || lower == "/p"
                || lower == "/div"
            {
                out.push('\n');
            }
            continue;
        }
        if skip_until.is_none() {
            out.push(ch);
        }
    }

    let decoded = decode_html_entities(&out);
    let mut lines = Vec::new();
    let mut prev_blank = true;
    for line in decoded.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                lines.push(String::new());
                prev_blank = true;
            }
        } else {
            lines.push(trimmed.to_string());
            prev_blank = false;
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';').filter(|&pos| pos <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        if let Some(ch) = decode_entity(entity) {
            out.push(ch);
        } else {
            out.push('&');
            out.push_str(entity);
            out.push(';');
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "rsquo" => Some('\u{2019}'),
        "lsquo" => Some('\u{2018}'),
        "ldquo" => Some('\u{201C}'),
        "rdquo" => Some('\u{201D}'),
        "hellip" => Some('\u{2026}'),
        "mdash" => Some('\u{2014}'),
        "ndash" => Some('\u{2013}'),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_decodes_lyrics_containers() {
        let html = r#"
        <html><body>
          <div data-lyrics-container="true">[Verse 1]<br/>Hello &amp; welcome<br>It&#x27;s a &quot;test&quot;</div>
          <div>unrelated</div>
          <div data-lyrics-container="true">[Chorus]<br/><span>Sing &#39;loud&#39;</span></div>
        </body></html>
        "#;
        let extracted = extract_lyrics_from_html(html).expect("lyrics extracted");
        assert_eq!(
            extracted,
            "[Verse 1]\nHello & welcome\nIt's a \"test\"\n[Chorus]\nSing 'loud'"
        );
    }

    #[test]
    fn the_page_header_is_not_part_of_the_words() {
        let html = r#"
          <div data-lyrics-container="true" class="a"><div data-exclude-from-selection="true" class="h"><div>271 Contributors</div><div><h2>Song Lyrics</h2><p>"Song" is about&nbsp;tests… <span>Read More</span></p></div></div>[Intro]<br/>First <i>line</i></div>
          <div data-lyrics-container="true"><div data-exclude-from-selection="true"><div>An advert</div></div></div>
          <div data-lyrics-container="true">[Outro]<br/>Last line<div class="x" data-exclude-from-selection="true">Embed</div></div>
        "#;
        assert_eq!(
            extract_lyrics_from_html(html).as_deref(),
            Some("[Intro]\nFirst line\n[Outro]\nLast line")
        );
        let unclosed =
            r#"<div data-lyrics-container="true">Sung<div data-exclude-from-selection="true">Tail"#;
        assert_eq!(extract_lyrics_from_html(unclosed).as_deref(), Some("Sung"));
    }

    /// The path of the page taken for a track, out of hits given as title, artists and path.
    fn picked(hits: &[(&str, &str, &str)], artist: &str, title: &str) -> Option<String> {
        let hits: Vec<_> = hits
            .iter()
            .map(|(title, artists, path)| {
                serde_json::json!({"result": {
                    "title": title,
                    "artist_names": artists,
                    "url": format!("https://genius.com/{path}"),
                }})
            })
            .collect();
        let search = serde_json::json!({
            "response": {"sections": [{"type": "song", "hits": hits}]}
        });
        let search = serde_json::from_value(search).expect("a search response");
        best_song_url(&search, artist, title)
            .map(|url| url.trim_start_matches("https://genius.com/").to_string())
    }

    #[test]
    fn another_song_by_the_artist_is_not_taken() {
        let hits = [
            ("Midnight Rain", "Taylor Swift", "midnight-rain"),
            ("Rain Song", "Taylor Swift", "rain-song"),
        ];
        assert_eq!(picked(&hits, "Taylor Swift", "Rain"), None);
        assert_eq!(
            picked(&hits, "Taylor Swift", "Midnight Rain").as_deref(),
            Some("midnight-rain")
        );
    }

    #[test]
    fn the_same_title_by_another_artist_is_not_taken() {
        let hits = [
            ("Hello", "Lionel Richie", "richie"),
            ("Hello", "The Someones", "someones"),
            ("Hello", "Other (Ft. Adele)", "guest"),
        ];
        assert_eq!(picked(&hits, "Adele", "Hello"), None);
        assert_eq!(picked(&hits, "The Beatles", "Hello"), None);
    }

    #[test]
    fn an_ordinary_variant_of_the_song_is_taken() {
        let hits = [
            ("Rain (Remix)", "Queen", "remix"),
            ("Rain (2011 Remaster)", "Queen", "first"),
            ("Rain", "Queen", "second"),
        ];
        for title in ["Rain", "RAIN!", "Rain - Remastered 2011", "Rain - Live"] {
            assert_eq!(picked(&hits, "Queen", title).as_deref(), Some("first"));
        }
        let hits = [("Rain", "Shakira (Ft. Wyclef Jean)", "rain")];
        for artist in [
            "Shakira",
            "Shakira feat. Wyclef Jean",
            "Shakira, Wyclef Jean",
        ] {
            assert_eq!(
                picked(&hits, artist, "Rain (feat. Wyclef Jean)").as_deref(),
                Some("rain")
            );
        }
    }

    #[test]
    fn a_non_latin_song_is_found_under_its_translated_heading() {
        let hits = [
            ("晴天", "Someone (Ft. 周杰倫 (Jay Chou))", "cover"),
            ("晴天 (Sunny Day)", "周杰倫 (Jay Chou)", "sunny-day"),
            ("晴天 (Qing Tian)", "周杰倫 (Jay Chou)", "qing-tian"),
            (
                "周杰倫 (Jay Chou) - 晴天 (Sunny Day) (English Translation)",
                "Genius English Translations",
                "translation",
            ),
        ];
        for artist in ["周杰倫", "周杰伦", "Jay Chou"] {
            assert_eq!(picked(&hits, artist, "晴天").as_deref(), Some("sunny-day"));
        }
        let hits = [("夜に駆ける (Yoru Ni Kakeru)", "YOASOBI", "yoru")];
        assert_eq!(
            picked(&hits, "YOASOBI", "夜に駆ける").as_deref(),
            Some("yoru")
        );
    }
}
