use super::*;
use crate::ArtistRow;

async fn mem_pool() -> SqlitePool {
    let options = "sqlite::memory:"
        .parse::<sqlx::sqlite::SqliteConnectOptions>()
        .unwrap()
        .collation(
            super::super::collation::NAME,
            super::super::collation::compare,
        );
    let pool = SqlitePool::connect_with(options).await.unwrap();
    crate::backend::migrations::run_migrations(&pool, None)
        .await
        .unwrap();
    pool
}

fn track(key: &str, artist: &str, credits: &[&str], album_id: &str) -> Track {
    Track {
        id: reader::TrackId::Local(std::path::PathBuf::from(key)),
        cover: None,
        album_id: album_id.to_string(),
        title: key.to_string(),
        artist: artist.to_string(),
        album: "Album".into(),
        duration: 60,
        khz: 44,
        bitrate: 320,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists: credits.iter().map(|name| name.to_string()).collect(),
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits: Vec::new(),
        explicit: false,
        plays: None,
    }
}

fn linked_track(key: &str, artist: &str, credits: &[(&str, Option<&str>)]) -> Track {
    let names: Vec<&str> = credits.iter().map(|(name, _)| *name).collect();
    Track {
        credits: credits
            .iter()
            .map(|(name, id)| match id {
                Some(id) => reader::ArtistCredit::linked(*name, *id),
                None => reader::ArtistCredit::unlinked(*name),
            })
            .collect(),
        ..track(key, artist, &names, "al-1")
    }
}

fn album(id: &str, artist: &str, cover: Option<&str>) -> Album {
    Album {
        id: id.to_string(),
        title: "Album".into(),
        artist: artist.to_string(),
        genre: String::new(),
        year: 0,
        cover_path: cover.map(std::path::PathBuf::from),
        manual_cover: false,
        artist_id: None,
        artist_key: None,
    }
}

async fn seeded() -> (SqlitePool, Source) {
    let pool = mem_pool().await;
    let source = Source::default();
    // One collaboration: the artist column carries the joined credit, the credits its two names.
    let tracks = [
        track("/a.flac", "Ada feat. Boris", &["Ada", "Boris"], "al-1"),
        track("/b.flac", "Ada", &["Ada"], "al-1"),
        track("/c.flac", "Cyd", &["Cyd"], "al-2"),
    ];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();
    let albums = [
        album("al-1", "Ada", Some("/covers/one.jpg")),
        album("al-2", "Various Artists", Some("/covers/two.jpg")),
    ];
    super::super::writes::upsert_albums(&pool, &source, &albums)
        .await
        .unwrap();
    (pool, source)
}

fn named<'a>(listed: &'a [ArtistRow], name: &str) -> &'a ArtistRow {
    listed
        .iter()
        .find(|artist| artist.name == name)
        .unwrap_or_else(|| panic!("{name} missing from {listed:?}"))
}

fn keys(tracks: Vec<Track>) -> Vec<String> {
    let mut keys: Vec<String> = tracks.iter().map(|t| t.id.key().into_owned()).collect();
    keys.sort();
    keys
}

/// Every credit `artist_tracks` answers for is listed, or a tile the UI draws has no row for its picture.
#[tokio::test]
async fn every_credit_is_listed_not_just_the_artist_column() {
    let (pool, source) = seeded().await;

    let listed = artists(&pool, &source).await.unwrap();

    for expected in ["Ada", "Boris", "Cyd", "Various Artists"] {
        named(&listed, expected);
    }
}

#[tokio::test]
async fn a_credited_artist_counts_the_tracks_they_are_on() {
    let (pool, source) = seeded().await;

    let listed = artists(&pool, &source).await.unwrap();

    assert_eq!(named(&listed, "Boris").tracks, 1, "one collaboration");
    assert_eq!(named(&listed, "Ada").tracks, 2, "both album tracks");
}

#[tokio::test]
async fn a_credited_artist_carries_the_id_its_source_issued() {
    let pool = mem_pool().await;
    let source = Source::default();
    let tracks = [
        linked_track(
            "/a.flac",
            "Ada feat. Boris",
            &[("Ada", Some("UC-ada")), ("Boris", None)],
        ),
        linked_track("/b.flac", "Ada", &[("Ada", Some("UC-ada"))]),
    ];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();

    let listed = artists(&pool, &source).await.unwrap();

    assert_eq!(named(&listed, "Ada").source_id.as_deref(), Some("UC-ada"));
    assert_eq!(named(&listed, "Boris").source_id, None);
    assert_eq!(
        named(&listed, "Ada").key,
        "UC-ada",
        "a linked artist is keyed by its source's id"
    );
}

