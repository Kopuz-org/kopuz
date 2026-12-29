//! In-memory Unicode-aware search for corpus-backed media sources.

use std::collections::{HashMap, HashSet};

use reader::{Album, Track};

fn fold_fields<'a>(fields: impl IntoIterator<Item = &'a str>) -> String {
    let fields = fields.into_iter();
    let mut folded = String::with_capacity(fields.size_hint().0 * 16);
    for field in fields {
        folded.extend(field.chars().flat_map(char::to_lowercase));
        folded.push('\0');
    }
    folded
}

/// Filter a lowercased query against tracks and albums from one source.
pub(super) fn filter(
    query: &str,
    tracks: Vec<Track>,
    albums: Vec<Album>,
) -> (Vec<Track>, Vec<Album>) {
    let album_genres: HashMap<&str, &str> = albums
        .iter()
        .map(|album| (album.id.as_str(), album.genre.as_str()))
        .collect();
    let matching_tracks = tracks
        .into_iter()
        .filter(|track| {
            let genre = album_genres
                .get(track.album_id.as_str())
                .copied()
                .unwrap_or_default();
            fold_fields([
                track.title.as_str(),
                track.artist.as_str(),
                track.album.as_str(),
                genre,
            ])
            .contains(query)
        })
        .take(100)
        .collect();
    drop(album_genres);

    let mut seen_albums = HashSet::new();
    let matching_albums = albums
        .into_iter()
        .filter(|album| {
            fold_fields([
                album.title.as_str(),
                album.artist.as_str(),
                album.genre.as_str(),
            ])
            .contains(query)
                && seen_albums.insert(fold_fields([album.title.trim(), album.artist.trim()]))
        })
        .take(30)
        .collect();

    (matching_tracks, matching_albums)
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
}
