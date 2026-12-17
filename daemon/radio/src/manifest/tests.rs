use super::*;

#[test]
fn test_valid_manifest() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "test_station",
            "name": "Test",
            "description": "Test description",
            "streams": [
                {
                    "id": "main",
                    "name": "Main",
                    "url": "https://example.com/stream"
                }
            ],
            "metadata": {
                "type": "rest",
                "url": "https://api.example.com",
                "mapping": {
                    "title": "title",
                    "artist": "artist"
                }
            }
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(manifest.validate().is_ok());
}

#[test]
fn test_invalid_fields() {
    let mut manifest = StationManifest {
        schema_version: "1.0".into(),
        id: "test station !".into(),
        name: "Test".into(),
        description: "Test".into(),
        icon: default_icon(),
        tags: vec![],
        streams: vec![StreamDef {
            id: "main".into(),
            name: "Main".into(),
            url: "https://example.com".into(),
            codec: None,
            bitrate: None,
            icon: None,
        }],
        metadata: None,
    };

    assert!(matches!(manifest.validate(), Err(ManifestError::InvalidId)));

    manifest.id = "valid_id".into();
    manifest.name = "   ".into();
    assert!(matches!(manifest.validate(), Err(ManifestError::EmptyName)));

    manifest.name = "Valid Name".into();
    manifest.description = "   ".into();
    assert!(matches!(
        manifest.validate(),
        Err(ManifestError::EmptyDescription)
    ));
}

#[test]
fn test_insecure_url() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "test",
            "name": "Test",
            "description": "Test",
            "streams": [
                {
                    "id": "main",
                    "name": "Main",
                    "url": "ftp://example.com/stream"
                }
            ]
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(matches!(
        manifest.validate(),
        Err(ManifestError::InsecureUrl(_))
    ));
}

#[test]
fn test_rest_with_entry_selector() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "j1",
            "name": "J1 Tokyo",
            "description": "J1 FM",
            "streams": [
                { "id": "J1HITS", "name": "J1 HITS", "url": "https://example.com/hits" },
                { "id": "J1GOLD", "name": "J1 GOLD", "url": "https://example.com/gold" }
            ],
            "metadata": {
                "type": "rest",
                "url": "https://api.example.com/nowplaying",
                "entry_selector": {
                    "array_path": "station",
                    "match_field": "name",
                    "match_value_from": "stream_name"
                },
                "stream_name_map": {
                    "J1HITS": "J1 HITS",
                    "J1GOLD": "J1 GOLD"
                },
                "mapping": {
                    "title": "title",
                    "artist": "artist",
                    "artwork_url": "image_url"
                }
            }
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(manifest.validate().is_ok());

    let meta = manifest.metadata.unwrap();
    match meta {
        MetadataSourceDef::Rest(rest) => {
            let sel = rest.entry_selector.unwrap();
            assert_eq!(sel.array_path, "station");
            assert_eq!(sel.match_field, "name");
            assert_eq!(sel.match_value_from, MatchValueFrom::StreamName);
            assert_eq!(rest.stream_name_map.get("J1HITS").unwrap(), "J1 HITS");
            assert_eq!(rest.stream_name_map.get("J1GOLD").unwrap(), "J1 GOLD");
        }
        _ => panic!("expected Rest"),
    }
}

#[test]
fn test_rest_with_stream_url_map() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "adr",
            "name": "Asia DREAM Radio",
            "description": "ADR",
            "streams": [
                { "id": "japan_hits", "name": "Japan Hits", "url": "https://example.com/hits" },
                { "id": "jazz_sakura", "name": "Jazz Sakura", "url": "https://example.com/jazz" }
            ],
            "metadata": {
                "type": "rest",
                "url": "https://api.example.com/default",
                "stream_url_map": {
                    "japan_hits": "https://api.example.com/server1",
                    "jazz_sakura": "https://api.example.com/server2"
                },
                "poll_interval_secs": 10,
                "mapping": {
                    "title": "results.0.title",
                    "artist": "results.0.author",
                    "artwork_url": "results.0.img_large_url"
                }
            }
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(manifest.validate().is_ok());

    match manifest.metadata.unwrap() {
        MetadataSourceDef::Rest(rest) => {
            assert_eq!(rest.stream_url_map.len(), 2);
            assert_eq!(
                rest.stream_url_map.get("japan_hits").unwrap(),
                "https://api.example.com/server1"
            );
            assert_eq!(rest.poll_interval_secs, 10);
        }
        _ => panic!("expected Rest"),
    }
}