/// SQLite's `LOWER` folds ASCII only, yet two spellings of one unlinked name are one artist in any script.
#[tokio::test]
async fn an_unlinked_name_folds_beyond_ascii() {
    let pool = mem_pool().await;
    let source = Source::default();
    let tracks = [
        track("/a.flac", "ЛСП", &["ЛСП"], "al-1"),
        track("/b.flac", "Émilie", &["Émilie"], "al-1"),
        track("/c.flac", "émilie", &["émilie"], "al-1"),
    ];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();

    let listed = artists(&pool, &source).await.unwrap();

    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(
        named(&listed, "Émilie").tracks,
        2,
        "the first spelling names it"
    );
}

#[tokio::test]
async fn tracks_stored_without_credits_list_by_name_with_no_ids() {
    let (pool, source) = seeded().await;

    let listed = artists(&pool, &source).await.unwrap();

    assert!(listed.iter().all(|artist| artist.source_id.is_none()));
    assert_eq!(named(&listed, "Ada").tracks, 2);
}

async fn homonyms() -> (SqlitePool, Source) {
    let pool = mem_pool().await;
    let source = Source::Server("srv".into());
    // All four share a track-derived album, whose guessed artist must credit none of them.
    let tracks = [
        linked_track("a", "Ada", &[("Ada", Some("ar-1"))]),
        linked_track("b", "ADA", &[("ADA", Some("ar-1"))]),
        linked_track("c", "Ada", &[("Ada", Some("ar-2"))]),
        linked_track("d", "Ada", &[("Ada", None)]),
        track("e", "Ада", &["Ада"], "al-9"),
    ];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();
    (pool, source)
}

async fn unlinked(pool: &SqlitePool, source: &Source, name: &str) -> String {
    let listed = artists(pool, source).await.unwrap();
    listed
        .iter()
        .find(|artist| artist.source_id.is_none() && artist.name == name)
        .unwrap_or_else(|| panic!("no unlinked {name} in {listed:?}"))
        .key
        .clone()
}

#[tokio::test]
async fn two_ids_behind_one_name_are_two_artists_and_an_unlinked_one_a_third() {
    let (pool, source) = homonyms().await;

    let listed: Vec<(Option<String>, u32)> = artists(&pool, &source)
        .await
        .unwrap()
        .into_iter()
        .filter(|artist| artist.name.eq_ignore_ascii_case("ada"))
        .map(|artist| (artist.source_id, artist.tracks))
        .collect();

    let mut listed = listed;
    listed.sort();
    assert_eq!(
        listed,
        vec![
            (None, 1),
            (Some("ar-1".into()), 2),
            (Some("ar-2".into()), 1)
        ]
    );
}

#[tokio::test]
async fn a_linked_artist_is_named_as_its_source_last_named_it() {
    let (pool, source) = homonyms().await;

    let listed = artists(&pool, &source).await.unwrap();

    let ar1 = listed
        .iter()
        .find(|artist| artist.source_id.as_deref() == Some("ar-1"))
        .unwrap();
    assert_eq!(ar1.name, "ADA");
}

#[tokio::test]
async fn an_artist_opens_only_the_tracks_filed_under_it() {
    let (pool, source) = homonyms().await;
    let found =
        async |artist: &str| keys(artist_tracks(&pool, &source, artist, None).await.unwrap());

    assert_eq!(found("ar-1").await, ["a", "b"]);
    assert_eq!(found("ar-2").await, ["c"]);
    assert_eq!(
        found(&unlinked(&pool, &source, "Ada").await).await,
        ["d"],
        "a name never reaches a linked credit"
    );
    assert_eq!(found(&unlinked(&pool, &source, "Ада").await).await, ["e"]);
}

#[tokio::test]
async fn one_artist_is_named_and_counted_as_the_listing_does() {
    let (pool, source) = homonyms().await;

    let linked = artist(&pool, &source, "ar-1").await.unwrap().expect("ar-1");
    assert_eq!((linked.name.as_str(), linked.tracks), ("ADA", 2));
    let other = Source::Server("elsewhere".into());
    assert_eq!(
        artist(&pool, &other, "ar-1").await.unwrap(),
        None,
        "another source's row"
    );
    assert_eq!(artist(&pool, &source, "ar-9").await.unwrap(), None);
}

