//! Shared RFC-3339 / ISO-8601 timestamp parsing and local UTC offset lookup.

/// A parsed timestamp in UTC Unix seconds together with the timezone offset
/// written on the wire (if an explicit offset was present; `None` for `Z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedTimestamp {
    pub utc_secs: i64,
    pub explicit_offset_secs: Option<i64>,
}

/// Whether `year` is a leap year in the proleptic Gregorian calendar.
pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Number of calendar days in `(year, month)` for `1 <= month <= 12`.
pub fn days_in_month(year: i64, month: i64) -> Option<i64> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

/// Convert a validated proleptic Gregorian calendar timestamp to Unix seconds.
pub fn ymd_hms_to_unix(
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    min: i64,
    sec: i64,
) -> Option<i64> {
    let max_day = days_in_month(year, month)?;
    if !(1..=max_day).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=60).contains(&sec)
    {
        return None;
    }
    let sec = sec.min(59);
    let y = year.checked_sub(i64::from(month <= 2))?;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era
        .checked_mul(146_097)?
        .checked_add(doe)?
        .checked_sub(719_468)?;
    days.checked_mul(86_400)?
        .checked_add(hour * 3600 + min * 60 + sec)
}

/// Parse an RFC-3339 / ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SS[.frac](Z|+HH:MM|-HH:MM)`),
/// strictly validating calendar ranges and converting any timezone offset to true UTC seconds.
pub fn parse_rfc3339(input: &str) -> Option<ParsedTimestamp> {
    let s = input.trim();
    let sep = s.find(['T', 't', ' '])?;
    let (date, rest) = (&s[..sep], &s[sep + 1..]);

    let mut dp = date.split('-');
    let year_s = dp.next()?;
    let month_s = dp.next()?;
    let day_s = dp.next()?;
    if dp.next().is_some()
        || year_s.len() != 4
        || month_s.len() != 2
        || day_s.len() != 2
        || !year_s.bytes().all(|b| b.is_ascii_digit())
        || !month_s.bytes().all(|b| b.is_ascii_digit())
        || !day_s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let year: i64 = year_s.parse().ok()?;
    let month: i64 = month_s.parse().ok()?;
    let day: i64 = day_s.parse().ok()?;

    // Split off the trailing timezone specifier (`Z`, `z`, `+...`, `-...`).
    let (time_and_frac, tz_str) = if let Some(stripped) = rest.strip_suffix(['Z', 'z']) {
        (stripped, "Z")
    } else {
        let tz_pos = rest.rfind(['+', '-'])?;
        (&rest[..tz_pos], &rest[tz_pos..])
    };

    let (time_part, frac_part) = match time_and_frac.split_once('.') {
        Some((t, f)) => (t, Some(f)),
        None => (time_and_frac, None),
    };
    if let Some(frac) = frac_part
        && (frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }

    let mut tp = time_part.split(':');
    let hour_s = tp.next()?;
    let min_s = tp.next()?;
    let sec_s = tp.next()?;
    if tp.next().is_some()
        || hour_s.len() != 2
        || min_s.len() != 2
        || sec_s.len() != 2
        || !hour_s.bytes().all(|b| b.is_ascii_digit())
        || !min_s.bytes().all(|b| b.is_ascii_digit())
        || !sec_s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hour: i64 = hour_s.parse().ok()?;
    let min: i64 = min_s.parse().ok()?;
    let sec: i64 = sec_s.parse().ok()?;

    let wall_secs = ymd_hms_to_unix(year, month, day, hour, min, sec)?;

    let (offset_secs, explicit) = if tz_str == "Z" {
        (0i64, None)
    } else {
        let off = parse_tz_offset(tz_str)?;
        (off, Some(off))
    };

    let utc_secs = wall_secs.checked_sub(offset_secs)?;
    Some(ParsedTimestamp {
        utc_secs,
        explicit_offset_secs: explicit,
    })
}