/// stream_url_map and entry_selector default to empty/None when omitted
#[test]
fn test_rest_defaults() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "simple",
            "name": "Simple",
            "description": "A single-stream station",
            "streams": [
                { "id": "main", "name": "Main", "url": "https://example.com/stream" }
            ],
            "metadata": {
                "type": "rest",
                "url": "https://api.example.com",
                "mapping": { "title": "title", "artist": "artist" }
            }
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    match manifest.metadata.unwrap() {
        MetadataSourceDef::Rest(rest) => {
            assert!(rest.stream_url_map.is_empty());
            assert!(rest.entry_selector.is_none());
            assert!(rest.stream_name_map.is_empty());
            assert_eq!(rest.poll_interval_secs, 5);
        }
        _ => panic!("expected Rest"),
    }
}

#[test]
fn test_static_simple() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "lofi_station",
            "name": "Lo-Fi Chill",
            "description": "24/7 lo-fi beats",
            "streams": [
                { "id": "main", "name": "Main", "url": "https://example.com/stream" }
            ],
            "metadata": {
                "type": "static",
                "title": "Lo-Fi Beats 24/7",
                "artist": "Various Artists",
                "cover_url": "https://example.com/cover.jpg"
            }
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(manifest.validate().is_ok());

    match manifest.metadata.unwrap() {
        MetadataSourceDef::Static(s) => {
            assert_eq!(s.title, "Lo-Fi Beats 24/7");
            assert_eq!(s.artist, "Various Artists");
            assert_eq!(
                s.cover_url.as_deref(),
                Some("https://example.com/cover.jpg")
            );
            assert!(s.stream_overrides.is_empty());

            let (title, artist, cover) = s.resolve("main");
            assert_eq!(title, "Lo-Fi Beats 24/7");
            assert_eq!(artist, "Various Artists");
            assert_eq!(cover, Some("https://example.com/cover.jpg"));
        }
        _ => panic!("expected Static"),
    }
}

#[test]
fn test_static_with_stream_overrides() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "multi_lofi",
            "name": "Multi Lo-Fi",
            "description": "Several lo-fi streams",
            "streams": [
                { "id": "beats", "name": "Beats", "url": "https://example.com/beats" },
                { "id": "jazz",  "name": "Jazz",  "url": "https://example.com/jazz"  }
            ],
            "metadata": {
                "type": "static",
                "title": "Lo-Fi Radio",
                "artist": "Various Artists",
                "stream_overrides": {
                    "beats": {
                        "title": "Lo-Fi Hip-Hop Beats",
                        "artist": "Beats Collective",
                        "cover_url": "https://example.com/beats-cover.jpg"
                    },
                    "jazz": {
                        "title": "Jazz & Bossa Nova",
                        "artist": "Jazz Ensemble"
                    }
                }
            }
        }"#;

    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(manifest.validate().is_ok());

    match manifest.metadata.unwrap() {
        MetadataSourceDef::Static(s) => {
            let (title, artist, cover) = s.resolve("beats");
            assert_eq!(title, "Lo-Fi Hip-Hop Beats");
            assert_eq!(artist, "Beats Collective");
            assert_eq!(cover, Some("https://example.com/beats-cover.jpg"));

            let (title, artist, cover) = s.resolve("jazz");
            assert_eq!(title, "Jazz & Bossa Nova");
            assert_eq!(artist, "Jazz Ensemble");
            assert_eq!(cover, None);

            let (title, artist, _) = s.resolve("unknown");
            assert_eq!(title, "Lo-Fi Radio");
            assert_eq!(artist, "Various Artists");
        }
        _ => panic!("expected Static"),
    }
}

#[test]
fn test_static_validation_empty_title() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "bad",
            "name": "Bad Station",
            "description": "desc",
            "streams": [{ "id": "main", "name": "Main", "url": "https://example.com/s" }],
            "metadata": {
                "type": "static",
                "title": "   ",
                "artist": "Someone"
            }
        }"#;
    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(matches!(
        manifest.validate(),
        Err(ManifestError::EmptyStaticTitle)
    ));
}

#[test]
fn test_static_validation_insecure_cover_url() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "bad",
            "name": "Bad Station",
            "description": "desc",
            "streams": [{ "id": "main", "name": "Main", "url": "https://example.com/s" }],
            "metadata": {
                "type": "static",
                "title": "Title",
                "artist": "Artist",
                "cover_url": "http://example.com/cover.jpg"
            }
        }"#;
    let manifest: StationManifest = serde_json::from_str(json).unwrap();
    assert!(matches!(
        manifest.validate(),
        Err(ManifestError::InsecureStaticCoverUrl(_))
    ));
}

#[test]
fn a_manifest_cannot_use_the_source_station_prefix() {
    let json = r#"{
            "schema_version": "1.0",
            "id": "server-r-1",
            "name": "Test",
            "description": "d",
            "streams": [{ "id": "main", "name": "Main", "url": "https://example.com/s" }]
        }"#;
    let manifest: StationManifest = serde_json::from_str(json).unwrap();

    assert!(matches!(manifest.validate(), Err(ManifestError::InvalidId)));
}
