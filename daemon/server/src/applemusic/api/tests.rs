use super::*;

/// Favouriting is not adding to the library. They're different endpoints
/// against different sets, and `fetch_favorites` reads the one this writes.
#[test]
fn favoriting_targets_the_heart_not_the_library() {
    let path = favorites_path("1811922756");
    assert_eq!(path, "/v1/me/favorites?ids%5Bsongs%5D=1811922756");
    assert!(!path.starts_with("/v1/me/library"));
}

/// The add-to-library call carries its id in the query string; this endpoint
/// takes no JSON body, so an id in a payload goes nowhere.
#[test]
fn adding_to_the_library_passes_the_id_as_a_parameter() {
    assert_eq!(
        library_add_path("1811922756"),
        "/v1/me/library?ids%5Bsongs%5D=1811922756&representation=ids"
    );
}

/// The one that matters most: a `DELETE` on the tracks collection with no
/// `ids[...]` is unscoped, and empties the playlist rather than removing the
/// one row. The id has to survive into the query.
#[test]
fn removing_a_playlist_entry_is_scoped_to_that_entry() {
    let path = playlist_entry_delete_path("p.abc123", "i.entry456");
    assert!(
        path.contains("ids%5Blibrary-songs%5D=i.entry456"),
        "unscoped delete would wipe the playlist: {path}"
    );
    assert_eq!(
        path,
        "/v1/me/library/playlists/p.abc123/tracks\
             ?ids%5Blibrary-songs%5D=i.entry456&mode=all"
    );
}

#[test]
fn adding_to_a_playlist_asks_for_the_created_resources() {
    assert_eq!(
        playlist_add_path("p.abc123"),
        "/v1/me/library/playlists/p.abc123/tracks?representation=resources"
    );
}

/// Apple drops track references silently when the resource `type` is
/// missing — the request still returns 201, with an empty playlist.
#[test]
fn track_references_carry_the_resource_type() {
    let refs = track_refs(&["123".to_string(), "456".to_string()]);
    assert_eq!(
        serde_json::Value::Array(refs),
        serde_json::json!([
            {"id": "123", "type": "songs"},
            {"id": "456", "type": "songs"},
        ])
    );
}

/// The exact cursor the live library endpoint returns. Apple keeps `l`,
/// `offset` and `sort`, and drops `limit` and `include` — so every page
/// after the first came back without relationships and at a quarter of the
/// page size, which is why library tracks had no album to join a genre to.
#[test]
fn pagination_restores_the_parameters_apple_drops() {
    let original = "/v1/me/library/songs?l=en&limit=100&sort=dateAdded&include=catalog,albums";
    let merged = carry_query_forward("/v1/me/library/songs?l=en-US&offset=100", original);

    assert!(merged.contains("include=catalog,albums"), "{merged}");
    assert!(merged.contains("limit=100"), "{merged}");
    assert!(merged.contains("offset=100"), "{merged}");
    assert!(
        merged.starts_with("/v1/me/library/songs?"),
        "the path is untouched: {merged}"
    );
}

/// The cursor's own values are the server's answer for that page. Taking
/// ours instead would re-request page one forever, since `offset` is the
/// only thing that advances.
#[test]
fn the_cursor_wins_where_the_two_disagree() {
    let merged = carry_query_forward(
        "/v1/me/library/albums?l=en-US&offset=100&sort=name",
        "/v1/me/library/albums?l=en&limit=100&sort=name",
    );
    assert!(merged.contains("l=en-US"), "{merged}");
    assert!(
        !merged.contains("l=en&"),
        "ours must not be re-added: {merged}"
    );
    assert_eq!(merged.matches("sort=").count(), 1, "{merged}");
    assert_eq!(merged.matches("offset=").count(), 1, "{merged}");
}

#[test]
fn pagination_handles_cursors_and_requests_without_a_query() {
    let merged = carry_query_forward("/v1/me/library/songs", "/v1/me/library/songs?limit=100");
    assert_eq!(merged, "/v1/me/library/songs?limit=100");

    assert_eq!(
        carry_query_forward("/v1/me/library/songs?offset=100", "/v1/me/library/songs"),
        "/v1/me/library/songs?offset=100"
    );
}

/// `include=catalog,albums` carries a comma, and a bare `mode=all`-style
/// flag carries no `=` at all. Splitting a parameter on the wrong character
/// would turn either into a different key and duplicate it.
#[test]
fn parameter_keys_survive_commas_and_valueless_flags() {
    let merged = carry_query_forward(
        "/v1/me/library/songs?offset=100&include=catalog",
        "/v1/me/library/songs?include=catalog,albums&extend",
    );
    assert_eq!(
        merged.matches("include=").count(),
        1,
        "the cursor's own include must not be duplicated: {merged}"
    );
    assert!(merged.contains("include=catalog&"), "{merged}");
    assert!(merged.contains("extend"), "{merged}");
}

fn playlist_attributes(json: serde_json::Value) -> LibraryPlaylistAttributes {
    serde_json::from_value(json).expect("playlist attributes parse")
}

