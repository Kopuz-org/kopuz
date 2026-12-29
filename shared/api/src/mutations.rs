//! Changing the library: tags, deletions, artwork.
//!
//! These are the operations that touch a file on disk or push to a server, so
//! they belong to whoever holds the credentials and the library roots. A
//! client says what it wants changed and by which key; it never names a path.

/// What to do with an entity's picture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ArtworkChange {
    #[default]
    Keep,
    Remove,
    /// Replace it with these bytes. The format is detected, not declared.
    Set(Vec<u8>),
}

/// Edits to one track's tags. A field left `None` keeps its current value;
/// the `clear_*` flags are how a number is removed, since `None` already
/// means "unchanged".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackMetadataPatch {
    pub key: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub replace_artist: bool,
    pub album: Option<String>,
    pub track_number: Option<u32>,
    pub clear_track_number: bool,
    pub disc_number: Option<u32>,
    pub clear_disc_number: bool,
    /// Embedded cover art, changed in the same write as the tags.
    pub cover: ArtworkChange,
    pub album_artist: Option<String>,
    pub track_total: Option<u32>,
    pub clear_track_total: bool,
    pub disc_total: Option<u32>,
    pub clear_disc_total: bool,
    pub composer: Option<String>,
    pub publisher: Option<String>,
    pub isrc: Option<String>,
    pub comment: Option<String>,
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, as [`parse_release_date`] takes it.
    pub release_date: Option<String>,
    /// Preserve the audio file's original modification timestamp after writing tags.
    pub keep_dates: bool,
}

/// What the fields of a [`TrackMetadataPatch`] that [`crate::TrackInfo`] does
/// not carry hold in the file now; blank or `None` for a tag it lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackTags {
    pub album_artist: String,
    pub track_total: Option<u32>,
    pub disc_total: Option<u32>,
    pub composer: String,
    pub publisher: String,
    pub isrc: String,
    pub comment: String,
    /// As written in the file when it is not a date [`parse_release_date`] takes.
    pub release_date: String,
}

/// A typed release date as `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, or `None` for
/// anything else: an ID3 date in another shape makes the file unreadable.
pub fn parse_release_date(raw: &str) -> Option<String> {
    let mut parts = raw.trim().split(['-', '/']);
    let number = |part: &str, digits: std::ops::RangeInclusive<usize>| {
        let plain = digits.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| part.parse::<u16>().ok()).flatten()
    };
    let year = number(parts.next()?, 4..=4).filter(|year| *year >= 1000)?;
    let Some(month) = parts.next() else {
        return Some(format!("{year}"));
    };
    let month = number(month, 1..=2).filter(|month| (1..=12).contains(month))?;
    let Some(day) = parts.next() else {
        return Some(format!("{year}-{month:02}"));
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let day = number(day, 1..=2).filter(|day| (1..=days).contains(day))?;
    parts
        .next()
        .is_none()
        .then(|| format!("{year}-{month:02}-{day:02}"))
}

/// A picture for an entity that stores one outside a track's tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkUpload {
    pub target: crate::ArtworkTarget,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::parse_release_date;

    #[test]
    fn only_a_year_first_date_is_taken() {
        for (typed, date) in [
            ("2020", "2020"),
            (" 2020-05 ", "2020-05"),
            ("2020/05/17", "2020-05-17"),
            ("2020-5-7", "2020-05-07"),
            ("2024-02-29", "2024-02-29"),
        ] {
            assert_eq!(parse_release_date(typed).as_deref(), Some(date), "{typed}");
        }
        for typed in [
            "",
            "17.05.2020",
            "17/05/2020",
            "17-05-2020",
            "05-2020",
            "0017-05-20",
            "2020.05.17",
            "20200517",
            "2020-13",
            "2020-00-00",
            "2023-02-29",
            "2020-05-",
            "2020-05-17-01",
            "2020-05-17T00:00:00Z",
            "May 2020",
            "soon",
        ] {
            assert_eq!(parse_release_date(typed), None, "{typed}");
        }
    }
}
