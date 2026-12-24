//! Discovery aggregation helpers: New Releases grouping, Editors' Picks matching,
//! and Release Countdown auto-unlock state.

use std::collections::BTreeMap;

/// Filter for the New Releases feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReleaseTypeFilter {
    #[default]
    All,
    Album,
    Single,
    Ep,
    Compilation,
}

impl ReleaseTypeFilter {
    pub fn matches(self, release_type: &str) -> bool {
        if self == Self::All {
            return true;
        }
        let lower = release_type.trim().to_ascii_lowercase();
        let is_compilation = lower.contains("compilation") || lower.contains("anthology");
        let is_ep = lower == "ep"
            || lower.contains("extended play")
            || lower
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|tok| tok == "ep");
        let is_single = lower.contains("single");
        let is_album = lower.contains("album") || lower == "lp";
        match self {
            Self::All => true,
            Self::Compilation => is_compilation,
            Self::Ep => !is_compilation && is_ep,
            Self::Single => !is_compilation && !is_ep && is_single,
            Self::Album => !is_compilation && !is_ep && !is_single && is_album,
        }
    }
}

/// Date bucket for grouping followed-artist releases on the New Releases page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReleaseGroupBucket {
    Upcoming,
    ThisWeek,
    LastWeek,
    /// Negative-ordered via caller when displaying newest months first.
    Month {
        year: i32,
        month: u32,
    },
}

/// One normalized release item aggregated from one or more providers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseEntry {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub release_type: String,
    /// ISO `YYYY-MM-DD` release date.
    pub release_date: String,
    pub service: String,
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// Parse an ISO `YYYY-MM-DD` date, with or without a time, into `(year, month, day)`.
pub fn parse_iso_date(date: &str) -> Option<(i32, u32, u32)> {
    // The time goes first: its UTC offset may hold a `-` too.
    let mut parts = date.trim().split(['T', ' ']).next()?.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let max_day = days_in_month(year, month);
    if day < 1 || day > max_day {
        return None;
    }
    Some((year, month, day))
}

/// Civil date to days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Classify a release date relative to `today_iso` (`YYYY-MM-DD`).
pub fn classify_release_bucket(release_date: &str, today_iso: &str) -> Option<ReleaseGroupBucket> {
    let (ry, rm, rd) = parse_iso_date(release_date)?;
    let (ty, tm, td) = parse_iso_date(today_iso)?;
    let diff = days_from_civil(ty, tm, td) - days_from_civil(ry, rm, rd);
    if diff < 0 {
        Some(ReleaseGroupBucket::Upcoming)
    } else if diff < 7 {
        Some(ReleaseGroupBucket::ThisWeek)
    } else if diff < 14 {
        Some(ReleaseGroupBucket::LastWeek)
    } else {
        Some(ReleaseGroupBucket::Month {
            year: ry,
            month: rm,
        })
    }
}

/// Group releases by date bucket, filtering by `filter` and sorting newest first within each bucket.
pub fn group_releases_by_date(
    releases: Vec<ReleaseEntry>,
    today_iso: &str,
    filter: ReleaseTypeFilter,
) -> Vec<(ReleaseGroupBucket, Vec<ReleaseEntry>)> {
    let mut upcoming = Vec::new();
    let mut this_week = Vec::new();
    let mut last_week = Vec::new();
    let mut months: BTreeMap<(i32, u32), Vec<ReleaseEntry>> = BTreeMap::new();

    for entry in releases {
        if !filter.matches(&entry.release_type) {
            continue;
        }
        let Some(bucket) = classify_release_bucket(&entry.release_date, today_iso) else {
            continue;
        };
        match bucket {
            ReleaseGroupBucket::Upcoming => upcoming.push(entry),
            ReleaseGroupBucket::ThisWeek => this_week.push(entry),
            ReleaseGroupBucket::LastWeek => last_week.push(entry),
            ReleaseGroupBucket::Month { year, month } => {
                months.entry((year, month)).or_default().push(entry);
            }
        }
    }

    let date_key = |entry: &ReleaseEntry| -> i64 {
        parse_iso_date(&entry.release_date)
            .map(|(y, m, d)| days_from_civil(y, m, d))
            .unwrap_or(i64::MIN)
    };
    let sort_desc = |items: &mut Vec<ReleaseEntry>| {
        items.sort_by(|a, b| {
            date_key(b)
                .cmp(&date_key(a))
                .then_with(|| a.title.cmp(&b.title))
        });
    };
    let mut out = Vec::new();
    if !upcoming.is_empty() {
        upcoming.sort_by(|a, b| {
            date_key(a)
                .cmp(&date_key(b))
                .then_with(|| a.title.cmp(&b.title))
        });
        out.push((ReleaseGroupBucket::Upcoming, upcoming));
    }
    if !this_week.is_empty() {
        sort_desc(&mut this_week);
        out.push((ReleaseGroupBucket::ThisWeek, this_week));
    }
    if !last_week.is_empty() {
        sort_desc(&mut last_week);
        out.push((ReleaseGroupBucket::LastWeek, last_week));
    }
    for ((year, month), mut items) in months.into_iter().rev() {
        sort_desc(&mut items);
        out.push((ReleaseGroupBucket::Month { year, month }, items));
    }
    out
}

