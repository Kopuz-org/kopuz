//! Apple Music TTML lyrics parser.
//!
//! Converts TTML (Timed Text Markup Language) fetched from the Apple Music
//! amp-api into the app's [`Lyrics`] model. Follows the reference
//! implementation in `am-downloader` closely — two code paths based on the
//! `itunes:timing` attribute:
//!
//! - `"Word"` → syllable/word-level timing → [`LyricLine`] with per-word
//!   [`LyricChunk`] entries (quality 2).
//! - `"None"` or missing → plain unsynchronised text (quality 0).
//! - Default (no `itunes:timing` but has `begin` attributes) → line-level
//!   timing (quality 1).

use quick_xml::Reader;
use quick_xml::events::Event;

/// Check if a qualified name matches a local name (ignoring namespace).
fn qname_local_eq(qn: quick_xml::name::QName, local: &[u8]) -> bool {
    qn.local_name().as_ref() == local || qn.as_ref() == local
}
use super::{LyricChunk, LyricLine, Lyrics};

/// Parse a TTML string from Apple Music into [`Lyrics`].
///
/// Returns `None` when the TTML is empty, malformed, or contains no usable
/// lyrics content.
pub fn parse_ttml(ttml: &str) -> Option<Lyrics> {
    if ttml.trim().is_empty() {
        return None;
    }
    match detect_timing_mode(ttml) {
        TimingMode::Word => parse_word_timed(ttml),
        TimingMode::None => parse_plain(ttml),
        TimingMode::Line => parse_line_timed(ttml),
    }
}

/// Lazily fetch Apple Music lyrics from the amp-api. Called from the lyrics
/// provider chain — never pre-fetched in the UI.
pub(super) async fn fetch_apple_music_lyrics(
    auth: &super::request::AppleMusicLyricsAuth,
    reach: &super::ProviderReach,
) -> Option<Lyrics> {
    if utils::http::offline() {
        return None;
    }
    const AM_BASE: &str = "https://amp-api.music.apple.com";
    const AM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
    const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

    let client = super::shared_http();

    let catalog_id = resolve_catalog_id(client, auth, reach).await;
    let catalog_id = match catalog_id {
        Some(id) => id,
        None => {
            tracing::debug!(
                "am.lyrics: failed to resolve catalog id for {}",
                auth.catalog_id
            );
            return None;
        }
    };

    for lrc_type in &["syllable-lyrics", "lyrics"] {
        let path = format!(
            "/v1/catalog/{}/songs/{}/{lrc_type}?l={}&extend=ttmlLocalizations",
            auth.storefront, catalog_id, auth.language
        );
        let url = format!("{AM_BASE}{path}");
        let resp = client
            .get(&url)
            .header("Authorization", format!("Bearer {}", auth.bearer_token))
            .header("User-Agent", USER_AGENT)
            .header("Origin", "https://music.apple.com")
            .header("Referer", "https://music.apple.com/")
            .header("Cookie", format!("media-user-token={}", auth.token))
            .timeout(AM_TIMEOUT)
            .send()
            .await
            .map_err(|_| reach.unreachable())
            .ok();

        let resp = match resp {
            Some(r) if super::check_provider_status(r.status(), reach) => r,
            Some(r) => {
                tracing::debug!(
                    "am.lyrics: {lrc_type} → HTTP {} for {}",
                    r.status(),
                    catalog_id
                );
                continue;
            }
            None => {
                tracing::debug!("am.lyrics: {lrc_type} → request failed for {}", catalog_id);
                continue;
            }
        };

        let body: serde_json::Value = match resp.json().await {
            Ok(b) => b,
            Err(e) => {
                tracing::debug!(
                    "am.lyrics: {lrc_type} → json parse error for {}: {e}",
                    catalog_id
                );
                continue;
            }
        };
        let ttml = body
            .pointer("/data/0/attributes/ttml")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                body.pointer("/data/0/attributes/ttmlLocalizations")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
            });
        let ttml = match ttml {
            Some(t) => t,
            None => {
                tracing::debug!(
                    "am.lyrics: {lrc_type} → no ttml in response for {} (keys: {:?})",
                    catalog_id,
                    body.pointer("/data/0/attributes")
                        .and_then(|v| v.as_object())
                        .map(|m| m.keys().collect::<Vec<_>>())
                );
                continue;
            }
        };

        if let Some(lyrics) = parse_ttml(ttml) {
            tracing::debug!(
                "am.lyrics: got {lrc_type} for {} ({} bytes)",
                catalog_id,
                ttml.len()
            );
            return Some(lyrics);
        }
    }
    None
}

