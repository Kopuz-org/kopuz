//! Calls a source without the capability refuses identically.

use super::*;

/// A local library has no recommender to signal, so the capability is off and
/// the op refuses. The refusal is the contract: it has to arrive as
/// `Unsupported` over the wire too, not as a transport failure, because that
/// is what tells a client the button should never have been drawn.
#[tokio::test]
async fn dont_recommend_is_refused_by_a_source_without_it() {
    let pair = spawn_pair().await;
    let local = pair
        .local
        .dont_recommend("/lib/seed-0.flac".into())
        .await
        .expect_err("local source has no recommender");
    let wire = pair
        .wire
        .dont_recommend("/lib/seed-0.flac".into())
        .await
        .expect_err("same over the wire");
    assert_eq!(local.code, ErrorCode::Unsupported);
    assert_eq!(wire.code, ErrorCode::Unsupported);

    let caps = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .capabilities;
    assert!(!caps.dont_recommend);
}

/// Both calls answer `Unsupported` on both transports, not a transport error.
#[tokio::test]
async fn accounts_are_refused_by_a_source_without_them() {
    let pair = spawn_pair().await;
    let draft = api::SourceDraft {
        name: "Home".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "https://jelly.example")],
        ..Default::default()
    };
    let server = pair.wire.upsert_source(draft).await.expect("add server");
    let local_id = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .id;

    for id in [local_id, server.id.clone()] {
        let listed = [
            pair.local.accounts(id.clone()).await.expect_err("local"),
            pair.wire.accounts(id.clone()).await.expect_err("wire"),
        ];
        let switched = [
            pair.local
                .switch_account(id.clone(), Some("brand".into()))
                .await
                .expect_err("local"),
            pair.wire
                .switch_account(id.clone(), None)
                .await
                .expect_err("wire"),
        ];
        for error in listed.iter().chain(&switched) {
            assert_eq!(error.code, ErrorCode::Unsupported, "{id}: {error:?}");
        }
    }

    let sources = pair.wire.sources().await.expect("sources");
    assert!(sources.iter().all(|source| !source.capabilities.accounts));
    assert_eq!(sources, pair.local.sources().await.expect("local sources"));

    let missing = [
        pair.local.accounts("nope".into()).await.expect_err("local"),
        pair.wire.accounts("nope".into()).await.expect_err("wire"),
    ];
    assert_eq!(missing[0].code, missing[1].code);
}

/// Switching an inactive source touches no network and no playback.
#[tokio::test]
async fn an_account_choice_is_kept_with_its_source() {
    let pair = spawn_pair().await;
    let draft = api::SourceDraft {
        name: "Music".into(),
        service: "ytmusic".into(),
        values: vec![api::FieldValue::new("auth_method", "browser")],
        ..Default::default()
    };
    let added = pair.wire.upsert_source(draft).await.expect("add source");
    assert!(!added.capabilities.accounts, "no sign-in, no accounts");
    pair.local
        .provision_credentials(api::CredentialProvision {
            server_id: added.id.clone(),
            secret: "SAPISID=not-a-real-cookie".into(),
            user_id: Some("yt-test".into()),
            browser: None,
        })
        .await
        .expect("provision");

    let switched = pair
        .wire
        .switch_account(added.id.clone(), Some("brand-1".into()))
        .await
        .expect("switch over the wire");
    assert!(switched.capabilities.accounts);
    assert!(
        !switched.active,
        "switching an account does not switch sources"
    );
    let stored = |pair: &Pair, id: String| {
        let database = pair.database.clone();
        async move { database.load_server(&id).await.unwrap().unwrap().account }
    };
    assert_eq!(
        stored(&pair, added.id.clone()).await.as_deref(),
        Some("brand-1")
    );

    let back = pair
        .local
        .switch_account(added.id.clone(), None)
        .await
        .expect("switch back locally");
    assert_eq!(back, switched, "the row a client renders does not change");
    assert_eq!(stored(&pair, added.id.clone()).await, None);
}

#[tokio::test]
async fn library_actions_are_refused_by_a_source_without_them() {
    let pair = spawn_pair().await;
    for side in [&pair.local as &dyn KopuzApi, &pair.wire] {
        let refusals = [
            side.rate("/lib/seed-0.flac".into(), api::Rating::Dislike)
                .await
                .expect_err("no rating"),
            side.follow("artist".into(), true)
                .await
                .expect_err("no following"),
            side.save("/lib/seed-0.flac".into(), true)
                .await
                .expect_err("no saving"),
            side.remove_from_history("token".into())
                .await
                .expect_err("no history"),
        ];
        for refusal in refusals {
            assert_eq!(refusal.code, ErrorCode::Unsupported, "{refusal:?}");
        }
    }

    let caps = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .capabilities;
    assert!(!caps.rate && !caps.follow && !caps.save);
    assert!(!caps.remove_from_history && !caps.playlist_details);
}

/// A description the source cannot keep is refused whole, not half-applied as a rename.
#[tokio::test]
async fn a_playlist_edit_needs_details_to_push_them() {
    let pair = spawn_pair().await;
    let id = pair
        .wire
        .create_playlist("Edited".into(), Vec::new())
        .await
        .expect("create");

    pair.wire
        .edit_playlist(
            id.clone(),
            api::PlaylistEdit {
                name: Some("Edited over the wire".into()),
                ..Default::default()
            },
        )
        .await
        .expect("a name alone is a rename");
    for side in [&pair.local as &dyn KopuzApi, &pair.wire] {
        let refused = side
            .edit_playlist(
                id.clone(),
                api::PlaylistEdit {
                    name: Some("Never applied".into()),
                    description: Some("notes".into()),
                    privacy: Some(api::PlaylistPrivacy::Private),
                },
            )
            .await
            .expect_err("a local playlist has no details");
        assert_eq!(refused.code, ErrorCode::Unsupported);
    }

    let catalog = pair.local.playlists().await.expect("catalog");
    let playlist = catalog
        .playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .expect("still there");
    assert_eq!(playlist.name, "Edited over the wire");
}

/// A local library has no account to picture.
#[tokio::test]
async fn an_account_picture_is_absent_identically_without_an_account() {
    let pair = spawn_pair().await;

    let local = pair.local.sources().await.expect("local sources");
    let wire = pair.wire.sources().await.expect("wire sources");
    assert!(local.iter().all(|source| source.avatar.is_none()));
    assert_eq!(
        local.iter().map(|s| &s.avatar).collect::<Vec<_>>(),
        wire.iter().map(|s| &s.avatar).collect::<Vec<_>>()
    );

    let active = local.iter().find(|s| s.active).expect("an active source");
    let request = api::ArtworkRequest {
        target: api::ArtworkTarget::Account(active.id.clone()),
        hq: false,
    };
    let local = pair.local.artwork(request.clone()).await.err();
    let wire = pair.wire.artwork(request).await.err();
    assert_eq!(local.as_ref().map(|e| e.code), Some(ErrorCode::NotFound));
    assert_eq!(local.map(|e| e.code), wire.map(|e| e.code));
}