/// Countdown state for an unreleased album or track; automatically unlocks at `unlocks_at_unix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseCountdown {
    pub release_date: String,
    pub unlocks_at_unix: u64,
}

impl ReleaseCountdown {
    /// Construct from an ISO `YYYY-MM-DD` date (unlocking at 00:00 UTC of that day).
    pub fn from_iso_date(release_date: &str) -> Option<Self> {
        let (y, m, d) = parse_iso_date(release_date)?;
        let days = days_from_civil(y, m, d);
        let unix = u64::try_from(days.checked_mul(86_400)?).ok()?;
        Some(Self {
            release_date: format!("{y:04}-{m:02}-{d:02}"),
            unlocks_at_unix: unix,
        })
    }

    pub fn is_unlocked(&self, now_unix: u64) -> bool {
        now_unix >= self.unlocks_at_unix
    }

    pub fn remaining_secs(&self, now_unix: u64) -> u64 {
        self.unlocks_at_unix.saturating_sub(now_unix)
    }

    /// Compact countdown display (`3d 12h`, `4h 15m`, or `0m` once unlocked).
    pub fn format_remaining(&self, now_unix: u64) -> String {
        let rem = self.remaining_secs(now_unix);
        if rem == 0 {
            return "0m".to_string();
        }
        let days = rem / 86_400;
        let hours = (rem % 86_400) / 3_600;
        let mins = (rem % 3_600) / 60;
        if days > 0 {
            format!("{days}d {hours}h")
        } else if hours > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{}m", mins.max(1))
        }
    }
}

/// Whether a catalog shelf title represents curated Editors' Picks.
pub fn is_editors_pick_shelf(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.contains("editor")
        || lower.contains("staff pick")
        || lower.contains("curated")
        || lower.contains("apple music picks")
}

/// Whether a catalog shelf title represents a New Releases feed.
pub fn is_new_releases_shelf(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.contains("new release")
        || lower.contains("latest release")
        || lower.contains("fresh finds")
        || lower.contains("just released")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_releases_into_upcoming_this_week_last_week_and_months() {
        let items = vec![
            ReleaseEntry {
                id: "1".into(),
                title: "Future LP".into(),
                artist: "A".into(),
                release_type: "Album".into(),
                release_date: "2026-12-28".into(),
                service: "applemusic".into(),
            },
            ReleaseEntry {
                id: "2".into(),
                title: "Fresh Drop".into(),
                artist: "B".into(),
                release_type: "Single".into(),
                release_date: "2026-12-20".into(),
                service: "ytmusic".into(),
            },
            ReleaseEntry {
                id: "3".into(),
                title: "Last Week EP".into(),
                artist: "C".into(),
                release_type: "EP".into(),
                release_date: "2026-12-12".into(),
                service: "spotify".into(),
            },
            ReleaseEntry {
                id: "4".into(),
                title: "Autumn Record".into(),
                artist: "D".into(),
                release_type: "Album".into(),
                release_date: "2026-10-05".into(),
                service: "subsonic".into(),
            },
        ];
        let grouped = group_releases_by_date(items, "2026-12-22", ReleaseTypeFilter::All);
        assert_eq!(grouped.len(), 4);
        assert_eq!(grouped[0].0, ReleaseGroupBucket::Upcoming);
        assert_eq!(grouped[1].0, ReleaseGroupBucket::ThisWeek);
        assert_eq!(grouped[2].0, ReleaseGroupBucket::LastWeek);
        assert_eq!(
            grouped[3].0,
            ReleaseGroupBucket::Month {
                year: 2026,
                month: 10
            }
        );
    }

    #[test]
    fn a_release_date_reads_with_any_time_and_offset() {
        for date in [
            "2026-12-20",
            "2026-12-20T00:00:00Z",
            "2026-12-20T00:00:00-05:00",
            "2026-12-20 00:00:00 -0500",
        ] {
            assert_eq!(parse_iso_date(date), Some((2026, 12, 20)), "{date}");
        }
        assert_eq!(parse_iso_date("2026-12-20-05"), None);
        assert_eq!(parse_iso_date("2026-12"), None);
    }

    #[test]
    fn release_countdown_unlocks_automatically_at_release_timestamp() {
        let cd = ReleaseCountdown::from_iso_date("2026-12-25").unwrap();
        let before = cd.unlocks_at_unix - (2 * 86_400 + 5 * 3_600);
        assert!(!cd.is_unlocked(before));
        assert_eq!(cd.format_remaining(before), "2d 5h");
        assert!(cd.is_unlocked(cd.unlocks_at_unix));
        assert_eq!(cd.format_remaining(cd.unlocks_at_unix), "0m");
    }

    #[test]
    fn shelf_classifiers_recognize_editors_picks_and_new_releases() {
        assert!(is_editors_pick_shelf("Editors' Picks"));
        assert!(is_editors_pick_shelf("Curated by Apple Music"));
        assert!(is_new_releases_shelf("New Releases for You"));
        assert!(!is_editors_pick_shelf("Recently Played"));
    }
}