/// Convenience wrapper returning only the UTC Unix seconds.
pub fn parse_rfc3339_utc(input: &str) -> Option<i64> {
    parse_rfc3339(input).map(|p| p.utc_secs)
}

fn parse_tz_offset(tz: &str) -> Option<i64> {
    let bytes = tz.as_bytes();
    let sign = match bytes.first().copied()? {
        b'+' => 1i64,
        b'-' => -1i64,
        _ => return None,
    };
    let body = &tz[1..];
    if !body.is_ascii() {
        return None;
    }
    let (h_str, m_str) = if let Some((h, m)) = body.split_once(':') {
        (h, m)
    } else if body.len() == 4 {
        (&body[..2], &body[2..])
    } else if body.len() == 2 {
        (body, "00")
    } else {
        return None;
    };
    if h_str.len() != 2
        || m_str.len() != 2
        || !h_str.bytes().all(|b| b.is_ascii_digit())
        || !m_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hours: i64 = h_str.parse().ok()?;
    let mins: i64 = m_str.parse().ok()?;
    if !(0..=23).contains(&hours) || !(0..=59).contains(&mins) {
        return None;
    }
    Some(sign * (hours * 3600 + mins * 60))
}

/// Local timezone offset from UTC in seconds at `unix_secs` (positive east of UTC).
pub fn local_utc_offset_secs_at(unix_secs: i64) -> i64 {
    #[cfg(unix)]
    {
        // SAFETY: `localtime_r` writes into our stack-allocated `libc::tm` without
        // mutating process environment variables and handles out-of-range timestamps
        // by returning null.
        unsafe {
            let t = unix_secs as libc::time_t;
            #[allow(clippy::useless_conversion)]
            if i64::from(t) != unix_secs {
                return 0;
            }
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&t, &mut tm).is_null() {
                return 0;
            }
            #[allow(clippy::unnecessary_cast)]
            {
                tm.tm_gmtoff as i64
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = unix_secs;
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_z_and_signed_offsets_to_same_utc_instant() {
        let z = parse_rfc3339("2025-01-10T12:00:00Z").expect("Z");
        let plus = parse_rfc3339("2025-01-10T15:00:00+03:00").expect("+03:00");
        let minus = parse_rfc3339("2025-01-10T07:00:00-05:00").expect("-05:00");
        let half = parse_rfc3339("2025-01-10T17:30:00.123+05:30").expect("+05:30");

        assert_eq!(z.explicit_offset_secs, None);
        assert_eq!(plus.explicit_offset_secs, Some(3 * 3600));
        assert_eq!(minus.explicit_offset_secs, Some(-5 * 3600));
        assert_eq!(half.explicit_offset_secs, Some(5 * 3600 + 1800));

        assert_eq!(z.utc_secs, plus.utc_secs);
        assert_eq!(z.utc_secs, minus.utc_secs);
        assert_eq!(z.utc_secs, half.utc_secs);
    }

    #[test]
    fn validates_calendar_and_offset_ranges() {
        assert!(parse_rfc3339("2024-02-29T00:00:00Z").is_some());
        assert!(parse_rfc3339("2025-02-29T00:00:00Z").is_none());
        assert!(parse_rfc3339("2025-13-01T00:00:00Z").is_none());
        assert!(parse_rfc3339("2025-04-31T00:00:00Z").is_none());
        assert!(parse_rfc3339("2025-01-10T24:00:00Z").is_none());
        assert!(parse_rfc3339("2025-01-10T12:60:00Z").is_none());
        assert!(parse_rfc3339("2025-01-10T12:00:00+25:00").is_none());
        assert!(parse_rfc3339("2025-01-10T12:00:00+03:60").is_none());
        assert!(parse_rfc3339("2025-01-10T12:00:00").is_none());
        assert!(parse_rfc3339("2025-01-10T12:00:00+😀").is_none());
        assert!(parse_rfc3339("2025-01-10T12:00:00+a€").is_none());
    }
}