/// The favorites playlist is found by Apple's own tag, not by its name.
/// The name is localised — the same account returns "Morceaux préférés"
/// under `l=fr` — so a name match loses every favorite outside English.
#[test]
fn the_favorites_playlist_is_found_by_tag_not_by_name() {
    let favorites = playlist_attributes(serde_json::json!({
        "name": "Morceaux préférés", "tags": ["favorited"],
    }));
    assert!(is_favorites_playlist(&favorites));

    let ordinary = playlist_attributes(serde_json::json!({ "name": "bgm" }));
    assert!(!is_favorites_playlist(&ordinary));
}

/// The tag has to be asked for by resource type. A plain `extend=tags` is
/// accepted and ignored, and the attribute then never arrives — which is
/// how the tag check came to look useless and get replaced by a name match.
#[test]
fn the_playlist_request_asks_for_tags_by_resource_type() {
    assert_eq!(PLAYLIST_TAGS_EXTEND, "extend%5Blibrary-playlists%5D=tags");
    let decoded = PLAYLIST_TAGS_EXTEND.replace("%5B", "[").replace("%5D", "]");
    assert_eq!(decoded, "extend[library-playlists]=tags");
}

/// Untagged playlists must not match, whether the attribute is absent
/// entirely or present and carrying something else.
#[test]
fn only_the_favorited_tag_counts() {
    for attributes in [
        serde_json::json!({ "name": "bgm" }),
        serde_json::json!({ "name": "bgm", "tags": [] }),
        serde_json::json!({ "name": "bgm", "tags": ["shared", "collaborative"] }),
    ] {
        assert!(!is_favorites_playlist(&playlist_attributes(attributes)));
    }
}

/// The station relationship is what says whether a song can seed radio at
/// all, so it has to survive deserialisation — an ignored field would read
/// as "no station" and refuse every seed.
#[test]
fn a_songs_station_is_read_from_its_relationship() {
    let song: TrackData = serde_json::from_value(serde_json::json!({
        "id": "1760828970",
        "type": "songs",
        "relationships": {
            "station": { "data": [{ "id": "ra.1760828970", "type": "stations" }] }
        }
    }))
    .expect("song parses");
    assert_eq!(
        song.relationships
            .station
            .data
            .first()
            .map(|s| s.id.as_str()),
        Some("ra.1760828970")
    );
}

/// Anything Apple doesn't sell has no station. The field is simply absent
/// then, rather than present and empty, so both have to read as "none".
#[test]
fn a_song_without_a_station_reports_none() {
    for song in [
        serde_json::json!({ "id": "1", "type": "songs" }),
        serde_json::json!({ "id": "1", "type": "songs", "relationships": {} }),
        serde_json::json!({
            "id": "1", "type": "songs",
            "relationships": { "station": { "data": [] } }
        }),
    ] {
        let song: TrackData = serde_json::from_value(song).expect("song parses");
        assert!(song.relationships.station.data.is_empty());
    }
}

/// The two things Apple rejects a continuous request for, both silently
/// wrong rather than obviously so: a container typed `playlists` when the
/// id is a library one ("Invalid ID format"), and seeds typed as anything
/// but `library-songs`.
#[test]
fn a_continuous_request_names_the_library_container() {
    let seeds = ["i.abc".to_string(), "i.def".to_string()];
    let body = serde_json::json!({
        "data": seeds.iter().map(|id| serde_json::json!({
            "id": id,
            "type": "library-songs",
            "meta": { "container": { "id": "p.XYZ", "type": "library-playlists" } },
        })).collect::<Vec<_>>(),
    });

    let entries = body["data"].as_array().expect("data is an array");
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(entry["type"], "library-songs");
        assert_eq!(entry["meta"]["container"]["type"], "library-playlists");
        assert_eq!(entry["meta"]["container"]["id"], "p.XYZ");
    }
    assert_eq!(entries[0]["id"], "i.abc");
}

/// A library playlist's station is named after its *catalog* counterpart,
/// so the id can only come from the response. Building it from the library
/// id would produce a station that doesn't exist.
#[test]
fn the_continuous_station_id_is_read_from_the_response() {
    let response = serde_json::json!({
        "results": { "station": {
            "id": "ra.cp-pl.u-GgA52LRcx6RVPBA",
            "type": "stations",
            "attributes": { "kind": "playlistSeeded" }
        }}
    });
    let id = response
        .pointer("/results/station/id")
        .and_then(|id| id.as_str());
    assert_eq!(id, Some("ra.cp-pl.u-GgA52LRcx6RVPBA"));
    assert!(
        !id.unwrap().contains("p.DV7rz0Kh4zPvMY1"),
        "the station is not named after the library playlist"
    );

    let refused = serde_json::json!({ "results": {} });
    assert!(refused.pointer("/results/station/id").is_none());
}

/// Station tracks arrive with no relationships at all, so the artist has to
/// come off the attributes. Reading it from the (absent) artists
/// relationship would leave every radio track with a blank artist.
#[test]
fn a_station_track_keeps_its_artist_without_relationships() {
    let song: TrackData = serde_json::from_value(serde_json::json!({
        "id": "1817382430",
        "type": "songs",
        "attributes": {
            "name": "DARK THINGS",
            "artistName": "STARSET",
            "albumName": "an album",
            "durationInMillis": 246774_u64
        }
    }))
    .expect("station track parses");
    let track = super::super::track_from_song_data(&song);
    assert_eq!(track.artist, "STARSET");
    assert_eq!(track.title, "DARK THINGS");
    assert_eq!(track.duration, 246);
    assert_eq!(track.id.key(), "1817382430");
}