#[tokio::test]
async fn an_unlinked_joined_credit_is_its_own_listed_artist() {
    let pool = mem_pool().await;
    let source = Source::Server("srv".into());
    let tracks = [
        track("a", "COOL&CREATE", &["COOL&CREATE"], "al-1"),
        track(
            "b",
            "COOL&CREATE, beatMARIO",
            &["COOL&CREATE, beatMARIO"],
            "al-2",
        ),
        track("c", "Tyler, The Creator", &["Tyler, The Creator"], "al-3"),
    ];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();

    let names: Vec<String> = artists(&pool, &source)
        .await
        .unwrap()
        .into_iter()
        .map(|artist| artist.name)
        .collect();

    assert_eq!(
        names,
        [
            "COOL&CREATE",
            "COOL&CREATE, beatMARIO",
            "Tyler, The Creator"
        ]
    );
}

#[tokio::test]
async fn a_blank_id_is_stored_as_none() {
    let pool = mem_pool().await;
    let source = Source::Server("srv".into());
    let tracks = [linked_track("a", "Ada", &[("Ada", Some("  "))])];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();

    let listed = artists(&pool, &source).await.unwrap();

    assert_eq!(listed[0].source_id, None);
}

#[tokio::test]
async fn an_artists_albums_follow_the_same_identity() {
    let pool = mem_pool().await;
    let source = Source::Server("srv".into());
    let billed = |id: &str, artist_id: Option<&str>| Album {
        artist_id: artist_id.map(Into::into),
        artist_key: artist_id.map(Into::into),
        ..album(id, "Ada", None)
    };
    let albums = [
        billed("x", Some("ar-1")),
        billed("y", Some("ar-2")),
        billed("z", None),
    ];
    super::super::writes::upsert_albums(&pool, &source, &albums)
        .await
        .unwrap();

    let found = async |artist: &str| {
        let query = crate::AlbumQuery {
            source: source.clone(),
            artist_key: Some(artist.to_string()),
            ..Default::default()
        };
        let all = crate::Page {
            offset: 0,
            limit: u32::MAX,
        };
        let albums = albums_page(&pool, &query, all).await.unwrap().rows;
        albums.into_iter().map(|a| a.id).collect::<Vec<_>>()
    };

    assert_eq!(found("ar-1").await, ["x"]);
    assert_eq!(
        found(&unlinked_row(&pool, &source, "Ada").await).await,
        ["z"]
    );
    let x = album_by_id(&pool, &source, "x").await;
    assert_eq!(x.artist_id.as_deref(), Some("ar-1"));
    assert_eq!(x.artist_key.as_deref(), Some("ar-1"));
}

