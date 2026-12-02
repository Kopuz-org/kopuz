//! Integrations, the downloader and browser connect on both transports.

use super::*;

/// The downloader is a subprocess the daemon owns. Whether it is installed is
/// a daemon fact, so both transports report its absence the same way rather
/// than one of them guessing.
#[tokio::test]
async fn the_downloader_reports_its_preconditions_identically() {
    let pair = spawn_pair().await;

    let formats = pair.local.download_formats().await.expect("formats");
    assert_eq!(
        formats,
        pair.wire.download_formats().await.expect("wire formats"),
    );
    let first = formats.first().expect("at least one format").value.clone();

    assert_eq!(
        pair.local
            .download_url(String::new(), first.clone())
            .await
            .err()
            .map(|error| error.code),
        Some(ErrorCode::InvalidInput),
        "a request with no URL is rejected before anything is spawned"
    );
    assert_eq!(
        pair.local
            .download_url(String::new(), first.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .download_url(String::new(), first.clone())
            .await
            .err()
            .map(|e| e.code),
    );
    assert_eq!(
        pair.local
            .download_url("https://example.com/watch".into(), "not-a-format".into())
            .await
            .err()
            .map(|error| error.code),
        Some(ErrorCode::InvalidInput),
        "a format the daemon does not offer is refused"
    );

    let local = pair
        .local
        .download_url("https://example.com/watch".into(), first.clone())
        .await;
    let wire = pair
        .wire
        .download_url("https://example.com/watch".into(), first)
        .await;
    assert_eq!(
        local.is_ok(),
        wire.is_ok(),
        "local {local:?} vs wire {wire:?}"
    );
}

/// The downloader's options are published rather than known by a client, so
/// both transports must describe them the same way and a write must stick.
#[tokio::test]
async fn downloader_settings_round_trip_across_transports() {
    let pair = spawn_pair().await;

    let local = pair.local.downloader_settings().await.expect("settings");
    assert_eq!(
        local,
        pair.wire
            .downloader_settings()
            .await
            .expect("wire settings"),
    );
    assert!(
        api::spec_value(&local, "output_dir").is_some(),
        "the download location is one of them: {local:?}"
    );

    let updated = pair
        .wire
        .set_downloader_settings(vec![api::FieldValue::new("embed_thumbnail", "false")])
        .await
        .expect("set settings");
    assert_eq!(api::spec_value(&updated, "embed_thumbnail"), Some("false"));
    assert_eq!(
        api::spec_value(&updated, "embed_metadata"),
        api::spec_value(&local, "embed_metadata"),
        "a key nobody answered is left alone",
    );
    assert_eq!(
        pair.local.downloader_settings().await.expect("settings"),
        updated,
        "and the write is what both sides now read",
    );

    assert_eq!(
        pair.local.downloader_history().await.expect("history"),
        pair.wire.downloader_history().await.expect("wire history"),
    );
    pair.wire
        .clear_downloader_history()
        .await
        .expect("clear history");
}

/// What is configured per account is published the same way a service is, and
/// answering a field never echoes the secret back.
#[tokio::test]
async fn integrations_agree_across_transports_and_carry_no_secret() {
    let pair = spawn_pair().await;

    let local = pair.local.integrations().await.expect("local integrations");
    assert_eq!(local, pair.wire.integrations().await.expect("wire"));
    assert!(local.iter().all(|integration| integration.id != "lastfm"));
    assert!(local.iter().any(|integration| integration.id == "librefm"));
    let listenbrainz = local
        .iter()
        .find(|integration| integration.id == "listenbrainz")
        .expect("ListenBrainz is offered");
    assert!(
        !listenbrainz.configured,
        "nothing is connected in a fresh library"
    );
    assert!(
        listenbrainz
            .fields
            .iter()
            .all(|field| matches!(field.kind, api::FieldKind::Secret) && field.value.is_none()),
        "its fields are secrets, and a secret is never sent out: {:?}",
        listenbrainz.fields
    );

    let updated = pair
        .wire
        .set_integration_settings(
            "listenbrainz".to_string(),
            vec![api::FieldValue::new("token", "a-key-nobody-should-see")],
        )
        .await
        .expect("set settings");
    let rendered = format!("{updated:?}");
    assert!(
        !rendered.contains("a-key-nobody-should-see"),
        "no response may carry the secret: {rendered}"
    );
    let settings = format!("{:?}", pair.wire.config().await.expect("wire view"));
    assert!(
        !settings.contains("a-key-nobody-should-see"),
        "nor may the settings a client reads: {settings}"
    );

    let removed = pair
        .local
        .set_integration_settings("lastfm".to_string(), Vec::new())
        .await
        .err()
        .map(|error| error.code);
    assert_eq!(removed, Some(api::ErrorCode::NotFound));
    assert_eq!(
        removed,
        pair.wire
            .set_integration_settings("lastfm".to_string(), Vec::new())
            .await
            .err()
            .map(|error| error.code),
        "an integration this daemon does not have is refused the same way",
    );
}

/// A built-in integration has no panel, so the list is empty and acting on
/// an integration this daemon does not run is refused the same way.
#[tokio::test]
async fn integration_panels_agree_across_transports() {
    let pair = spawn_pair().await;
    let local = pair.local.integration_panels().await.expect("local");
    assert!(local.is_empty());
    assert_eq!(local, pair.wire.integration_panels().await.expect("wire"));

    let act = |value: f32| {
        (
            "plugin:none".to_string(),
            String::new(),
            "on".to_string(),
            value,
        )
    };
    let (id, section, control, value) = act(1.0);
    let local = pair
        .local
        .act_on_integration(
            id.clone(),
            section.clone(),
            control.clone(),
            value,
            String::new(),
        )
        .await
        .err()
        .map(|error| error.code);
    assert_eq!(local, Some(api::ErrorCode::NotFound));
    let wire = pair
        .wire
        .act_on_integration(id, section, control, value, String::new())
        .await
        .err()
        .map(|error| error.code);
    assert_eq!(local, wire);
}

/// The profile list is read from the daemon's machine, and connecting takes
/// only an id from it, never a path the daemon did not list.
#[tokio::test]
async fn browser_connect_agrees_across_transports() {
    let pair = spawn_pair().await;

    assert_eq!(
        pair.local.browser_profiles().await.expect("local profiles"),
        pair.wire.browser_profiles().await.expect("wire profiles"),
    );
    let listenbrainz = pair
        .wire
        .integrations()
        .await
        .expect("integrations")
        .into_iter()
        .find(|integration| integration.id == "listenbrainz")
        .expect("listenbrainz is offered");
    assert_eq!(listenbrainz.connect, api::ConnectKind::BrowserProfile);

    for (id, code) in [
        ("listenbrainz", api::ErrorCode::NotFound),
        ("librefm", api::ErrorCode::Unsupported),
        ("lastfm", api::ErrorCode::NotFound),
    ] {
        let local = pair
            .local
            .connect_integration_from_browser(id.to_string(), "/not/a/profile".to_string())
            .await
            .err()
            .map(|error| error.code);
        assert_eq!(local, Some(code), "{id}");
        assert_eq!(
            local,
            pair.wire
                .connect_integration_from_browser(id.to_string(), "/not/a/profile".to_string())
                .await
                .err()
                .map(|error| error.code),
            "{id} is refused the same way on the wire",
        );
    }
}

/// The download overlay reads per-item state, so a client on the socket has to
/// see the same list the in-process one does -- including the failures, which
/// is what a batch against unreachable files produces.
#[tokio::test]
async fn download_statuses_agree_across_transports() {
    let pair = spawn_pair().await;

    assert_eq!(
        pair.local
            .download_statuses()
            .await
            .expect("local statuses"),
        pair.wire.download_statuses().await.expect("wire statuses"),
        "an idle daemon reports the same empty list on both transports"
    );

    let keys = vec![
        "/lib/seed-0.flac".to_string(),
        "/lib/seed-1.flac".to_string(),
    ];
    let job = pair.wire.download(keys).await.expect("the batch starts");

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let running =
                pair.jobs.list().into_iter().any(|status| {
                    status.id == job.job_id && status.state == api::JobState::Running
                });
            if !running {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the batch finished");

    let local = pair
        .local
        .download_statuses()
        .await
        .expect("local statuses");
    let wire = pair.wire.download_statuses().await.expect("wire statuses");
    assert_eq!(local, wire, "local {local:?} vs wire {wire:?}");

    assert_eq!(
        pair.local.downloads().await.expect("local downloads"),
        pair.wire.downloads().await.expect("wire downloads"),
        "nothing landed offline, and both say so"
    );
}
