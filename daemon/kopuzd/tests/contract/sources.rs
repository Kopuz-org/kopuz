//! Sources, their drafts, settings and probes on both transports.

use super::*;

fn active_state(rows: Vec<api::SourceInfo>) -> Option<api::SourceState> {
    rows.into_iter()
        .find(|row| row.active)
        .and_then(|row| row.state)
}

/// Wait out the daemon's first probe of its active source, which runs in the background from boot.
async fn wait_probed(pair: &Pair) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let state = active_state(pair.local.sources().await.expect("local sources"));
        if state.is_some_and(|state| state != api::SourceState::Checking) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the daemon never probed its active source: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The connection dot reads the daemon's probe off the source row, the same on both transports.
#[tokio::test]
async fn the_active_sources_status_is_the_daemons_probe() {
    let pair = spawn_pair().await;
    wait_probed(&pair).await;
    let local = active_state(pair.local.sources().await.expect("local sources"));
    let wire = active_state(pair.wire.sources().await.expect("wire sources"));
    assert_eq!(
        local,
        Some(api::SourceState::Online),
        "a folder source is always reachable"
    );
    assert_eq!(wire, local, "the wire reports what the daemon holds");
}

/// An unsaved draft is probed alike on both transports: folders counted, a server asked once, a streaming service left alone.
#[tokio::test]
async fn a_draft_probe_agrees_across_transports() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let pair = spawn_pair().await;
    let music = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(music.path().join("album")).expect("mkdir");
    std::fs::write(music.path().join("album/one.flac"), b"").expect("write");
    std::fs::write(music.path().join("two.mp3"), b"").expect("write");
    let missing = music.path().join("missing").to_string_lossy().into_owned();
    let folders = api::SourceDraft {
        name: "Mine".into(),
        service: "folders".into(),
        values: vec![api::FieldValue::new(
            "directories",
            api::encode_directories(&[
                music.path().to_string_lossy().into_owned(),
                missing.clone(),
            ]),
        )],
        ..Default::default()
    };
    let expected = api::DraftProbe::Folders(vec![
        api::FolderProbe {
            path: music.path().to_string_lossy().into_owned(),
            exists: true,
            readable: true,
            audio_files: 2,
            at_least: false,
        },
        api::FolderProbe {
            path: missing,
            ..Default::default()
        },
    ]);
    assert_eq!(
        pair.local.probe_source_draft(folders.clone()).await,
        Ok(expected.clone())
    );
    assert_eq!(pair.wire.probe_source_draft(folders).await, Ok(expected));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });
    let server = api::SourceDraft {
        name: "Jelly".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", &address)],
        ..Default::default()
    };
    let answered = api::DraftProbe::Server(api::ServerProbe::Status(404));
    assert_eq!(
        pair.local.probe_source_draft(server.clone()).await,
        Ok(answered.clone())
    );
    assert_eq!(pair.wire.probe_source_draft(server).await, Ok(answered));

    let streaming = api::SourceDraft {
        name: "YT".into(),
        service: "ytmusic".into(),
        ..Default::default()
    };
    assert_eq!(
        pair.wire.probe_source_draft(streaming).await,
        Ok(api::DraftProbe::NotProbeable)
    );
    let bad = api::SourceDraft {
        name: "Jelly".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "jelly.local")],
        ..Default::default()
    };
    let refused = pair
        .wire
        .probe_source_draft(bad)
        .await
        .expect_err("not an address");
    assert_eq!(refused.reason, Some(api::ErrorReason::InvalidServerUrl));
}

/// A source row is what a settings page renders. Both transports must agree
/// on it, and neither may carry a credential back out.
#[tokio::test]
async fn sources_agree_across_transports_and_carry_no_secret() {
    let pair = spawn_pair().await;
    wait_probed(&pair).await;

    let local = pair.local.sources().await.expect("local sources");
    let wire = pair.wire.sources().await.expect("wire sources");
    assert_eq!(local, wire);
    assert_eq!(local.len(), 1, "just the default local library: {local:?}");
    assert!(local[0].active, "the default library is active");
    assert!(local[0].authenticated, "a local library needs no sign-in");
    assert_eq!(local[0].service.id, "folders");
    assert!(!local[0].needs_network);
    assert_eq!(local[0].sign_in, api::SignInKind::None);
    assert!(
        local[0]
            .settings
            .iter()
            .any(|field| matches!(field.kind, api::FieldKind::Directories)),
        "its folders are a settings row: {:?}",
        local[0].settings
    );

    let draft = api::SourceDraft {
        name: "Home".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "https://jelly.example")],
        ..Default::default()
    };
    let added = pair.wire.upsert_source(draft).await.expect("add server");
    assert!(!added.authenticated, "a new server has no credentials yet");
    assert_eq!(added.detail.as_deref(), Some("https://jelly.example"));
    assert_eq!(
        added.sign_in,
        api::SignInKind::Password,
        "a Jellyfin server signs in with a username and a password"
    );

    pair.local
        .provision_credentials(api::CredentialProvision {
            server_id: added.id.clone(),
            secret: "a-token-nobody-should-see".into(),
            user_id: Some("alice".into()),
            browser: None,
        })
        .await
        .expect("provision");

    let sources = pair.wire.sources().await.expect("wire sources");
    let server = sources
        .iter()
        .find(|source| source.id == added.id)
        .expect("the server is listed");
    assert!(server.authenticated, "it is signed in now");
    assert_eq!(server.sign_in, api::SignInKind::None, "nothing left to do");
    let rendered = format!("{sources:?}");
    assert!(
        !rendered.contains("a-token-nobody-should-see"),
        "no response may carry the secret: {rendered}"
    );

    let bad = api::SourceDraft {
        name: "No URL".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "not-a-url")],
        ..Default::default()
    };
    assert_eq!(
        pair.local
            .upsert_source(bad.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire.upsert_source(bad).await.err().map(|e| e.code),
    );

    pair.wire
        .delete_source(added.id.clone())
        .await
        .expect("delete");
    assert_eq!(pair.local.sources().await.expect("sources").len(), 1);
}