async fn unlinked_row(pool: &SqlitePool, source: &Source, name: &str) -> String {
    sqlx::query_scalar(
        "SELECT key FROM artists WHERE source = ?1 AND name = ?2 AND source_artist_id IS NULL",
    )
    .bind(source.as_str())
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn album_by_id(pool: &SqlitePool, source: &Source, id: &str) -> Album {
    super::album(pool, source, id).await.unwrap().unwrap()
}

/// The listing's fallback and the single fetch's must agree, since a ref is versioned on the picture it names.
async fn fallbacks(pool: &SqlitePool, source: &Source, names: &[&str]) -> Vec<CoverRef> {
    let listed = artists(pool, source).await.unwrap();
    let covers = artist_fallback_covers(pool, source, None).await.unwrap();
    let mut found = Vec::new();
    for name in names {
        let key = &named(&listed, name).key;
        let one = artist_fallback_covers(pool, source, Some(key))
            .await
            .unwrap()
            .remove(key);
        assert_eq!(one.as_ref(), covers.get(key), "{name} alone");
        found.push(covers.get(key).cloned().unwrap_or(CoverRef::None));
    }
    found
}

fn local(path: &str) -> CoverRef {
    CoverRef::Local(path.into())
}

#[tokio::test]
async fn an_artist_with_no_album_falls_back_to_its_first_tracks_cover() {
    let (pool, source) = seeded().await;

    let covers = fallbacks(&pool, &source, &["Ada", "Various Artists", "Boris", "Cyd"]).await;

    assert_eq!(
        covers,
        [
            local("/covers/one.jpg"),
            local("/covers/two.jpg"),
            // Boris has no album of his own, so his one track speaks for him.
            local("/covers/one.jpg"),
            local("/covers/two.jpg"),
        ]
    );
}

#[tokio::test]
async fn an_unlinked_artist_shows_its_earliest_album_over_any_track() {
    let pool = mem_pool().await;
    let source = Source::default();
    let covered = |key: &str, credit: &str, album: &str, cover: &str| Track {
        cover: Some(cover.into()),
        ..track(key, credit, &[credit], album)
    };
    let tracks = [
        covered("/n1.flac", "Natural", "al-late", "/covers/n1.jpg"),
        covered("/n2.flac", "Natural", "al-early", "/covers/n2.jpg"),
        covered("/s.flac", "Solo", "al-loose", "/covers/solo.jpg"),
    ];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();
    let dated = |id: &str, year: u16, cover: Option<&str>| Album {
        year,
        ..album(id, "Natural", cover)
    };
    let albums = [
        dated("al-late", 2020, Some("/covers/late.jpg")),
        dated("al-early", 2010, Some("/covers/early.jpg")),
        Album {
            artist: "Solo".into(),
            ..dated("al-loose", 2000, None)
        },
    ];
    super::super::writes::upsert_albums(&pool, &source, &albums)
        .await
        .unwrap();

    let covers = fallbacks(&pool, &source, &["Natural", "Solo"]).await;

    assert_eq!(
        covers,
        [local("/covers/early.jpg"), local("/covers/solo.jpg")]
    );
}

#[tokio::test]
async fn a_track_reads_back_with_its_credits_in_billing_order() {
    let pool = mem_pool().await;
    let source = Source::Server("srv".into());
    let tracks = [linked_track(
        "a",
        "Ada feat. Boris",
        &[("Ada", Some("ar-1")), ("Boris", None)],
    )];
    super::super::writes::upsert_tracks(&pool, &source, &tracks)
        .await
        .unwrap();

    let read = tracks_by_keys(&pool, &source, &["a".into()]).await.unwrap();

    let credits: Vec<(&str, Option<&str>, bool)> = read[0]
        .credits
        .iter()
        .map(|c| (c.name.as_str(), c.id.as_deref(), c.key.is_some()))
        .collect();
    assert_eq!(
        credits,
        [("Ada", Some("ar-1"), true), ("Boris", None, true)]
    );
    assert_eq!(read[0].artists, ["Ada", "Boris"]);
    assert!(
        read[0]
            .credits
            .iter()
            .all(|c| c.source.as_ref() == Some(&source))
    );
}

/// An id is its issuer's alone, so a credit another source listed is filed here by name.
#[tokio::test]
async fn an_id_another_source_listed_is_filed_unlinked() {
    let pool = mem_pool().await;
    let source = Source::Server("srv".into());
    let mut foreign = linked_track("a", "Ada", &[("Ada", Some("ar-1"))]);
    foreign.credits[0].source = Some(Source::Server("elsewhere".into()));
    super::super::writes::upsert_tracks(&pool, &source, &[foreign])
        .await
        .unwrap();

    let listed = artists(&pool, &source).await.unwrap();

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].source_id, None);
    assert_eq!(artist(&pool, &source, "ar-1").await.unwrap(), None);
}

fn ids(albums: Vec<Album>) -> Vec<String> {
    albums.into_iter().map(|album| album.id).collect()
}

#[tokio::test]
async fn an_album_is_unplayed_until_a_track_of_it_is_counted_or_recent() {
    let (pool, source) = seeded().await;
    super::super::writes::upsert_albums(&pool, &source, &[album("al-empty", "Nobody", None)])
        .await
        .unwrap();
    assert_eq!(
        ids(unplayed_albums(&pool, &source).await.unwrap()),
        ["al-1", "al-2"],
        "an album with no tracks is not one to offer"
    );

    super::super::cfg_store::bump_listen_count(&pool, &source, "/b.flac")
        .await
        .unwrap();
    assert_eq!(
        ids(unplayed_albums(&pool, &source).await.unwrap()),
        ["al-2"]
    );

    super::super::cfg_store::push_recent(&pool, &source, "/c.flac")
        .await
        .unwrap();
    assert!(unplayed_albums(&pool, &source).await.unwrap().is_empty());

    let elsewhere = Source::Server("srv".into());
    super::super::cfg_store::bump_listen_count(&pool, &elsewhere, "/a.flac")
        .await
        .unwrap();
    assert!(unplayed_albums(&pool, &elsewhere).await.unwrap().is_empty());
}

