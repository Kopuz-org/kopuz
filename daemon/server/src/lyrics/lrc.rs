use super::{LyricChunk, LyricLine};

fn append_translation(target: &mut String, text: &str) {
    let text = text.trim();

    if text.is_empty() {
        return;
    }

    if !target.is_empty() {
        target.push('\n');
    }

    if text.starts_with('(') && text.ends_with(')') {
        target.push_str(text);
    } else {
        target.push('(');
        target.push_str(text);
        target.push(')');
    }
}

fn append_line_translation(target: &mut LyricLine, text: &str) {
    append_translation(&mut target.text, text);
}

pub(super) fn parse_lrc(lrc_text: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = Vec::new();
    let mut blanks: Vec<f64> = Vec::new();

    for raw_line in lrc_text.lines() {
        let (line_timestamps, content) = extract_line_timestamps(raw_line);
        let (text, words) = parse_enhanced_words(content);

        if line_timestamps.is_empty() {
            let is_metadata_tag = raw_line.trim().starts_with('[')
                && raw_line.trim().ends_with(']')
                && raw_line.contains(':');
            if is_metadata_tag {
                continue;
            }

            if !words.is_empty() {
                lines.push(LyricLine {
                    start_time: words[0].start_time,
                    end_time: None,
                    text,
                    chunks: words,
                    parent_line_index: None,
                    background: false,
                    opposite_turn: false,
                });
            } else if !text.is_empty()
                && let Some(last) = lines.last_mut()
            {
                append_line_translation(last, &text);
            }
            continue;
        }

        if text.is_empty() && words.is_empty() {
            blanks.extend(line_timestamps);
            continue;
        }

        for start_time in line_timestamps {
            lines.push(LyricLine {
                start_time,
                end_time: None,
                text: text.clone(),
                chunks: words.clone(),
                parent_line_index: None,
                background: false,
                opposite_turn: false,
            });
        }
    }

    lines.sort_by(|a, b| {
        a.start_time
            .partial_cmp(&b.start_time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut merged: Vec<LyricLine> = Vec::new();

    for mut line in lines {
        if let Some(last) = merged.last_mut()
            && last.start_time == line.start_time
        {
            if last.chunks.is_empty() && !line.chunks.is_empty() {
                last.chunks = std::mem::take(&mut line.chunks);
            }
            if last.end_time.is_none() {
                last.end_time = line.end_time;
            }
            append_line_translation(last, &line.text);
            continue;
        }

        merged.push(line);
    }

    end_lines_at_blanks(&mut merged, blanks);
    merged
}

/// A timed blank row marks where the voice stops, so it ends the line sung before it.
fn end_lines_at_blanks(lines: &mut [LyricLine], mut blanks: Vec<f64>) {
    blanks.sort_by(f64::total_cmp);
    for blank in blanks {
        let next = lines.partition_point(|line| line.start_time < blank);
        // Sharing a line's timestamp makes it an empty translation row, not a stop.
        if lines.get(next).is_some_and(|line| line.start_time == blank) {
            continue;
        }
        let Some(line) = next.checked_sub(1).and_then(|last| lines.get_mut(last)) else {
            continue;
        };
        // A line cannot end before its last word is sung.
        if line
            .chunks
            .last()
            .is_none_or(|chunk| chunk.start_time < blank)
        {
            line.end_time.get_or_insert(blank);
        }
    }
}

pub(super) fn extract_line_timestamps(line: &str) -> (Vec<f64>, &str) {
    let mut timestamps = Vec::new();
    let mut rest = line.trim_start();

    while let Some(after_open) = rest.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            break;
        };

        let tag = &after_open[..close_idx];
        let after_tag = &after_open[close_idx + 1..];
        if let Some(time) = parse_lrc_time(tag) {
            timestamps.push(time);
            rest = after_tag;
        } else if tag.chars().any(|c| c.is_ascii_alphabetic()) && tag.contains(':') {
            rest = after_tag;
        } else {
            break;
        }
    }

    (timestamps, rest)
}

pub(super) fn parse_enhanced_words(content: &str) -> (String, Vec<LyricChunk>) {
    let mut words = Vec::new();
    let mut text = String::new();
    let mut rest = content;
    let mut pending_time: Option<f64> = None;

    while let Some(open_idx) = rest.find('<') {
        let before = &rest[..open_idx];
        text.push_str(before);
        if let Some(start_time) = pending_time.take()
            && !before.is_empty()
        {
            words.push(LyricChunk {
                start_time,
                text: before.to_string(),
            });
        }

        let after_open = &rest[open_idx + 1..];
        let Some(close_idx) = after_open.find('>') else {
            text.push_str(&rest[open_idx..]);
            rest = "";
            break;
        };

        let tag = &after_open[..close_idx];
        if let Some(time) = parse_lrc_time(tag) {
            pending_time = Some(time);
            rest = &after_open[close_idx + 1..];
        } else {
            text.push('<');
            text.push_str(tag);
            text.push('>');
            rest = &after_open[close_idx + 1..];
        }
    }

    text.push_str(rest);
    if let Some(start_time) = pending_time
        && !rest.is_empty()
    {
        words.push(LyricChunk {
            start_time,
            text: rest.to_string(),
        });
    }

    (text.trim().to_string(), words)
}

fn parse_uint_digits(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse::<u64>().ok()
}

fn parse_lrc_time(time_str: &str) -> Option<f64> {
    let (whole, frac_secs) = match time_str.split_once('.') {
        Some((whole, frac)) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let capped = &frac[..frac.len().min(9)];
            let frac_val = capped.parse::<u64>().ok()?;
            let divisor = 10_f64.powi(capped.len() as i32);
            (whole, frac_val as f64 / divisor)
        }
        None => (time_str, 0.0),
    };

    let mut parts = whole.split(':');
    let first = parse_uint_digits(parts.next()?)?;
    let second = parse_uint_digits(parts.next()?)?;
    let total_secs = match parts.next() {
        None => (first as f64) * 60.0 + (second as f64) + frac_secs,
        Some(third_str) => {
            if parts.next().is_some() {
                return None;
            }
            let third = parse_uint_digits(third_str)?;
            (first as f64) * 3600.0 + (second as f64) * 60.0 + (third as f64) + frac_secs
        }
    };
    total_secs.is_finite().then_some(total_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mm_ss_and_hh_mm_ss_with_optional_fraction() {
        assert!((parse_lrc_time("01:23.45").unwrap() - 83.45).abs() < 1e-6);
        assert!((parse_lrc_time("02:05").unwrap() - 125.0).abs() < 1e-6);
        assert!((parse_lrc_time("01:02:03").unwrap() - 3723.0).abs() < 1e-6);
        assert!((parse_lrc_time("01:02:03.45").unwrap() - 3723.45).abs() < 1e-6);
        assert!((parse_lrc_time("00:05.125").unwrap() - 5.125).abs() < 1e-6);
    }

    #[test]
    fn rejects_nan_inf_negative_and_malformed_timestamps() {
        for bad in [
            "NaN:00",
            "inf:00",
            "-01:00",
            "01:-02",
            "01:02.-5",
            "01:02.3.4",
            "01:02:03:04",
            "01:",
            ":05",
            "01:05.",
            "abc:def",
        ] {
            assert_eq!(parse_lrc_time(bad), None, "expected None for {bad:?}");
        }
    }
}