/// A folder source is created, edited and deleted through the same calls as a
/// server, with its folders carried as one field value.
#[tokio::test]
async fn a_folder_source_is_managed_through_the_generic_source_calls() {
    let pair = spawn_pair().await;
    let music = tempfile::tempdir().expect("tempdir");
    let more = tempfile::tempdir().expect("tempdir");
    let path = |dir: &tempfile::TempDir| dir.path().display().to_string();
    let folders =
        |paths: &[String]| api::FieldValue::new("directories", api::encode_directories(paths));

    let services = pair.wire.services().await.expect("services");
    let offered = services
        .iter()
        .find(|service| service.id == "folders")
        .expect("folders are offered like any service");
    assert!(
        offered
            .fields
            .iter()
            .any(|field| field.key == "directories"
                && matches!(field.kind, api::FieldKind::Directories)),
        "{offered:?}"
    );

    let empty = api::SourceDraft {
        name: "Jazz".into(),
        service: "folders".into(),
        values: vec![folders(&[])],
        ..Default::default()
    };
    let check = pair
        .wire
        .check_source_draft(empty.clone())
        .await
        .expect("check");
    assert_eq!(
        check,
        pair.local
            .check_source_draft(empty.clone())
            .await
            .expect("check")
    );
    assert!(
        check
            .problems
            .iter()
            .any(|problem| problem.field.as_deref() == Some("directories")),
        "a folder source needs a folder: {check:?}"
    );
    assert_eq!(
        pair.wire.upsert_source(empty).await.err().map(|e| e.code),
        Some(ErrorCode::InvalidInput)
    );

    let created = pair
        .wire
        .upsert_source(api::SourceDraft {
            name: "Jazz".into(),
            service: "folders".into(),
            values: vec![folders(&[path(&music)])],
            ..Default::default()
        })
        .await
        .expect("create");
    assert_eq!(created.name, "Jazz");
    assert_eq!(created.service.id, "folders");
    assert!(created.authenticated && !created.needs_network);
    assert_eq!(
        api::spec_value(&created.settings, "directories").map(api::decode_directories),
        Some(vec![path(&music)])
    );
    wait_probed(&pair).await;
    let listed = pair.local.sources().await.expect("sources");
    assert_eq!(listed, pair.wire.sources().await.expect("sources"));
    assert_eq!(listed.len(), 2, "{listed:?}");

    let renamed = pair
        .local
        .upsert_source(api::SourceDraft {
            id: Some(created.id.clone()),
            name: "Bebop".into(),
            service: "folders".into(),
            values: vec![folders(&[path(&music), path(&more)])],
            ..Default::default()
        })
        .await
        .expect("edit");
    assert_eq!(renamed.id, created.id);
    assert_eq!(renamed.name, "Bebop");
    assert_eq!(
        api::spec_value(&renamed.settings, "directories").map(api::decode_directories),
        Some(vec![path(&music), path(&more)])
    );

    let narrowed = pair
        .wire
        .set_source_settings(created.id.clone(), vec![folders(&[path(&more)])])
        .await
        .expect("set folders");
    assert_eq!(
        api::spec_value(&narrowed.settings, "directories").map(api::decode_directories),
        Some(vec![path(&more)])
    );
    assert_eq!(narrowed.name, "Bebop", "the name is left alone");

    assert_eq!(
        pair.wire
            .validate_source(created.id.clone())
            .await
            .expect("validate"),
        api::SourceState::Online
    );

    let filed = config::Source::from_column(&created.id);
    pair.database
        .upsert_tracks(&filed, &[track("/jazz/a.flac"), track("/jazz/b.flac")])
        .await
        .expect("seed the folder source");
    let library_before = pair
        .database
        .tracks_count(&db::TrackFilter::new(config::Source::default()))
        .await
        .expect("count");

    pair.wire
        .delete_source(created.id.clone())
        .await
        .expect("delete");
    let left = pair.local.sources().await.expect("sources");
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(
        pair.database
            .tracks_count(&db::TrackFilter::new(filed.clone()))
            .await
            .expect("count"),
        0,
        "a deleted folder source leaves no tracks behind"
    );
    assert!(
        pair.database
            .artists(&filed)
            .await
            .expect("artists")
            .is_empty(),
        "nor artists"
    );
    assert_eq!(
        pair.database
            .tracks_count(&db::TrackFilter::new(config::Source::default()))
            .await
            .expect("count"),
        library_before,
        "the other library is untouched"
    );
    assert_eq!(
        pair.local
            .delete_source(created.id)
            .await
            .err()
            .map(|e| e.code),
        Some(ErrorCode::NotFound)
    );
}