/// Resolve a library ID (`i.xxx`) to a catalog ID (numeric).
/// Returns the ID unchanged if it's already numeric.
async fn resolve_catalog_id(
    client: &reqwest::Client,
    auth: &super::request::AppleMusicLyricsAuth,
    reach: &super::ProviderReach,
) -> Option<String> {
    if auth.catalog_id.chars().all(|c| c.is_ascii_digit()) {
        return Some(auth.catalog_id.clone());
    }
    tracing::debug!("am.lyrics: resolving library id {}", auth.catalog_id);
    let path = format!(
        "/v1/me/library/songs/{}/catalog?l={}",
        auth.catalog_id, auth.language
    );
    let url = format!("https://amp-api.music.apple.com{path}");
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", auth.bearer_token))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .header("Origin", "https://music.apple.com")
        .header("Referer", "https://music.apple.com/")
        .header("Cookie", format!("media-user-token={}", auth.token))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| reach.unreachable())
        .ok()?;

    if !super::check_provider_status(resp.status(), reach) {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    body["data"]
        .as_array()?
        .first()?
        .get("id")?
        .as_str()
        .map(|s| s.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimingMode {
    Word,
    Line,
    None,
}

fn detect_timing_mode(ttml: &str) -> TimingMode {
    if ttml.contains("itunes:timing=\"Word\"") || ttml.contains("timing=\"Word\"") {
        TimingMode::Word
    } else if ttml.contains("itunes:timing=\"None\"") || ttml.contains("timing=\"None\"") {
        TimingMode::None
    } else {
        TimingMode::Line
    }
}

fn parse_plain(ttml: &str) -> Option<Lyrics> {
    let lines = extract_p_texts(ttml);
    if lines.is_empty() {
        return None;
    }
    let text = lines.join("\n");
    if text.trim().is_empty() {
        return None;
    }
    Some(Lyrics::Plain(text))
}

/// Extract the text content of all `<p>` elements.
fn extract_p_texts(ttml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(ttml);
    let mut texts = Vec::new();
    let mut in_p = false;
    let mut skip_depth = 0usize;
    let mut buf = Vec::new();
    let mut current_text = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if qname_local_eq(e.name(), b"p") => {
                in_p = true;
                skip_depth = 0;
                current_text.clear();
            }
            Ok(Event::Start(ref e))
                if in_p
                    && qname_local_eq(e.name(), b"span")
                    && (skip_depth > 0
                        || is_skipped_role(get_attr_value(e, b"role").as_deref())) =>
            {
                skip_depth += 1;
            }
            Ok(Event::End(ref e)) if in_p && qname_local_eq(e.name(), b"span") => {
                skip_depth = skip_depth.saturating_sub(1);
            }
            Ok(Event::Text(ref e)) if in_p && skip_depth == 0 => {
                if let Ok(t) = e.unescape() {
                    current_text.push_str(&t);
                }
            }
            Ok(Event::End(ref e)) if in_p && qname_local_eq(e.name(), b"p") => {
                let trimmed = current_text.trim().to_string();
                if !trimmed.is_empty() {
                    texts.push(trimmed);
                }
                in_p = false;
                skip_depth = 0;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    texts
}

fn parse_line_timed(ttml: &str) -> Option<Lyrics> {
    let lines = parse_line_timed_impl(ttml);
    if lines.is_empty() {
        return None;
    }
    Some(Lyrics::Synced(lines))
}

fn parse_line_timed_impl(ttml: &str) -> Vec<LyricLine> {
    let mut reader = Reader::from_str(ttml);
    let mut lines = Vec::new();
    let mut in_p = false;
    let mut skip_depth = 0usize;
    let mut p_begin: Option<String> = None;
    let mut p_end: Option<String> = None;
    let mut current_text = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if qname_local_eq(e.name(), b"p") => {
                in_p = true;
                skip_depth = 0;
                p_begin = get_attr_value(e, b"begin");
                p_end = get_attr_value(e, b"end");
                current_text.clear();
            }
            Ok(Event::Start(ref e))
                if in_p
                    && qname_local_eq(e.name(), b"span")
                    && (skip_depth > 0
                        || is_skipped_role(get_attr_value(e, b"role").as_deref())) =>
            {
                skip_depth += 1;
            }
            Ok(Event::End(ref e)) if in_p && qname_local_eq(e.name(), b"span") => {
                skip_depth = skip_depth.saturating_sub(1);
            }
            Ok(Event::Text(ref e)) if in_p && skip_depth == 0 => {
                if let Ok(t) = e.unescape() {
                    current_text.push_str(&t);
                }
            }
            Ok(Event::End(ref e)) if in_p && qname_local_eq(e.name(), b"p") => {
                let text = current_text.trim().to_string();
                if !text.is_empty()
                    && let Some(begin) = &p_begin
                    && let Some(start_time) = parse_am_time(begin)
                {
                    lines.push(LyricLine {
                        start_time,
                        end_time: p_end.as_deref().and_then(parse_am_time),
                        text,
                        chunks: Vec::new(),
                        parent_line_index: None,
                        background: false,
                        opposite_turn: false,
                    });
                }
                in_p = false;
                skip_depth = 0;
                p_begin = None;
                p_end = None;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    lines
}

fn parse_word_timed(ttml: &str) -> Option<Lyrics> {
    let lines = parse_word_timed_impl(ttml);
    if lines.is_empty() {
        return None;
    }
    Some(Lyrics::Synced(lines))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpanRole {
    Normal,
    Background,
    Skip,
}

fn is_skipped_role(role: Option<&str>) -> bool {
    matches!(role, Some("x-translation" | "x-roman"))
}

fn span_role(role: Option<&str>) -> SpanRole {
    match role {
        Some("x-bg") => SpanRole::Background,
        Some("x-translation" | "x-roman") => SpanRole::Skip,
        _ => SpanRole::Normal,
    }
}

struct SpanFrame {
    role: SpanRole,
    begin: Option<String>,
    end: Option<String>,
    text: String,
    has_child_span: bool,
}

fn parse_word_timed_impl(ttml: &str) -> Vec<LyricLine> {
    let mut reader = Reader::from_str(ttml);
    let mut lines = Vec::new();

    let mut in_p = false;
    let mut p_end: Option<f64> = None;
    let mut span_stack: Vec<SpanFrame> = Vec::new();
    let mut line_words: Vec<(f64, String)> = Vec::new();
    let mut line_text_parts: Vec<String> = Vec::new();
    let mut pending_space = false;
    let mut bg_words: Vec<(f64, String)> = Vec::new();
    let mut bg_text_parts: Vec<String> = Vec::new();
    let mut bg_end: Option<f64> = None;
    let mut bg_pending_space = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                if qname_local_eq(e.name(), b"p") {
                    in_p = true;
                    p_end = get_attr_value(e, b"end").as_deref().and_then(parse_am_time);
                    span_stack.clear();
                    line_words.clear();
                    line_text_parts.clear();
                    pending_space = false;
                    bg_words.clear();
                    bg_text_parts.clear();
                    bg_end = None;
                    bg_pending_space = false;
                } else if qname_local_eq(e.name(), b"span") && in_p {
                    if let Some(parent) = span_stack.last_mut() {
                        parent.has_child_span = true;
                    }
                    let role = span_role(get_attr_value(e, b"role").as_deref());
                    span_stack.push(SpanFrame {
                        role,
                        begin: get_attr_value(e, b"begin"),
                        end: get_attr_value(e, b"end"),
                        text: String::new(),
                        has_child_span: false,
                    });
                }
            }
            Ok(Event::Empty(_)) => {
                // Self-closing `<p/>` or `<span/>` has no matching `Event::End` and carries no text.
            }
            Ok(Event::Text(ref e)) if in_p => {
                let Ok(t) = e.unescape() else {
                    buf.clear();
                    continue;
                };
                if span_stack.iter().any(|frame| frame.role == SpanRole::Skip) {
                    buf.clear();
                    continue;
                }
                let in_bg = span_stack
                    .iter()
                    .any(|frame| frame.role == SpanRole::Background);
                if let Some(top) = span_stack.last_mut() {
                    let is_wrapper = top.begin.is_none() || top.has_child_span;
                    if is_wrapper && t.chars().all(char::is_whitespace) {
                        if !t.is_empty() {
                            if in_bg {
                                bg_pending_space = true;
                            } else {
                                pending_space = true;
                            }
                        }
                    } else {
                        top.text.push_str(&t);
                    }
                } else if t.chars().any(char::is_whitespace) {
                    pending_space = true;
                }
            }
            Ok(Event::End(ref e)) => {
                if qname_local_eq(e.name(), b"span") && in_p {
                    let Some(frame) = span_stack.pop() else {
                        buf.clear();
                        continue;
                    };
                    let is_skipped = frame.role == SpanRole::Skip
                        || span_stack.iter().any(|f| f.role == SpanRole::Skip);
                    if is_skipped {
                        buf.clear();
                        continue;
                    }
                    let is_bg = frame.role == SpanRole::Background
                        || span_stack.iter().any(|f| f.role == SpanRole::Background);
                    let text = frame.text.trim().to_string();
                    if !text.is_empty()
                        && let (Some(begin), Some(end)) = (&frame.begin, &frame.end)
                        && let Some(start) = parse_am_time(begin)
                    {
                        if is_bg {
                            if let Some(end_time) = parse_am_time(end) {
                                bg_end =
                                    Some(bg_end.map_or(end_time, |prev: f64| prev.max(end_time)));
                            }
                            let word = if bg_pending_space && !bg_words.is_empty() {
                                format!(" {text}")
                            } else {
                                text
                            };
                            bg_pending_space = false;
                            bg_words.push((start, word.clone()));
                            bg_text_parts.push(word);
                        } else {
                            if let Some(end_time) = parse_am_time(end) {
                                p_end =
                                    Some(p_end.map_or(end_time, |prev: f64| prev.max(end_time)));
                            }
                            let word = if pending_space && !line_words.is_empty() {
                                format!(" {text}")
                            } else {
                                text
                            };
                            pending_space = false;
                            line_words.push((start, word.clone()));
                            line_text_parts.push(word);
                        }
                    }
                } else if qname_local_eq(e.name(), b"p") && in_p {
                    let parent_idx = if !line_words.is_empty() {
                        let idx = lines.len();
                        let line_text = line_text_parts.concat();
                        let start_time = line_words.first().map(|w| w.0).unwrap_or(0.0);
                        let chunks: Vec<LyricChunk> = line_words
                            .iter()
                            .map(|(t, text)| LyricChunk {
                                start_time: *t,
                                text: text.clone(),
                            })
                            .collect();
                        lines.push(LyricLine {
                            start_time,
                            end_time: p_end,
                            text: line_text,
                            chunks,
                            parent_line_index: None,
                            background: false,
                            opposite_turn: false,
                        });
                        Some(idx)
                    } else {
                        None
                    };
                    if !bg_words.is_empty() {
                        let line_text = bg_text_parts.concat();
                        let start_time = bg_words.first().map(|w| w.0).unwrap_or(0.0);
                        let chunks: Vec<LyricChunk> = bg_words
                            .iter()
                            .map(|(t, text)| LyricChunk {
                                start_time: *t,
                                text: text.clone(),
                            })
                            .collect();
                        lines.push(LyricLine {
                            start_time,
                            end_time: bg_end,
                            text: line_text,
                            chunks,
                            parent_line_index: parent_idx,
                            background: true,
                            opposite_turn: false,
                        });
                    }
                    in_p = false;
                    span_stack.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    lines
}

fn get_attr_value(e: &quick_xml::events::BytesStart, name: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr.key.local_name().as_ref() == name {
            return String::from_utf8(attr.value.to_vec()).ok();
        }
    }
    None
}

/// Parse an Apple Music time string into seconds (f64).
///
/// Formats: `"mm:ss.xx"`, `"hh:mm:ss.xx"`, `"ss.xx"`, `"ss"`.
fn parse_am_time(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }

    if let Some(colon_pos) = value.rfind(':') {
        let time_part = &value[colon_pos + 1..];
        let prefix = &value[..colon_pos];

        if let Some(dot_pos) = time_part.find('.') {
            let secs: u32 = time_part[..dot_pos].parse().ok()?;
            let frac: u32 = time_part[dot_pos + 1..].parse().ok()?;
            let frac_secs = frac as f64 / 10f64.powi(time_part[dot_pos + 1..].len() as i32);

            if prefix.contains(':') {
                let h_m: Vec<&str> = prefix.split(':').collect();
                if h_m.len() == 2 {
                    let h: u32 = h_m[0].parse().ok()?;
                    let m: u32 = h_m[1].parse().ok()?;
                    Some((h as f64 * 3600.0) + (m as f64 * 60.0) + secs as f64 + frac_secs)
                } else {
                    None
                }
            } else {
                let m: u32 = prefix.parse().ok()?;
                Some((m as f64 * 60.0) + secs as f64 + frac_secs)
            }
        } else {
            let secs: u32 = time_part.parse().ok()?;
            if prefix.contains(':') {
                let h_m: Vec<&str> = prefix.split(':').collect();
                if h_m.len() == 2 {
                    let h: u32 = h_m[0].parse().ok()?;
                    let m: u32 = h_m[1].parse().ok()?;
                    Some((h as f64 * 3600.0) + (m as f64 * 60.0) + secs as f64)
                } else {
                    None
                }
            } else {
                let m: u32 = prefix.parse().ok()?;
                Some((m as f64 * 60.0) + secs as f64)
            }
        }
    } else if let Some(dot_pos) = value.find('.') {
        let secs: u32 = value[..dot_pos].parse().ok()?;
        let frac: u32 = value[dot_pos + 1..].parse().ok()?;
        let frac_secs = frac as f64 / 10f64.powi(value[dot_pos + 1..].len() as i32);
        Some(secs as f64 + frac_secs)
    } else {
        value.parse::<u32>().ok().map(|s| s as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_am_time_simple() {
        assert!((parse_am_time("01:23.45").unwrap() - 83.45).abs() < 0.001);
    }

    #[test]
    fn parse_am_time_hours() {
        assert!((parse_am_time("1:02:03.45").unwrap() - 3723.45).abs() < 0.001);
    }

    #[test]
    fn parse_am_time_seconds_only() {
        assert!((parse_am_time("42.5").unwrap() - 42.5).abs() < 0.001);
    }

    #[test]
    fn parse_plain_ttml() {
        let ttml = r#"
        <tt xmlns="http://www.w3.org/ns/ttml"
            xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"
            itunes:timing="None">
            <body><div>
                <p>Hello world</p>
                <p>Second line</p>
            </div></body>
        </tt>"#;
        let result = parse_ttml(ttml).unwrap();
        match result {
            Lyrics::Plain(text) => {
                assert!(text.contains("Hello world"));
                assert!(text.contains("Second line"));
            }
            _ => panic!("expected plain lyrics"),
        }
    }

    #[test]
    fn parse_line_timed_ttml() {
        let ttml = r#"
        <tt xmlns="http://www.w3.org/ns/ttml"
            xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
            <body><div>
                <p begin="00:01.00">First line</p>
                <p begin="00:05.50">Second line</p>
            </div></body>
        </tt>"#;
        let result = parse_ttml(ttml).unwrap();
        match result {
            Lyrics::Synced(lines) => {
                assert_eq!(lines.len(), 2);
                assert!((lines[0].start_time - 1.0).abs() < 0.001);
                assert_eq!(lines[0].text, "First line");
                assert!((lines[1].start_time - 5.5).abs() < 0.001);
                assert_eq!(lines[1].text, "Second line");
            }
            _ => panic!("expected synced lyrics"),
        }
    }

    #[test]
    fn parse_word_timed_ttml() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word" xml:lang="en"><head><metadata><ttm:agent type="person" xml:id="v1"/></metadata></head><body dur="3:26.426"><div begin="33.848" end="44.197"><p begin="33.848" end="35.283" ttm:agent="v1"><span begin="33.848" end="34.101">You</span> <span begin="34.101" end="34.577">feel</span> <span begin="34.577" end="35.283">it</span></p><p begin="35.382" end="36.515" ttm:agent="v1"><span begin="35.382" end="35.885">Creep</span> <span begin="35.885" end="36.515">in</span></p></div></body></tt>"#;
        let result = parse_ttml(ttml).unwrap();
        match result {
            Lyrics::Synced(lines) => {
                assert_eq!(lines.len(), 2);

                assert!((lines[0].start_time - 33.848).abs() < 0.001);
                assert!((lines[0].end_time.unwrap() - 35.283).abs() < 0.001);
                assert_eq!(lines[0].text, "You feel it");
                assert_eq!(lines[0].chunks.len(), 3);
                assert_eq!(lines[0].chunks[0].text, "You");
                assert_eq!(lines[0].chunks[1].text, " feel");
                assert_eq!(lines[0].chunks[2].text, " it");

                assert_eq!(lines[1].text, "Creep in");
                assert_eq!(lines[1].chunks.len(), 2);
            }
            _ => panic!("expected word-synced lyrics"),
        }
    }

    #[test]
    fn parse_empty_ttml() {
        assert!(parse_ttml("").is_none());
        assert!(parse_ttml("   ").is_none());
    }

    #[test]
    fn parse_real_syllable_ttml() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word" xml:lang="en"><head><metadata><ttm:agent type="person" xml:id="v1"/></metadata></head><body dur="3:26.426"><div begin="33.848" end="44.197"><p begin="33.848" end="35.283" ttm:agent="v1"><span begin="33.848" end="34.101">You</span> <span begin="34.101" end="34.577">feel</span> <span begin="34.577" end="35.283">it</span></p><p begin="35.382" end="36.515" ttm:agent="v1"><span begin="35.382" end="35.885">Creep</span> <span begin="35.885" end="36.515">in</span></p><p begin="36.580" end="39.115" ttm:agent="v1"><span begin="36.580" end="36.821">A</span> <span begin="36.821" end="37.475">thousand</span> <span begin="37.475" end="37.868">knives</span> <span begin="37.868" end="38.076">that</span> <span begin="38.076" end="38.516">sink</span> <span begin="38.516" end="39.115">in</span></p></div></body></tt>"#;
        let result = parse_ttml(ttml).unwrap();
        match result {
            Lyrics::Synced(lines) => {
                assert_eq!(lines.len(), 3);

                assert!((lines[0].start_time - 33.848).abs() < 0.001);
                assert_eq!(lines[0].text, "You feel it");
                assert_eq!(lines[0].chunks.len(), 3);
                assert_eq!(lines[0].chunks[0].text, "You");
                assert_eq!(lines[0].chunks[1].text, " feel");
                assert_eq!(lines[0].chunks[2].text, " it");

                assert_eq!(lines[1].text, "Creep in");
                assert_eq!(lines[1].chunks.len(), 2);

                assert_eq!(lines[2].text, "A thousand knives that sink in");
                assert_eq!(lines[2].chunks.len(), 6);
            }
            _ => panic!("expected word-synced lyrics"),
        }
    }

    #[test]
    fn parse_cjk_syllable_ttml() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word" xml:lang="ja"><head><metadata><ttm:agent type="person" xml:id="v1"/></metadata></head><body dur="3:32.759"><div begin="28.220" end="1:24.880"><p begin="28.220" end="33.220" ttm:agent="v1"><span begin="28.220" end="29.020">くるくる</span><span begin="29.020" end="29.820">くる</span><span begin="29.820" end="30.620">回る</span><span begin="30.620" end="31.420">世界を</span><span begin="31.420" end="32.220">漂っている</span></p><p begin="33.220" end="36.650" ttm:agent="v1"><span begin="33.220" end="34.220">漂っている</span><span begin="34.220" end="35.020">漂っている</span><span begin="35.020" end="36.650">のよ</span></p></div></body></tt>"#;
        let result = parse_ttml(ttml).unwrap();
        match result {
            Lyrics::Synced(lines) => {
                assert_eq!(lines.len(), 2);

                assert_eq!(lines[0].text, "くるくるくる回る世界を漂っている");
                assert_eq!(lines[0].chunks.len(), 5);
                assert_eq!(lines[0].chunks[0].text, "くるくる");
                assert_eq!(lines[0].chunks[1].text, "くる");
                assert_eq!(lines[0].chunks[2].text, "回る");
                assert_eq!(lines[0].chunks[3].text, "世界を");
                assert_eq!(lines[0].chunks[4].text, "漂っている");

                assert_eq!(lines[1].text, "漂っている漂っているのよ");
                assert_eq!(lines[1].chunks.len(), 3);
                assert_eq!(lines[1].chunks[0].text, "漂っている");
                assert_eq!(lines[1].chunks[1].text, "漂っている");
                assert_eq!(lines[1].chunks[2].text, "のよ");
            }
            _ => panic!("expected synced lyrics"),
        }
    }

    #[test]
    fn self_closing_tags_and_nested_bg_spans_do_not_corrupt_ttml() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word">
            <body><div>
                <p begin="00:01.00" end="00:02.00"/>
                <p begin="00:02.00" end="00:05.00">
                    <span begin="00:02.00" end="00:02.50"/>
                    <span begin="00:02.50" end="00:03.00">Main</span> <span begin="00:03.00" end="00:03.50">line</span>
                    <span ttm:role="x-bg"><span begin="00:03.50" end="00:04.00">(ooh</span> <span begin="00:04.00" end="00:04.50">yeah)</span></span>
                    <span ttm:role="x-translation">Translated</span>
                </p>
                <p begin="00:06.00" end="00:07.00"><span begin="00:06.00" end="00:07.00">Next</span></p>
            </div></body>
        </tt>"#;
        let Lyrics::Synced(lines) = parse_ttml(ttml).expect("parsed ttml") else {
            panic!("expected synced lyrics");
        };
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Main line");
        assert!(!lines[0].background);
        assert_eq!(lines[0].parent_line_index, None);

        assert_eq!(lines[1].text, "(ooh yeah)");
        assert!(lines[1].background);
        assert_eq!(lines[1].parent_line_index, Some(0));
        assert_eq!(lines[1].chunks.len(), 2);

        assert_eq!(lines[2].text, "Next");
        assert!(!lines[2].background);
    }

    #[test]
    fn self_closing_p_does_not_leak_in_plain_or_line_timed_ttml() {
        let plain =
            r#"<tt itunes:timing="None"><body><div><p/><p>Clean line</p></div></body></tt>"#;
        assert_eq!(
            parse_ttml(plain),
            Some(Lyrics::Plain("Clean line".to_string()))
        );

        let timed = r#"<tt><body><div><p begin="00:01.00"/><p begin="00:02.00">After empty</p></div></body></tt>"#;
        let Lyrics::Synced(lines) = parse_ttml(timed).expect("timed") else {
            panic!("expected synced");
        };
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "After empty");
        assert!((lines[0].start_time - 2.0).abs() < 0.001);
    }

    #[test]
    fn timed_wrapper_spans_preserve_spaces_between_children_and_join_adjacent_syllables() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word">
            <body><div>
                <p begin="00:01.00" end="00:05.00">
                    <span begin="00:01.00" end="00:03.00"><span begin="00:01.00" end="00:01.50">hel</span><span begin="00:01.50" end="00:02.00">lo</span> <span begin="00:02.00" end="00:03.00">world</span></span>
                    <span ttm:role="x-bg" begin="00:03.00" end="00:05.00"><span begin="00:03.00" end="00:04.00">back</span> <span begin="00:04.00" end="00:05.00">vocals</span></span>
                </p>
            </div></body>
        </tt>"#;
        let Lyrics::Synced(lines) = parse_ttml(ttml).expect("parsed ttml") else {
            panic!("expected synced lyrics");
        };
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "hello world");
        assert_eq!(lines[0].chunks.len(), 3);
        assert_eq!(lines[0].chunks[0].text, "hel");
        assert_eq!(lines[0].chunks[1].text, "lo");
        assert_eq!(lines[0].chunks[2].text, " world");

        assert!(lines[1].background);
        assert_eq!(lines[1].text, "back vocals");
        assert_eq!(lines[1].chunks.len(), 2);
        assert_eq!(lines[1].chunks[0].text, "back");
        assert_eq!(lines[1].chunks[1].text, " vocals");
    }
}
