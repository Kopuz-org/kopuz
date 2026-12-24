//! In-memory Unicode-aware search for corpus-backed media sources.

use std::collections::{HashMap, HashSet};

use reader::{Album, Track};

use crate::matching;

fn fold_fields<'a>(fields: impl IntoIterator<Item = &'a str>) -> String {
    let fields = fields.into_iter();
    let mut folded = String::with_capacity(fields.size_hint().0 * 16);
    for field in fields {
        folded.extend(field.chars().flat_map(char::to_lowercase));
        folded.push('\0');
    }
    folded
}

/// `Some(false)` for fields holding the lowercased query as typed, `Some(true)` for ones that hold each of its words somewhere.
fn hit(query: &str, words: &[&str], fields: &[&str]) -> Option<bool> {
    if fold_fields(fields.iter().copied()).contains(query) {
        return Some(false);
    }
    let folded: Vec<String> = fields.iter().map(|field| matching::fold(field)).collect();
    let found = |word: &&str| folded.iter().any(|field| field.contains(*word));
    (!words.is_empty() && words.iter().all(found)).then_some(true)
}

/// Filter a lowercased query against tracks and albums from one source; rows holding it as typed come first.
pub(super) fn filter(
    query: &str,
    tracks: Vec<Track>,
    albums: Vec<Album>,
) -> (Vec<Track>, Vec<Album>) {
    let folded = matching::fold(query);
    let words: Vec<&str> = folded.split_whitespace().collect();
    let album_genres: HashMap<&str, &str> = albums
        .iter()
        .map(|album| (album.id.as_str(), album.genre.as_str()))
        .collect();
    let mut matching_tracks: Vec<(bool, Track)> = tracks
        .into_iter()
        .filter_map(|track| {
            let genre = album_genres
                .get(track.album_id.as_str())
                .copied()
                .unwrap_or_default();
            let fields = [&track.title, &track.artist, &track.album, genre];
            Some((hit(query, &words, &fields)?, track))
        })
        .collect();
    drop(album_genres);
    matching_tracks.sort_by_key(|(loose, _)| *loose);

    let mut matching_albums: Vec<(bool, Album)> = albums
        .into_iter()
        .filter_map(|album| {
            let fields = [album.title.as_str(), &album.artist, &album.genre];
            Some((hit(query, &words, &fields)?, album))
        })
        .collect();
    matching_albums.sort_by_key(|(loose, _)| *loose);
    let mut seen_titles = HashSet::new();

    (
        matching_tracks
            .into_iter()
            .map(|(_, track)| track)
            .take(100)
            .collect(),
        matching_albums
            .into_iter()
            .map(|(_, album)| album)
            .filter(|album| seen_titles.insert(fold_fields([album.title.trim()])))
            .take(30)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_multiple_fields_into_one_search_buffer() {
        let folded = fold_fields(["Björk", "İstanbul", "ROCK"]);
        assert!(folded.contains(&"BJÖRK".to_lowercase()));
        assert!(folded.contains(&"İSTANBUL".to_lowercase()));
        assert!(folded.contains("rock"));
    }

    fn track(title: &str, artist: &str, album: &str) -> Track {
        serde_json::from_value(serde_json::json!({
            "id": { "Local": format!("/{artist}/{title}.flac") },
            "album_id": album,
            "title": title,
            "artist": artist,
            "album": album,
            "duration": 1,
            "khz": 44100,
        }))
        .expect("track")
    }

    fn titles(query: &str, tracks: &[Track]) -> Vec<String> {
        let (tracks, _) = filter(&query.to_lowercase(), tracks.to_vec(), Vec::new());
        tracks.into_iter().map(|track| track.title).collect()
    }

    #[test]
    fn words_may_be_spread_over_the_fields() {
        let library = [
            track("Long Player One", "Aurora Fixture", "Marathon"),
            track("Long Player Two", "Aurora Fixture", "Marathon"),
            track("İçimdeki Çocuk Ağlıyor", "Şebnem Ferah", "Kadın"),
        ];
        assert_eq!(
            titles("Aurora Fixture Long Player One", &library),
            ["Long Player One"]
        );
        assert_eq!(
            titles("içimdeki çocuk", &library),
            ["İçimdeki Çocuk Ağlıyor"]
        );
        assert_eq!(titles("sebnem ferah", &library), ["İçimdeki Çocuk Ağlıyor"]);
        assert!(titles("Aurora Fixture Nothing", &library).is_empty());
    }

    #[test]
    fn rows_holding_the_query_as_typed_are_never_crowded_out() {
        let mut library: Vec<Track> = (0..150)
            .map(|n| track(&format!("Night {n}"), "Coral", "A"))
            .collect();
        library.push(track("Coral Night", "Someone", "B"));
        library.push(track("ong ay", "?!", "B"));
        assert_eq!(titles("coral night", &library)[0], "Coral Night");
        // Parts of words and symbols matched before words did.
        assert_eq!(titles("ng a", &library), ["ong ay"]);
        assert_eq!(titles("?!", &library), ["ong ay"]);
    }
}