/// The services a daemon offers, and the forms that add them, are its answer
/// rather than a list a client keeps in step by hand.
#[tokio::test]
async fn services_and_their_forms_agree_across_transports() {
    let pair = spawn_pair().await;

    let local = pair.local.services().await.expect("local services");
    let wire = pair.wire.services().await.expect("wire services");
    assert_eq!(local, wire);
    assert!(
        local.iter().any(|service| service.id == "jellyfin"),
        "the services are named by their stable ids: {local:?}"
    );
    let youtube = local
        .iter()
        .find(|service| service.id == "ytmusic")
        .expect("youtube music is offered");
    assert!(
        youtube
            .fields
            .iter()
            .any(|field| matches!(field.kind, api::FieldKind::Radio { .. })),
        "its form asks how to sign in: {:?}",
        youtube.fields
    );
    assert!(
        youtube.fields.iter().any(|field| field.show_when.is_some()),
        "and hides the browser picker unless it is signing in"
    );
}

/// Checking a draft is what tells a client whether it may be saved, so both
/// transports must give the same verdict.
#[tokio::test]
async fn a_draft_is_checked_identically_across_transports() {
    let pair = spawn_pair().await;

    let missing = api::SourceDraft {
        name: String::new(),
        service: "spotify".into(),
        ..Default::default()
    };
    let local = pair
        .local
        .check_source_draft(missing.clone())
        .await
        .expect("local check");
    let wire = pair
        .wire
        .check_source_draft(missing)
        .await
        .expect("wire check");
    assert_eq!(local, wire);
    assert_eq!(local.sign_in, api::SignInKind::Browser);
    assert!(
        local
            .problems
            .iter()
            .any(|problem| problem.field.as_deref() == Some("client_id")),
        "a Spotify server needs its client id: {local:?}"
    );

    let good = api::SourceDraft {
        name: "Home".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "https://jelly.example")],
        ..Default::default()
    };
    let check = pair.wire.check_source_draft(good).await.expect("check");
    assert!(
        check.problems.is_empty(),
        "nothing wrong with it: {check:?}"
    );
    assert_eq!(check.sign_in, api::SignInKind::Password);

    let unknown = api::SourceDraft {
        name: "Home".into(),
        service: "not-a-service".into(),
        ..Default::default()
    };
    assert_eq!(
        pair.local
            .check_source_draft(unknown.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire
            .check_source_draft(unknown)
            .await
            .err()
            .map(|error| error.code),
    );
}

/// A source's own options round-trip, and answering one key leaves the others
/// alone.
#[tokio::test]
async fn source_settings_round_trip_without_touching_what_was_not_answered() {
    let pair = spawn_pair().await;

    let added = pair
        .wire
        .upsert_source(api::SourceDraft {
            name: "Music".into(),
            service: "applemusic".into(),
            values: vec![
                api::FieldValue::new("storefront", "gb"),
                api::FieldValue::new("language", "en"),
                api::FieldValue::new("browser", "chrome"),
            ],
            ..Default::default()
        })
        .await
        .expect("add server");
    assert_eq!(
        api::spec_value(&added.settings, "storefront"),
        Some("gb"),
        "the form's answers come back as its settings: {:?}",
        added.settings
    );

    let updated = pair
        .local
        .set_source_settings(
            added.id.clone(),
            vec![api::FieldValue::new("storefront", "jp")],
        )
        .await
        .expect("set settings");
    assert_eq!(api::spec_value(&updated.settings, "storefront"), Some("jp"));
    assert_eq!(
        api::spec_value(&updated.settings, "language"),
        Some("en"),
        "a key nobody answered is left alone: {:?}",
        updated.settings
    );
    assert_eq!(
        pair.wire.sources().await.expect("wire sources"),
        pair.local.sources().await.expect("local sources"),
    );
}
