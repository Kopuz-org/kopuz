use super::*;

#[cfg(unix)]
#[tokio::test]
async fn a_symlinked_alias_yields_the_real_path_and_a_cycle_ends() {
    let root = std::env::temp_dir().join(format!("kopuz-alias-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let album = root.join("Artist").join("Album");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::write(album.join("song.flac"), b"").unwrap();
    std::fs::write(root.join("Artist").join("artist.jpg"), b"").unwrap();
    std::os::unix::fs::symlink(&album, root.join("Alias")).unwrap();
    std::os::unix::fs::symlink(&root, album.join("loop")).unwrap();

    let (audio, images) = collect_audio_files(&root).await;
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(audio, vec![album.join("song.flac")]);
    assert_eq!(images.len(), 1);
}
use crate::models::{Album, Track, TrackId};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;

fn track(path: &str, album_id: &str, title: &str) -> Track {
    Track {
        id: TrackId::Local(path.into()),
        cover: None,
        album_id: album_id.to_string(),
        title: title.to_string(),
        artist: "Artist".to_string(),
        artists: vec!["Artist".to_string()],
        credits: Vec::new(),
        album: "Album".to_string(),
        duration: 1,
        khz: 44_100,
        bitrate: 1_000,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

fn album(id: &str) -> Album {
    Album {
        id: id.to_string(),
        title: "Album".to_string(),
        artist: "Artist".to_string(),
        genre: "Unknown".to_string(),
        year: 0,
        cover_path: None,
        manual_cover: false,
        artist_id: None,
        artist_key: None,
    }
}

#[test]
fn merge_is_indexed_and_keeps_existing_album_state() {
    let manual_cover = PathBuf::from("/covers/manual.jpg");
    let mut existing_album = album("album-a");
    existing_album.title = "Old Album".to_string();
    existing_album.genre = "Old Genre".to_string();
    existing_album.cover_path = Some(manual_cover.clone());
    existing_album.manual_cover = true;
    let mut library = Library {
        tracks: vec![track("/music/old.flac", "album-a", "Old")],
        albums: vec![existing_album],
        ..Default::default()
    };

    merge_scanned_tracks(
        &mut library,
        vec![
            ScannedTrack {
                track: track("/music/old.flac", "album-a", "Updated"),
                album: {
                    let mut updated = album("album-a");
                    updated.title = "Updated Album".to_string();
                    updated.genre = "Updated Genre".to_string();
                    updated
                },
            },
            ScannedTrack {
                track: track("/music/new.flac", "album-b", "New"),
                album: album("album-b"),
            },
        ],
    );

    assert_eq!(library.tracks.len(), 2);
    assert_eq!(library.tracks[0].title, "Updated");
    assert_eq!(library.albums.len(), 2);
    assert_eq!(library.albums[0].title, "Updated Album");
    assert_eq!(library.albums[0].genre, "Updated Genre");
    assert_eq!(library.albums[0].cover_path, Some(manual_cover));
    assert!(library.albums[0].manual_cover);
}

#[test]
fn merge_carries_cover_state_from_matching_legacy_album() {
    let manual_cover = PathBuf::from("/covers/manual.jpg");
    let mut legacy_album = album("alb2_6_yaşar_divane");
    legacy_album.title = "Divane".to_string();
    legacy_album.artist = "Yaşar".to_string();
    legacy_album.cover_path = Some(manual_cover.clone());
    legacy_album.manual_cover = true;
    let mut scanned_album = album("alb3_6_yaşar_divane");
    scanned_album.title = "Divane".to_string();
    scanned_album.artist = "Yaşar".to_string();
    let mut library = Library {
        tracks: vec![track("/music/divane.flac", "alb2_6_yaşar_divane", "Divane")],
        albums: vec![legacy_album],
        ..Default::default()
    };

    merge_scanned_tracks(
        &mut library,
        vec![ScannedTrack {
            track: track("/music/divane.flac", "alb3_6_yaşar_divane", "Divane"),
            album: scanned_album,
        }],
    );

    assert_eq!(library.tracks[0].album_id, "alb3_6_yaşar_divane");
    assert_eq!(library.albums.len(), 2);
    assert_eq!(library.albums[1].cover_path, Some(manual_cover));
    assert!(library.albums[1].manual_cover);
}

/// A file as a scan files it: the id its own tags give, and an album row for that id.
fn scanned(
    library: &mut Library,
    path: &str,
    title: &str,
    album_artist: Option<&str>,
    artist: &str,
    number: u32,
) {
    let id = make_album_id(title, album_artist, Path::new(path));
    let mut track = track(path, &id, &format!("t{number}"));
    track.album = title.to_string();
    track.artist = artist.to_string();
    track.track_number = Some(number);
    if !library.albums.iter().any(|row| row.id == id) {
        let mut row = album(&id);
        row.title = title.to_string();
        row.artist = album_artist.unwrap_or(artist).to_string();
        row.cover_path = Some(PathBuf::from(format!("/covers/{artist}.jpg")));
        library.albums.push(row);
    }
    library.tracks.push(track);
}

fn album_of<'a>(library: &'a Library, path: &str) -> &'a Album {
    let id = &library
        .tracks
        .iter()
        .find(|track| track.id.local_path() == Some(Path::new(path)))
        .expect("track")
        .album_id;
    library
        .albums
        .iter()
        .find(|album| &album.id == id)
        .expect("album row")
}

#[test]
fn two_releases_of_one_album_in_two_folders_stay_apart() {
    let mut library = Library::default();
    for folder in ["original", "remaster"] {
        for number in 1..=2 {
            let path = format!("/music/{folder}/{number}.flac");
            scanned(
                &mut library,
                &path,
                "Divane",
                Some("Yaşar"),
                "Yaşar",
                number,
            );
        }
    }
    settle_local_albums(&mut library);

    let original = album_of(&library, "/music/original/1.flac").id.clone();
    let remaster = album_of(&library, "/music/remaster/1.flac").id.clone();
    assert_ne!(original, remaster);
    assert_eq!(album_of(&library, "/music/original/2.flac").id, original);
    assert_eq!(album_of(&library, "/music/remaster/2.flac").id, remaster);

    settle_local_albums(&mut library);
    assert_eq!(album_of(&library, "/music/original/1.flac").id, original);
}

#[test]
fn one_release_spread_over_two_folders_stays_one_album() {
    let mut library = Library::default();
    scanned(
        &mut library,
        "/music/a/1.flac",
        "Divane",
        Some("Yaşar"),
        "Yaşar",
        1,
    );
    scanned(
        &mut library,
        "/music/b/2.flac",
        "Divane",
        Some("Yaşar"),
        "Yaşar",
        2,
    );
    settle_local_albums(&mut library);

    assert_eq!(
        album_of(&library, "/music/a/1.flac").id,
        album_of(&library, "/music/b/2.flac").id
    );
}

#[test]
fn a_release_whose_twin_is_gone_joins_back_into_one_album() {
    let mut library = Library::default();
    for folder in ["original", "remaster"] {
        scanned(
            &mut library,
            &format!("/music/{folder}/1.flac"),
            "Divane",
            Some("Yaşar"),
            "Yaşar",
            1,
        );
    }
    settle_local_albums(&mut library);
    library
        .tracks
        .retain(|track| track.id.local_path() != Some(Path::new("/music/remaster/1.flac")));
    settle_local_albums(&mut library);

    assert_eq!(
        album_of(&library, "/music/original/1.flac").id,
        make_album_id("Divane", Some("Yaşar"), Path::new("/music/original/1.flac"))
    );
}

#[test]
fn same_titled_albums_flat_in_one_folder_split_by_artist() {
    let mut library = Library::default();
    for (artist, file) in [("Metallica", "m"), ("2Pac", "p"), ("Guns N' Roses", "g")] {
        for number in 1..=2 {
            let path = format!("/music/{file}{number}.mp3");
            scanned(&mut library, &path, "Greatest Hits", None, artist, number);
        }
    }
    settle_local_albums(&mut library);

    let metallica = album_of(&library, "/music/m1.mp3");
    let pac = album_of(&library, "/music/p1.mp3");
    assert_ne!(metallica.id, pac.id);
    assert_eq!(album_of(&library, "/music/m2.mp3").id, metallica.id);
    assert_eq!(
        (metallica.artist.as_str(), pac.artist.as_str()),
        ("Metallica", "2Pac")
    );
    assert_eq!(
        metallica.cover_path, None,
        "a split album finds its own cover"
    );
}

#[test]
fn an_untagged_compilation_stays_one_album_credited_to_various_artists() {
    let mut library = Library::default();
    scanned(&mut library, "/music/hits/1.mp3", "Hits", None, "Ana", 1);
    scanned(&mut library, "/music/hits/2.mp3", "Hits", None, "Bo", 2);
    settle_local_albums(&mut library);

    let first = album_of(&library, "/music/hits/1.mp3");
    assert_eq!(album_of(&library, "/music/hits/2.mp3").id, first.id);
    assert_eq!(first.artist, crate::VARIOUS_ARTISTS);
}

#[test]
fn untagged_files_join_the_tagged_release_beside_them() {
    let mut library = Library::default();
    scanned(
        &mut library,
        "/music/load/1.flac",
        "Load",
        Some("Metallica"),
        "Metallica",
        1,
    );
    scanned(
        &mut library,
        "/music/load/2.flac",
        "Load",
        None,
        "Metallica",
        2,
    );
    settle_local_albums(&mut library);

    assert_eq!(
        album_of(&library, "/music/load/2.flac").id,
        album_of(&library, "/music/load/1.flac").id
    );
}

#[test]
fn a_release_whose_files_disagree_on_the_album_artist_is_one_album() {
    let mut library = Library::default();
    scanned(
        &mut library,
        "/music/duets/1.flac",
        "Duets",
        Some("Ana"),
        "Ana",
        1,
    );
    scanned(
        &mut library,
        "/music/duets/2.flac",
        "Duets",
        Some("Ana feat. Bo"),
        "Ana feat. Bo",
        2,
    );
    scanned(
        &mut library,
        "/music/duets/3.flac",
        "Duets",
        Some("Ana"),
        "Ana",
        3,
    );
    settle_local_albums(&mut library);

    let first = album_of(&library, "/music/duets/1.flac");
    assert_eq!(album_of(&library, "/music/duets/2.flac").id, first.id);
    assert_eq!(album_of(&library, "/music/duets/3.flac").id, first.id);
    assert_eq!(first.artist, "Ana", "the credit most files share");
    assert_eq!(
        library
            .albums
            .iter()
            .filter(|row| row.title == "Duets")
            .count(),
        1,
        "the merged credit leaves no empty album behind"
    );
}

#[test]
fn a_release_with_no_majority_album_artist_is_credited_to_various_artists() {
    let mut library = Library::default();
    scanned(
        &mut library,
        "/music/mix/1.flac",
        "Mix",
        Some("Ana"),
        "Ana",
        1,
    );
    scanned(
        &mut library,
        "/music/mix/2.flac",
        "Mix",
        Some("Bo"),
        "Bo",
        2,
    );
    settle_local_albums(&mut library);

    let first = album_of(&library, "/music/mix/1.flac");
    assert_eq!(album_of(&library, "/music/mix/2.flac").id, first.id);
    assert_eq!(first.artist, crate::VARIOUS_ARTISTS);
}

#[test]
fn same_titled_releases_with_their_own_album_artists_stay_apart() {
    let mut library = Library::default();
    for (artist, file) in [("Metallica", "m"), ("2Pac", "p")] {
        for number in 1..=2 {
            let path = format!("/music/{file}{number}.mp3");
            scanned(
                &mut library,
                &path,
                "Greatest Hits",
                Some(artist),
                artist,
                number,
            );
        }
    }
    settle_local_albums(&mut library);

    assert_ne!(
        album_of(&library, "/music/m1.mp3").id,
        album_of(&library, "/music/p1.mp3").id
    );
}

#[test]
fn settling_twice_changes_nothing() {
    let mut library = Library::default();
    scanned(&mut library, "/music/a1.mp3", "Greatest Hits", None, "A", 1);
    scanned(&mut library, "/music/b1.mp3", "Greatest Hits", None, "B", 1);
    settle_local_albums(&mut library);
    let once: Vec<String> = library.tracks.iter().map(|t| t.album_id.clone()).collect();
    settle_local_albums(&mut library);
    let twice: Vec<String> = library.tracks.iter().map(|t| t.album_id.clone()).collect();
    assert_eq!(once, twice);
}

#[test]
fn an_artist_keyed_legacy_album_carries_its_automatic_cover() {
    let cover = PathBuf::from("/covers/alb2_6_yaşar_divane.jpg");
    let mut legacy_album = album("alb2_6_yaşar_divane");
    legacy_album.title = "Divane".to_string();
    legacy_album.artist = "Yaşar".to_string();
    legacy_album.cover_path = Some(cover.clone());
    let mut scanned_album = album("alb3_6_yaşar_divane");
    scanned_album.title = "Divane".to_string();
    scanned_album.artist = "Yaşar".to_string();
    let mut library = Library {
        albums: vec![legacy_album],
        ..Default::default()
    };

    merge_scanned_tracks(
        &mut library,
        vec![ScannedTrack {
            track: track("/music/divane.flac", "alb3_6_yaşar_divane", "Divane"),
            album: scanned_album,
        }],
    );

    assert_eq!(library.albums[1].cover_path, Some(cover));
    assert!(!library.albums[1].manual_cover);
}

/// A mono 16-bit PCM WAV with no tags.
fn silent_wav() -> Vec<u8> {
    let samples = [0u8; 1600];
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8_000u32.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(&samples);
    wav
}

#[tokio::test]
async fn a_rescan_retitles_an_untagged_album_stored_as_unknown_album() {
    let root = std::env::temp_dir().join(format!("kopuz-retitle-{}", std::process::id()));
    let folder = root.join("Untagged");
    std::fs::create_dir_all(&folder).expect("folder");
    let path = folder.join("01.wav");
    std::fs::write(&path, silent_wav()).expect("wav");
    let id = make_album_id("", None, &path);
    let mut stored = track(path.to_str().expect("utf-8 path"), &id, "01");
    stored.album = "Unknown Album".to_string();
    let mut row = album(&id);
    row.title = "Unknown Album".to_string();
    let mut library = Library {
        tracks: vec![stored],
        albums: vec![row],
        ..Default::default()
    };

    let scan = scan_directory(
        root.clone(),
        root.join("covers"),
        &mut library,
        Arc::new(|_| {}),
    )
    .await;
    let _ = std::fs::remove_dir_all(&root);
    scan.expect("scan");

    assert_eq!(library.tracks.len(), 1);
    assert_eq!(library.tracks[0].album, "Untagged");
    assert_eq!(library.tracks[0].album_id, id);
    // A row stored before bit depth was read gets it from the rescan.
    assert_eq!(
        (library.tracks[0].khz, library.tracks[0].bit_depth),
        (8_000, 16)
    );
    assert_eq!(
        album_of(&library, path.to_str().expect("utf-8 path")).title,
        "Untagged"
    );
}

fn write_test_mp3(path: &Path, title: &str, genre: &str) {
    let mut mp3 = Vec::new();
    for _ in 0..4 {
        mp3.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
        mp3.resize(mp3.len() + 413, 0);
    }
    std::fs::write(path, mp3).expect("write mp3 frames");

    let mut tagged_file = lofty::probe::Probe::open(path)
        .expect("probe mp3")
        .read()
        .expect("read mp3");
    let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::Id3v2);
    tag.set_title(title.to_string());
    tag.set_artist("Artist".to_string());
    tag.set_album("Album".to_string());
    tag.set_genre(genre.to_string());
    tagged_file.insert_tag(tag);
    tagged_file
        .save_to_path(path, lofty::config::WriteOptions::default())
        .expect("write mp3 tags");
}

#[tokio::test]
async fn rescanning_an_existing_mp3_updates_metadata_without_changing_identity() {
    let root = std::env::temp_dir().join(format!("kopuz-rescan-mp3-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("folder");
    let path = root.join("track.mp3");
    write_test_mp3(&path, "Old Title", "Old Genre");
    let mut library = Library::default();

    scan_directory(
        root.clone(),
        root.join("covers"),
        &mut library,
        Arc::new(|_| {}),
    )
    .await
    .expect("initial scan");
    let original_id = library.tracks[0].id.clone();
    assert_eq!(library.tracks[0].title, "Old Title");
    assert_eq!(
        album_of(&library, path.to_str().expect("utf-8 path")).genre,
        "Old Genre"
    );

    write_test_mp3(&path, "Updated Title", "Updated Genre");
    scan_directory(
        root.clone(),
        root.join("covers"),
        &mut library,
        Arc::new(|_| {}),
    )
    .await
    .expect("rescan");

    assert_eq!(library.tracks.len(), 1);
    assert_eq!(library.tracks[0].id, original_id);
    assert_eq!(library.tracks[0].title, "Updated Title");
    assert_eq!(library.albums.len(), 1);
    assert_eq!(
        album_of(&library, path.to_str().expect("utf-8 path")).genre,
        "Updated Genre"
    );
    std::fs::remove_dir_all(&root).expect("remove test directory");
}

#[test]
fn merge_does_not_carry_ambiguous_legacy_automatic_cover() {
    let mut legacy_album = album("alb_divane");
    legacy_album.title = "Divane".to_string();
    legacy_album.artist = "Yaşar".to_string();
    legacy_album.cover_path = Some(PathBuf::from("/covers/wrong-artist.jpg"));
    let mut scanned_album = album("alb3_6_yaşar_divane");
    scanned_album.title = "Divane".to_string();
    scanned_album.artist = "Yaşar".to_string();
    let mut library = Library {
        albums: vec![legacy_album],
        ..Default::default()
    };

    merge_scanned_tracks(
        &mut library,
        vec![ScannedTrack {
            track: track("/music/divane.flac", "alb3_6_yaşar_divane", "Divane"),
            album: scanned_album,
        }],
    );

    assert_eq!(library.albums[1].cover_path, None);
    assert!(!library.albums[1].manual_cover);
}