#[tokio::test]
async fn listening_ranks_what_this_source_played() {
    let (pool, source) = seeded().await;
    for key in ["/b.flac", "/b.flac", "/c.flac"] {
        super::super::cfg_store::bump_listen_count(&pool, &source, key)
            .await
            .unwrap();
    }
    let elsewhere = Source::Server("srv".into());
    super::super::cfg_store::bump_listen_count(&pool, &elsewhere, "/a.flac")
        .await
        .unwrap();

    let rows = super::super::cfg_store::listening(&pool, &source, None)
        .await
        .unwrap();
    assert_eq!(rows.plays, 3);
    assert_eq!(rows.tracks[0].key, "/b.flac");
    assert_eq!(rows.tracks[0].plays, 2);
    assert_eq!(rows.artists[0].name, "Ada");
    assert_eq!(rows.artists[0].plays, 2);
    assert_eq!(rows.days.iter().map(|day| day.plays).sum::<u32>(), 3);

    let later = super::super::cfg_store::listening(&pool, &source, Some(i64::MAX))
        .await
        .unwrap();
    assert_eq!(later.plays, 0);
}

#[tokio::test]
async fn a_play_is_counted_and_stamped_per_source_most_played_first() {
    let pool = mem_pool().await;
    let source = Source::default();
    let other = Source::Server("srv".into());
    let bump = |source: &Source, key: &'static str| {
        let pool = pool.clone();
        let source = source.clone();
        async move {
            super::super::cfg_store::bump_listen_count(&pool, &source, key)
                .await
                .unwrap()
        }
    };
    let before: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&pool)
        .await
        .unwrap();
    bump(&source, "/b.flac").await;
    bump(&source, "/a.flac").await;
    bump(&source, "/a.flac").await;
    bump(&other, "/a.flac").await;

    let history = super::super::cfg_store::play_history(&pool, &source)
        .await
        .unwrap();

    let counted: Vec<(&str, u64)> = history
        .iter()
        .map(|record| (record.track_key.as_str(), record.count))
        .collect();
    assert_eq!(counted, [("/a.flac", 2), ("/b.flac", 1)]);
    assert!(
        history
            .iter()
            .all(|record| record.last_played_at.is_some_and(|at| at >= before))
    );
}

#[tokio::test]
async fn favorites_list_newest_like_first() {
    let (pool, source) = seeded().await;
    sqlx::query(
        "INSERT INTO favorites (server_id, ref, rank) \
             VALUES (?1, '/a.flac', 0), (?1, '/b.flac', 1), (?1, '/c.flac', -1)",
    )
    .bind(source.as_str())
    .execute(&pool)
    .await
    .unwrap();
    let filter = TrackFilter {
        source: source.clone(),
        favorite: Some(true),
        sort: TrackSort::Liked,
        ..TrackFilter::default()
    };

    let listed = tracks_page(
        &pool,
        &filter,
        Page {
            offset: 0,
            limit: 10,
        },
    )
    .await
    .unwrap();

    let order: Vec<String> = listed.iter().map(|t| t.id.key().into_owned()).collect();
    assert_eq!(order, ["/c.flac", "/a.flac", "/b.flac"]);
}

#[tokio::test]
async fn a_favorite_carries_when_it_was_liked_and_a_pending_unlike_drops_it() {
    let pool = mem_pool().await;
    let before: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO favorites (server_id, ref, dirty, created_at) \
             VALUES ('local', '/kept.flac', 0, 100), ('local', '/gone.flac', 0, 100)",
    )
    .execute(&pool)
    .await
    .unwrap();
    super::super::writes::set_favorite(&pool, "local", "/new.flac", true)
        .await
        .unwrap();
    super::super::writes::set_favorite(&pool, "local", "/gone.flac", false)
        .await
        .unwrap();

    let liked = favorites_liked_at(&pool, "local").await.unwrap();

    assert_eq!(liked.len(), 2);
    assert!(liked.contains(&("/kept.flac".to_string(), 100)));
    assert!(
        liked
            .iter()
            .any(|(key, at)| key == "/new.flac" && *at >= before)
    );
}
