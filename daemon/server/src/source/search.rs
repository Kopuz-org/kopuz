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

/// How a row answers the query, best first.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// The query is its title.
    Titled,
    /// A field holds the query as typed.
    Typed,
    /// Its fields hold every word somewhere.
    Spread,
}

/// The rank of a row whose title is the first of `fields`, for a lowercased query and that query folded.
fn rank(query: &str, folded_query: &str, fields: &[&str]) -> Option<Rank> {
    let folded: Vec<String> = fields.iter().map(|field| matching::fold(field)).collect();
    if !folded_query.is_empty() && folded.first().is_some_and(|title| title == folded_query) {
        return Some(Rank::Titled);
    }
    if fold_fields(fields.iter().copied()).contains(query) {
        return Some(Rank::Typed);
    }
    let mut words = folded_query.split_whitespace().peekable();
    let found = |word: &str| folded.iter().any(|field| field.contains(word));
    (words.peek().is_some() && words.all(found)).then_some(Rank::Spread)
}

/// Filter a lowercased query against tracks and albums from one source, best matches first.
pub(super) fn filter(
    query: &str,
    tracks: Vec<Track>,
    albums: Vec<Album>,
) -> (Vec<Track>, Vec<Album>) {
    let folded = matching::fold(query);
    let album_genres: HashMap<&str, &str> = albums
        .iter()
        .map(|album| (album.id.as_str(), album.genre.as_str()))
        .collect();
    let mut matching_tracks: Vec<(Rank, Track)> = tracks
        .into_iter()
        .filter_map(|track| {
            let genre = album_genres
                .get(track.album_id.as_str())
                .copied()
                .unwrap_or_default();
            let fields = [&track.title, &track.artist, &track.album, genre];
            Some((rank(query, &folded, &fields)?, track))
        })
        .collect();
    drop(album_genres);
    matching_tracks.sort_by(|(a, _), (b, _)| a.cmp(b));

    let mut matching_albums: Vec<(Rank, Album)> = albums
        .into_iter()
        .filter_map(|album| {
            let fields = [album.title.as_str(), &album.artist, &album.genre];
            Some((rank(query, &folded, &fields)?, album))
        })
        .collect();
    matching_albums.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut seen_albums = HashSet::new();

    (
        matching_tracks
            .into_iter()
            .map(|(_, track)| track)
            .take(100)
            .collect(),
        matching_albums
            .into_iter()
            .map(|(_, album)| album)
            .filter(|album| {
                seen_albums.insert(fold_fields([album.title.trim(), album.artist.trim()]))
            })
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
    fn album_dedup_preserves_same_title_from_different_artists() {
        let make = |id: &str, title: &str, artist: &str| Album {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            genre: String::new(),
            year: 0,
            cover_path: None,
            manual_cover: false,
            artist_id: None,
            artist_key: None,
        };
        let albums = vec![
            make("1", "Greatest Hits", "Queen"),
            make("2", "Greatest Hits", "ABBA"),
            make("3", "Greatest Hits", "Queen"),
        ];
        let (_, matched) = filter("greatest hits", Vec::new(), albums);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].artist, "Queen");
        assert_eq!(matched[1].artist, "ABBA");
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
    fn a_title_that_is_the_query_comes_before_titles_that_contain_it() {
        let mut library: Vec<Track> = (0..150)
            .map(|n| track(&format!("Long Song 1{n}"), "Long Runner", "A"))
            .collect();
        library.push(track("Song 1", "Test Artist", "B"));
        library.push(track("Çocuk", "Someone", "C"));
        library.push(track("Çocuklar", "Someone", "C"));
        assert_eq!(titles("song 1", &library)[0], "Song 1");
        assert_eq!(titles("cocuk", &library), ["Çocuk", "Çocuklar"]);
    }

    #[test]
    fn rows_holding_the_query_as_typed_are_never_crowded_out() {
        let mut library: Vec<Track> = (0..150)
            .map(|n| track(&format!("Night {n}"), "Coral", "A"))
            .collect();
        library.push(track("Coral Night", "Someone", "B"));
        library.push(track("ong ay", "?!", "B"));
        assert_eq!(titles("coral night", &library)[0], "Coral Night");
        assert_eq!(titles("ng a", &library), ["ong ay"]);
        assert_eq!(titles("?!", &library), ["ong ay"]);
    }
}
