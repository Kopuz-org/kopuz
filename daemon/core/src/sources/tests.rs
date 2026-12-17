use super::*;

/// The seeded `SAPISID=leftover` session after Google rotated it.
const RENEWED: &str = "SAPISID=leftover; __Secure-1PSIDTS=fresh";

/// Local source ids live in their own namespace; a server that claimed
/// one would shadow a library.
#[test]
fn a_server_cannot_take_a_local_source_id() {
    for id in ["", "local", "local:library"] {
        let error = SourceService::validate_server_id(id).expect_err("reserved");
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    assert!(SourceService::validate_server_id("jellyfin-1").is_ok());
}

fn youtube_music(anonymous: bool) -> server::sources::Sources {
    let mut server = config::MusicServer::new_with_service(
        "YouTube Music".into(),
        "https://music.youtube.com".into(),
        config::MusicService::YtMusic,
    );
    server.id = Some("yt".into());
    server.access_token = Some("SAPISID=leftover".into());
    server.yt_anonymous = anonymous;
    server::sources::Sources {
        server: Some(server),
        active: config::Source::Server("yt".into()),
        ..Default::default()
    }
}

struct NoLibrary;

#[async_trait::async_trait]
impl crate::QueueMaterializer for NoLibrary {
    async fn materialize(&self, _: &api::QueueContext) -> Result<Vec<reader::Track>, ApiError> {
        Ok(Vec::new())
    }
}

#[derive(Default)]
struct FakeUpstream {
    recovered: Option<String>,
    /// What happens while a recovery is out reading the browser.
    meanwhile: Mutex<Option<(std::sync::Weak<SourceService>, Meanwhile)>>,
    recoveries: std::sync::atomic::AtomicUsize,
    validations: Mutex<std::collections::VecDeque<AuthOutcome>>,
    /// What each connectivity check finds, in turn; up once the script runs out.
    internet: Mutex<std::collections::VecDeque<Verdict>>,
    internet_asks: std::sync::atomic::AtomicUsize,
}

impl FakeUpstream {
    fn recovering_to(cookies: Option<&str>) -> Self {
        Self {
            recovered: cookies.map(str::to_string),
            ..Default::default()
        }
    }

    fn recoveries(&self) -> usize {
        self.recoveries.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl Upstream for FakeUpstream {
    async fn validate(&self, _: &dyn MediaSource) -> AuthOutcome {
        let mut script = self.validations.lock().expect("script");
        script.pop_front().unwrap_or(AuthOutcome::Valid)
    }

    async fn recover_ytmusic(&self, _: &config::MusicServer, id: &str) -> Option<String> {
        tokio::task::yield_now().await;
        let meanwhile = self.meanwhile.lock().expect("script").take();
        if let Some((sources, what)) = meanwhile {
            let sources = sources.upgrade().expect("sources");
            what.happen(&sources, id).await;
        }
        self.recoveries.fetch_add(1, Ordering::SeqCst);
        self.recovered.clone()
    }

    async fn internet(&self, _: &[String]) -> Verdict {
        self.internet_asks.fetch_add(1, Ordering::SeqCst);
        let mut script = self.internet.lock().expect("script");
        script.pop_front().unwrap_or(Verdict::Up)
    }
}

enum Meanwhile {
    /// Someone signs the source in to this session.
    SignIn(String),
    /// Upkeep stores this renewal of the stored session.
    Renew(String),
    /// Someone picks another source.
    Pick(config::Source),
}

impl Meanwhile {
    async fn happen(self, sources: &SourceService, id: &str) {
        match self {
            Meanwhile::SignIn(secret) => {
                let user_id = server::ytmusic::derive_user_id(&secret);
                sources
                    .provision_credentials(CredentialProvision {
                        server_id: id.to_string(),
                        secret,
                        user_id,
                        browser: None,
                    })
                    .await
                    .expect("sign in");
            }
            Meanwhile::Renew(secret) => {
                sources
                    .refresh_credentials(id, "SAPISID=leftover", secret, None)
                    .await
                    .expect("renew");
            }
            Meanwhile::Pick(source) => {
                sources
                    .mutate(|sources| sources.set_active_local(source))
                    .await
                    .expect("pick");
            }
        }
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    db: db::Db,
    sources: Arc<SourceService>,
}

impl Fixture {
    async fn token(&self) -> Option<String> {
        self.db
            .load_server("yt")
            .await
            .expect("load")
            .expect("server")
            .access_token
    }
}

async fn signed_in(upstream: Arc<FakeUpstream>) -> Fixture {
    signed_in_with(upstream, config::Settings::default()).await
}

async fn signed_in_with(upstream: Arc<FakeUpstream>, settings: config::Settings) -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("sources.db")).await.expect("db");
    let mut seeded = youtube_music(false);
    if let Some(server) = seeded.server.as_ref() {
        seeded
            .servers
            .push(config::SavedServer::from_music_server(server));
    }
    persist(&db, &Sources::default(), &seeded)
        .await
        .expect("seed the database");
    let config = Arc::new(ConfigService::new(
        db.clone(),
        dir.path().join("settings.toml"),
        settings,
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player starts");
    let session = SessionHandle::spawn_with_factory(
        Arc::new(NoLibrary),
        player,
        crate::PlaybackServices::default(),
        Arc::new(|_| Some(crate::session::tests::wav_factory(6))),
    );
    config.attach_session(session.clone());
    let sources =
        SourceService::with_upstream(db.clone(), session, config, Arc::new(seeded), upstream);
    Fixture {
        _dir: dir,
        db,
        sources,
    }
}

fn expired() -> ApiError {
    ApiError::new(ErrorCode::SourceAuthExpired, "signed out")
}

/// Fails the first time, like a request against a session YouTube stopped taking.
async fn request(
    fixture: &Fixture,
    attempts: &std::sync::atomic::AtomicUsize,
) -> Result<Option<String>, ApiError> {
    fixture
        .sources
        .recovering(|| async {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(expired());
            }
            Ok(fixture
                .sources
                .snapshot()
                .await
                .server
                .clone()
                .and_then(|server| server.access_token))
        })
        .await
}

#[tokio::test]
async fn soloist_key_stays_local_to_the_source() {
    let fixture = signed_in(Arc::new(FakeUpstream::recovering_to(None))).await;
    let sources = fixture.sources;
    let source = sources
        .upsert_source(api::SourceDraft {
            name: "Spotify".into(),
            service: "spotify".into(),
            values: vec![api::FieldValue::new(crate::services::CLIENT_ID, "client")],
            secrets: vec![api::FieldValue::new(crate::services::SOLOIST_KEY, "first")],
            ..Default::default()
        })
        .await
        .unwrap();
    let id = &source.id;
    assert_eq!(
        sources.soloist_key(id).await.unwrap().as_deref(),
        Some("first")
    );
    assert_eq!(sources.soloist_key("other").await.unwrap(), None);
    let field = source
        .settings
        .iter()
        .find(|f| f.key == crate::services::SOLOIST_KEY)
        .unwrap();
    assert_eq!(field.kind, api::schema::FieldKind::Secret);
    assert!(field.value.is_none());
    sources
        .set_source_settings(
            id,
            vec![api::FieldValue::new(crate::services::SOLOIST_KEY, "second")],
        )
        .await
        .unwrap();
    assert_eq!(
        sources.soloist_key(id).await.unwrap().as_deref(),
        Some("second")
    );
    sources.delete_source(id).await.unwrap();
    assert_eq!(sources.soloist_key(id).await.unwrap(), None);
}

#[tokio::test]
async fn an_expired_request_recovers_the_session_and_runs_once_more() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let answer = request(&fixture, &attempts).await.expect("retried");

    assert_eq!(
        answer.as_deref(),
        Some(RENEWED),
        "the retry saw the recovered session"
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(upstream.recoveries(), 1);
    assert_eq!(fixture.token().await.as_deref(), Some(RENEWED));
}

#[tokio::test]
async fn a_background_sync_repairs_the_session_through_its_attached_sources() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    let repair = SessionRepair::new();
    let _ = repair.set(Arc::downgrade(&fixture.sources));
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let answer = recovering_through(&repair, || async {
        if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(expired());
        }
        Ok(fixture.token().await)
    })
    .await
    .expect("retried");

    assert_eq!(answer.as_deref(), Some(RENEWED));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(upstream.recoveries(), 1);
}

#[tokio::test]
async fn a_background_sync_without_sources_answers_as_it_is() {
    let repair = SessionRepair::new();
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let answer: Result<(), ApiError> = recovering_through(&repair, || async {
        attempts.fetch_add(1, Ordering::SeqCst);
        Err(expired())
    })
    .await;

    assert_eq!(answer.unwrap_err().code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failed_recovery_is_not_retried_and_marks_the_source_expired() {
    let upstream = Arc::new(FakeUpstream::recovering_to(None));
    let fixture = signed_in(upstream.clone()).await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = request(&fixture, &attempts)
        .await
        .expect_err("still expired");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        1,
        "no retry without a session"
    );
    assert_eq!(fixture.sources.status("yt"), Some(SourceState::AuthExpired));
    assert_eq!(fixture.token().await.as_deref(), Some("SAPISID=leftover"));

    let again = std::sync::atomic::AtomicUsize::new(0);
    request(&fixture, &again).await.expect_err("still expired");
    assert_eq!(
        upstream.recoveries(),
        1,
        "the re-probe owns the next attempt"
    );
}

#[tokio::test]
async fn a_session_recovered_for_another_account_is_not_taken() {
    for recovered in ["SAPISID=someone-else", "__Secure-1PSIDTS=no-account"] {
        let upstream = Arc::new(FakeUpstream::recovering_to(Some(recovered)));
        let fixture = signed_in(upstream.clone()).await;
        let attempts = std::sync::atomic::AtomicUsize::new(0);

        let error = request(&fixture, &attempts)
            .await
            .expect_err("not recovered");

        assert_eq!(error.code, ErrorCode::SourceAuthExpired, "{recovered}");
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            1,
            "no retry on {recovered}"
        );
        assert_eq!(fixture.token().await.as_deref(), Some("SAPISID=leftover"));
        let stored = fixture.db.load_server("yt").await.expect("load");
        assert!(stored.is_some_and(|server| server.user_id.is_none()));
    }
}

/// A source saved with a pasted secret, which stores the `me` placeholder.
async fn saved_with_a_secret(recovered: &str) -> Fixture {
    let fixture = signed_in(Arc::new(FakeUpstream::recovering_to(Some(recovered)))).await;
    fixture
        .db
        .set_server_credentials("yt", Some("SAPISID=leftover"), Some("me"))
        .await
        .expect("seed credentials");
    fixture
}

async fn stored_user(fixture: &Fixture) -> Option<String> {
    let server = fixture.db.load_server("yt").await.expect("load");
    server.and_then(|server| server.user_id)
}

#[tokio::test]
async fn a_placeholder_account_recovers_its_unchanged_session_without_storing_it() {
    let fixture = saved_with_a_secret("SAPISID=leftover").await;
    let mut events = fixture.sources.session.subscribe();
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    request(&fixture, &attempts).await.expect("retried");

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(stored_user(&fixture).await.as_deref(), Some("me"));
    fixture
        .sources
        .session
        .emit_event(ApiEvent::NetworkStatus(NetworkStatus::default()));
    loop {
        match events.recv().await.expect("an event") {
            ApiEvent::LibraryInvalidated { table } => {
                assert_ne!(table, Table::Servers, "nothing was stored");
            }
            ApiEvent::NetworkStatus(_) => break,
            _ => continue,
        }
    }
}

#[tokio::test]
async fn a_placeholder_account_takes_its_rotated_session() {
    let fixture = saved_with_a_secret(RENEWED).await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let answer = request(&fixture, &attempts).await.expect("retried");

    assert_eq!(answer.as_deref(), Some(RENEWED));
    assert_eq!(fixture.token().await.as_deref(), Some(RENEWED));
    assert_eq!(stored_user(&fixture).await.as_deref(), Some("me"));
}

#[tokio::test]
async fn a_placeholder_account_refuses_another_accounts_session() {
    let fixture = saved_with_a_secret("SAPISID=someone-else").await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = request(&fixture, &attempts)
        .await
        .expect_err("not recovered");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.token().await.as_deref(), Some("SAPISID=leftover"));
    assert_eq!(stored_user(&fixture).await.as_deref(), Some("me"));
}

fn meanwhile(upstream: &FakeUpstream, fixture: &Fixture, what: Meanwhile) {
    *upstream.meanwhile.lock().expect("script") = Some((Arc::downgrade(&fixture.sources), what));
}

#[tokio::test]
async fn a_sign_in_while_recovering_is_not_overwritten() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    meanwhile(
        &upstream,
        &fixture,
        Meanwhile::SignIn("SAPISID=someone-else".into()),
    );
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = request(&fixture, &attempts)
        .await
        .expect_err("not retried on the other account");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(
        fixture.token().await.as_deref(),
        Some("SAPISID=someone-else")
    );
}

#[tokio::test]
async fn a_session_renewed_while_recovering_is_what_the_retry_uses() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    let renewed_meanwhile = "SAPISID=leftover; __Secure-1PSIDTS=newer";
    meanwhile(
        &upstream,
        &fixture,
        Meanwhile::Renew(renewed_meanwhile.into()),
    );
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let answer = request(&fixture, &attempts).await.expect("retried");

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(answer.as_deref(), Some(renewed_meanwhile));
    assert_eq!(fixture.token().await.as_deref(), Some(renewed_meanwhile));
}

#[tokio::test]
async fn an_unchanged_session_recovered_during_a_sign_in_is_not_replayed() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some("SAPISID=leftover")));
    let fixture = signed_in(upstream.clone()).await;
    meanwhile(
        &upstream,
        &fixture,
        Meanwhile::SignIn("SAPISID=someone-else".into()),
    );
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = request(&fixture, &attempts)
        .await
        .expect_err("not replayed on the other account");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(upstream.recoveries(), 1);
    assert_ne!(fixture.sources.status("yt"), Some(SourceState::AuthExpired));
}

#[tokio::test]
async fn a_source_picked_while_recovering_is_not_replayed_on() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    meanwhile(
        &upstream,
        &fixture,
        Meanwhile::Pick(config::Source::LocalLibrary("local:a".into())),
    );
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = request(&fixture, &attempts)
        .await
        .expect_err("not replayed on the other source");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_source_picked_before_the_repair_is_not_repaired() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = fixture
        .sources
        .recovering(|| async {
            attempts.fetch_add(1, Ordering::SeqCst);
            fixture
                .sources
                .mutate(|sources| {
                    sources.set_active_local(config::Source::LocalLibrary("local:a".into()))
                })
                .await?;
            Err::<(), _>(expired())
        })
        .await
        .expect_err("still expired");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(upstream.recoveries(), 0);
}

#[tokio::test]
async fn a_replay_keeps_the_session_it_was_checked_against() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let answer = fixture
        .sources
        .recovering(|| async {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(expired());
            }
            let sources = fixture.sources.clone();
            tokio::spawn(async move {
                Meanwhile::SignIn("SAPISID=someone-else".into())
                    .happen(&sources, "yt")
                    .await;
            })
            .await
            .expect("signed in");
            let served = fixture.sources.session.sources();
            Ok(served.server.as_ref().and_then(|s| s.access_token.clone()))
        })
        .await
        .expect("replayed");

    assert_eq!(
        answer.as_deref(),
        Some(RENEWED),
        "the replay stayed on its session"
    );
    assert_eq!(
        fixture.token().await.as_deref(),
        Some("SAPISID=someone-else")
    );
}

#[test]
fn a_replay_needs_the_same_source_and_account() {
    let served = youtube_music(false);
    let with = |change: &dyn Fn(&mut config::MusicServer)| {
        let mut now = served.clone();
        change(now.server.as_mut().expect("server"));
        replays_on(&served, &now)
    };

    assert!(with(&|_| {}));
    assert!(with(&|server| server.access_token = Some(RENEWED.into())));
    assert!(!with(
        &|server| server.access_token = Some("SAPISID=someone-else".into())
    ));
    assert!(!with(&|server| server.access_token = None));
    assert!(!with(&|server| server.account = Some("brand".into())));
    assert!(!with(&|server| server.yt_anonymous = true));
    let mut elsewhere = served.clone();
    elsewhere.set_active_local(config::Source::LocalLibrary("local:a".into()));
    assert!(!replays_on(&served, &elsewhere));
}

#[tokio::test]
async fn a_refresh_read_before_a_sign_out_does_not_sign_back_in() {
    let fixture = signed_in(Arc::new(FakeUpstream::recovering_to(None))).await;
    fixture
        .sources
        .clear_credentials("yt")
        .await
        .expect("sign out");

    let stale = fixture
        .sources
        .refresh_credentials("yt", "SAPISID=leftover", "SAPISID=renewed".into(), None)
        .await;

    assert_eq!(stale.expect_err("stale").code, ErrorCode::Conflict);
    assert_eq!(fixture.token().await, None, "still signed out");
}

#[tokio::test]
async fn a_refresh_from_the_stored_secret_is_stored() {
    let fixture = signed_in(Arc::new(FakeUpstream::recovering_to(None))).await;

    fixture
        .sources
        .refresh_credentials("yt", "SAPISID=leftover", "SAPISID=renewed".into(), None)
        .await
        .expect("stored");

    assert_eq!(fixture.token().await.as_deref(), Some("SAPISID=renewed"));
}

#[tokio::test]
async fn a_request_against_another_source_leaves_the_active_one_alone() {
    let upstream = Arc::new(FakeUpstream::recovering_to(None));
    let fixture = signed_in(upstream.clone()).await;
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    let error = fixture
        .sources
        .recovering_for("elsewhere", || async {
            attempts.fetch_add(1, Ordering::SeqCst);
            Err::<(), _>(expired())
        })
        .await
        .expect_err("still expired");

    assert_eq!(error.code, ErrorCode::SourceAuthExpired);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(upstream.recoveries(), 0);
    assert_ne!(fixture.sources.status("yt"), Some(SourceState::AuthExpired));
}

#[tokio::test]
async fn a_session_recovered_unchanged_is_retried_without_being_stored_again() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some("SAPISID=leftover")));
    let fixture = signed_in(upstream.clone()).await;
    // The seeded server has no user id, so the first recovery stores one.
    let first = std::sync::atomic::AtomicUsize::new(0);
    request(&fixture, &first).await.expect("retried");
    let stored = fixture.db.load_server("yt").await.expect("load");
    assert!(stored.is_some_and(|server| server.user_id.is_some()));
    let mut events = fixture.sources.session.subscribe();
    let attempts = std::sync::atomic::AtomicUsize::new(0);

    request(&fixture, &attempts).await.expect("retried");

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    fixture
        .sources
        .session
        .emit_event(ApiEvent::NetworkStatus(NetworkStatus::default()));
    loop {
        match events.recv().await.expect("an event") {
            ApiEvent::LibraryInvalidated { table } => {
                assert_ne!(table, Table::Servers, "nothing was stored");
            }
            ApiEvent::NetworkStatus(_) => break,
            _ => continue,
        }
    }
}

#[tokio::test]
async fn concurrent_expired_requests_share_one_recovery() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    let fixture = signed_in(upstream.clone()).await;
    let counters: Vec<_> = (0..8)
        .map(|_| std::sync::atomic::AtomicUsize::new(0))
        .collect();

    let answers =
        futures_util::future::join_all(counters.iter().map(|attempts| request(&fixture, attempts)))
            .await;

    for answer in answers {
        assert_eq!(answer.expect("retried").as_deref(), Some(RENEWED));
    }
    assert_eq!(upstream.recoveries(), 1);
    for attempts in &counters {
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }
}

#[tokio::test]
async fn a_probe_that_finds_the_session_expired_recovers_it_and_probes_again() {
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(RENEWED)));
    upstream
        .validations
        .lock()
        .expect("script")
        .extend([AuthOutcome::Expired, AuthOutcome::Valid]);
    let fixture = signed_in(upstream.clone()).await;

    let state = fixture.sources.validate_source("yt").await.expect("probe");

    assert_eq!(state, SourceState::Online);
    assert_eq!(fixture.sources.status("yt"), Some(SourceState::Online));
    assert_eq!(upstream.recoveries(), 1);
    assert!(upstream.validations.lock().expect("script").is_empty());
    assert_eq!(fixture.token().await.as_deref(), Some(RENEWED));
}

#[tokio::test]
async fn a_probe_whose_recovery_fails_reports_the_session_expired() {
    let upstream = Arc::new(FakeUpstream::recovering_to(None));
    upstream
        .validations
        .lock()
        .expect("script")
        .extend([AuthOutcome::Expired, AuthOutcome::Valid]);
    let fixture = signed_in(upstream.clone()).await;

    let state = fixture.sources.validate_source("yt").await.expect("probe");

    assert_eq!(state, SourceState::AuthExpired);
    assert_eq!(fixture.sources.status("yt"), Some(SourceState::AuthExpired));
    assert_eq!(
        upstream.validations.lock().expect("script").len(),
        1,
        "not probed again without a recovered session"
    );
}

#[tokio::test]
async fn an_import_records_the_profile_it_came_from() {
    let fixture = signed_in(Arc::new(FakeUpstream::default())).await;
    let profile = "brave:/profiles/Default";
    let stored_profile = || async {
        let server = fixture
            .db
            .load_server("yt")
            .await
            .expect("load")
            .expect("server");
        let saved = fixture
            .sources
            .snapshot()
            .await
            .find_saved_server("yt")
            .cloned()
            .expect("saved");
        assert_eq!(saved.yt_profile, server.yt_profile);
        server.yt_profile
    };

    fixture
        .sources
        .store_import(
            "yt",
            profile,
            config::Browser::Brave,
            "SAPISID=imported".into(),
        )
        .await
        .expect("import");
    assert_eq!(stored_profile().await.as_deref(), Some(profile));

    fixture
        .sources
        .provision_credentials(CredentialProvision {
            server_id: "yt".into(),
            secret: "SAPISID=rotated".into(),
            user_id: None,
            browser: None,
        })
        .await
        .expect("rotate");
    assert_eq!(
        stored_profile().await.as_deref(),
        Some(profile),
        "a rotation keeps where the session came from"
    );

    fixture
        .sources
        .provision_credentials(CredentialProvision {
            server_id: "yt".into(),
            secret: "SAPISID=signed-in".into(),
            user_id: None,
            browser: Some(config::Browser::Brave.id().to_string()),
        })
        .await
        .expect("sign in");
    assert_eq!(
        stored_profile().await,
        None,
        "a browser sign-in is not an import"
    );
}

#[tokio::test]
async fn recovering_rotated_ytmusic_cookies_preserves_playback_and_queue() {
    let rotated = "SAPISID=initial-cookie; __Secure-1PSIDTS=rotated";
    let upstream = Arc::new(FakeUpstream::recovering_to(Some(rotated)));
    let fixture = signed_in(upstream).await;
    let account = server::ytmusic::derive_user_id("SAPISID=initial-cookie");
    fixture
        .sources
        .refresh_credentials(
            "yt",
            "SAPISID=leftover",
            "SAPISID=initial-cookie".into(),
            account.clone(),
        )
        .await
        .expect("seed credentials");
    fixture
        .sources
        .session
        .set_sources(fixture.sources.snapshot().await);
    let track = reader::Track {
        id: reader::TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: "dQw4w9WgXcQ".into(),
        },
        cover: None,
        album_id: String::new(),
        title: "Never Gonna Give You Up".into(),
        artist: "Rick Astley".into(),
        album: "Whenever You Need Somebody".into(),
        duration: 213,
        khz: 44,
        bitrate: 256,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: Vec::new(),
        artists: Vec::new(),
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    };
    fixture
        .sources
        .session
        .restore_queue(db::QueueSnapshot {
            version: 1,
            queue: vec![track],
            current_queue_index: 0,
            progress_secs: 1,
            ..Default::default()
        })
        .await
        .expect("seed queue");
    let session = &fixture.sources.session;
    session
        .player_command(api::PlayerCommand::Play)
        .await
        .expect("play");
    let before =
        crate::session::tests::wait_committed(&crate::LocalApi::new(session.clone())).await;
    assert_eq!(before.queue.length, 1);

    let attempts = std::sync::atomic::AtomicUsize::new(0);
    request(&fixture, &attempts).await.expect("recovered");

    let stored = fixture
        .db
        .load_server("yt")
        .await
        .expect("load")
        .expect("server");
    assert_eq!(stored.access_token.as_deref(), Some(rotated));
    assert_eq!(stored.user_id, account);
    let state = session.state();
    assert_eq!(state.phase, api::Phase::Playing);
    assert_eq!(
        state.intent, before.intent,
        "the same decoder keeps playing"
    );
    assert_eq!(state.queue, before.queue);
    assert_eq!(state.track, before.track);
}

/// Switching to anonymous keeps the old sign-in's row; rotating it would keep that session alive.
#[test]
fn an_anonymous_source_never_rotates_a_leftover_token() {
    assert_eq!(ytmusic_rotation(&youtube_music(true)), None);
    assert_eq!(
        ytmusic_rotation(&youtube_music(false)),
        Some(("SAPISID=leftover".into(), "yt".into()))
    );
}

struct NoTracks;

#[async_trait::async_trait]
impl crate::session::QueueMaterializer for NoTracks {
    async fn materialize(&self, _: &api::QueueContext) -> Result<Vec<reader::Track>, ApiError> {
        Ok(Vec::new())
    }
}

/// A caller told of a change reads it back straight away, so the session has to hold it by then.
fn reached_the_session(session: &SessionHandle, active: &config::Source) {
    assert_eq!(session.sources_watch().borrow().active, *active);
}

#[tokio::test]
async fn a_source_form_save_that_is_refused_says_why_by_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("sources.db")).await.expect("db");
    let config = Arc::new(ConfigService::new(
        database.clone(),
        dir.path().join("settings.toml"),
        config::Settings::default(),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player starts");
    let session = SessionHandle::spawn_with_player(
        Arc::new(NoTracks),
        player,
        crate::PlaybackServices::default(),
    );
    config.attach_session(session.clone());
    let service = SourceService::new(database, session.clone(), config, session.sources());

    let draft = |service: &str, name: &str, values: Vec<api::FieldValue>| api::SourceDraft {
        id: None,
        name: name.into(),
        service: service.into(),
        values,
        secrets: Vec::new(),
    };
    let folders = |paths: &[&str]| {
        vec![api::FieldValue::new(
            crate::services::DIRECTORIES,
            api::schema::encode_directories(
                &paths
                    .iter()
                    .map(|path| path.to_string())
                    .collect::<Vec<_>>(),
            ),
        )]
    };
    for (draft, reason) in [
        (
            draft(crate::services::FOLDERS, "Mine", folders(&[""])),
            ErrorReason::EmptySourceFolder,
        ),
        (
            draft(crate::services::FOLDERS, "Mine", folders(&[])),
            ErrorReason::SourceFolderRequired,
        ),
        (
            draft(crate::services::FOLDERS, " ", folders(&["/music"])),
            ErrorReason::SourceNameRequired,
        ),
        (
            draft(
                "jellyfin",
                "Jelly",
                vec![api::FieldValue::new(crate::services::URL, "jelly.local")],
            ),
            ErrorReason::InvalidServerUrl,
        ),
    ] {
        let error = service.upsert_source(draft).await.expect_err("refused");
        assert_eq!(error.reason, Some(reason), "{}", error.message);
        assert!(
            !error.message.contains("_"),
            "a key is no message: {}",
            error.message
        );
    }
}

#[tokio::test]
async fn a_switch_and_a_deleted_active_folder_source_are_stored_and_reach_the_session() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("sources.db")).await.expect("db");
    let mut seeded = config::Settings::default();
    seeded.library.local_sources.push(config::SavedLocalSource {
        id: "local:b".into(),
        name: "B".into(),
        directories: Vec::new(),
    });
    let settings_path = dir.path().join("settings.toml");
    config::store::save_settings(
        &settings_path,
        &seeded,
        &[config::SettingKey::Library(
            config::LibraryKey::LocalSources,
        )],
    )
    .expect("seed the settings file");
    let config = Arc::new(ConfigService::new(
        database.clone(),
        settings_path,
        seeded.clone(),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player starts");
    let session = SessionHandle::spawn_with_player(
        Arc::new(NoTracks),
        player,
        crate::PlaybackServices {
            settings: seeded,
            ..Default::default()
        },
    );
    config.attach_session(session.clone());
    let service = SourceService::new(
        database.clone(),
        session.clone(),
        config.clone(),
        session.sources(),
    );
    let b = config::Source::LocalLibrary("local:b".into());

    let local_b = b.clone();
    service
        .mutate(move |sources| sources.set_active_local(local_b))
        .await
        .expect("switch");
    reached_the_session(&session, &b);
    service.mutate(Sources::clear_active).await.expect("back");

    let info = service.switch_source("local:b").await.expect("switch");
    assert!(info.active);
    assert_eq!(
        info.settings
            .iter()
            .map(|field| field.config_key.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("local_sources")],
        "a pin on the folder sources locks this field"
    );
    assert_eq!(database.load_sources().await.expect("load").active, b);
    reached_the_session(&session, &b);

    service.delete_source("local:b").await.expect("delete");
    let fallback = config::Source::default();
    assert_eq!(
        database.load_sources().await.expect("load").active,
        fallback
    );
    assert!(
        !config
            .snapshot()
            .await
            .library
            .local_sources
            .iter()
            .any(|saved| saved.id == "local:b")
    );
    reached_the_session(&session, &fallback);
}

mod network_down {
    use super::*;

    /// YouTube Music active, beside a default folder library that holds a track.
    async fn with_local_music(upstream: Arc<FakeUpstream>, settings: config::Settings) -> Fixture {
        let fixture = signed_in_with(upstream, settings).await;
        let song = reader::Track {
            id: reader::TrackId::Local("/music/song.flac".into()),
            cover: None,
            album_id: String::new(),
            title: "Song".into(),
            artist: "Ada".into(),
            album: String::new(),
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
            credits: Vec::new(),
            artists: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        };
        fixture
            .db
            .upsert_tracks(&config::Source::default(), &[song])
            .await
            .expect("a local track");
        fixture
    }

    fn scripted(verdicts: &[Verdict]) -> Arc<FakeUpstream> {
        let upstream = FakeUpstream::default();
        upstream
            .internet
            .lock()
            .expect("script")
            .extend(verdicts.iter().copied());
        Arc::new(upstream)
    }

    fn asks(upstream: &FakeUpstream) -> usize {
        upstream.internet_asks.load(Ordering::SeqCst)
    }

    async fn active(fixture: &Fixture) -> config::Source {
        fixture.sources.snapshot().await.active.clone()
    }

    fn down(left: Option<&str>) -> NetworkStatus {
        NetworkStatus {
            internet_down: true,
            left_source: left.map(str::to_string),
            offline_mode: OfflineMode::Off,
        }
    }

    #[tokio::test]
    async fn the_internet_going_down_moves_to_the_default_folder_library() {
        let upstream = scripted(&[Verdict::Down]);
        let fixture = with_local_music(upstream.clone(), config::Settings::default()).await;
        let mut events = fixture.sources.session.subscribe();

        assert_eq!(fixture.sources.check_network(false).await, Verdict::Down);

        assert_eq!(active(&fixture).await, config::Source::default());
        assert_eq!(fixture.sources.network_status(), down(Some("yt")));
        let published = loop {
            match events.recv().await.expect("an event") {
                ApiEvent::NetworkStatus(status) => break status,
                _ => continue,
            }
        };
        assert_eq!(published, down(Some("yt")));
    }

    #[tokio::test]
    async fn with_no_source_that_works_offline_the_active_one_stays() {
        // The default folder library is there, but holds nothing to play.
        let fixture = signed_in_with(scripted(&[Verdict::Down]), config::Settings::default()).await;

        fixture.sources.check_network(false).await;

        assert_eq!(active(&fixture).await, config::Source::Server("yt".into()));
        let automatic = NetworkStatus {
            offline_mode: OfflineMode::Automatic,
            ..down(None)
        };
        assert_eq!(fixture.sources.network_status(), automatic);
        assert!(fixture.sources.session.offline().offline_mode());
    }

    #[tokio::test]
    async fn a_switch_to_a_source_that_needs_the_internet_is_refused_while_it_is_down() {
        let upstream = scripted(&[Verdict::Down]);
        let fixture = with_local_music(upstream.clone(), config::Settings::default()).await;
        fixture.sources.check_network(false).await;

        let refused = fixture
            .sources
            .switch_source("yt")
            .await
            .expect_err("the internet is down");

        assert_eq!(refused.reason, Some(ErrorReason::NetworkDown));
        assert_eq!(refused.code, ErrorCode::SourceUnreachable);
        assert_eq!(asks(&upstream), 1, "the recent check still stands");
        assert_eq!(active(&fixture).await, config::Source::default());
        fixture
            .sources
            .switch_source(config::DEFAULT_LOCAL_ID)
            .await
            .expect("a folder library works without it");
    }

    #[tokio::test]
    async fn the_internet_coming_back_is_published_and_nothing_switches_back() {
        let upstream = scripted(&[Verdict::Down, Verdict::Up]);
        let fixture = with_local_music(upstream.clone(), config::Settings::default()).await;
        let mut events = fixture.sources.session.subscribe();
        fixture.sources.check_network(false).await;

        assert_eq!(fixture.sources.check_network(true).await, Verdict::Up);

        let back = NetworkStatus {
            internet_down: false,
            left_source: Some("yt".into()),
            offline_mode: OfflineMode::Off,
        };
        assert_eq!(fixture.sources.network_status(), back);
        assert_eq!(active(&fixture).await, config::Source::default());
        let published = loop {
            match events.recv().await.expect("an event") {
                ApiEvent::NetworkStatus(status) if !status.internet_down => break status,
                _ => continue,
            }
        };
        assert_eq!(published, back, "the source to offer back stays");

        fixture
            .sources
            .switch_source("yt")
            .await
            .expect("online again");
        assert_eq!(fixture.sources.network_status(), NetworkStatus::default());
    }

    #[tokio::test]
    async fn failures_share_one_spaced_check() {
        let upstream = scripted(&[Verdict::Up]);
        let fixture = signed_in(upstream.clone()).await;

        let (a, b) = tokio::join!(
            fixture.sources.check_network(false),
            fixture.sources.check_network(false)
        );
        fixture.sources.check_network(false).await;

        assert_eq!((a, b), (Verdict::Up, Verdict::Up));
        assert_eq!(asks(&upstream), 1);
        assert_eq!(fixture.sources.network_status(), NetworkStatus::default());
    }

    #[tokio::test]
    async fn an_empty_check_list_asks_nothing_and_leaves_a_failure_plain_offline() {
        let mut settings = config::Settings::default();
        settings.system.connectivity_check_urls.clear();
        let upstream = scripted(&[Verdict::Down]);
        let fixture = with_local_music(upstream.clone(), settings).await;

        assert_eq!(
            fixture.sources.check_network(false).await,
            Verdict::Unchecked
        );

        assert_eq!(asks(&upstream), 0);
        assert_eq!(fixture.sources.network_status(), NetworkStatus::default());
        assert_eq!(active(&fixture).await, config::Source::Server("yt".into()));
    }

    #[tokio::test]
    async fn a_source_that_stops_answering_starts_the_check() {
        let upstream = scripted(&[Verdict::Down]);
        upstream
            .validations
            .lock()
            .expect("script")
            .push_back(AuthOutcome::Unreachable);
        let fixture = with_local_music(upstream.clone(), config::Settings::default()).await;
        let mut events = fixture.sources.session.subscribe();

        let state = fixture.sources.validate_source("yt").await.expect("probe");

        assert_eq!(state, SourceState::Offline);
        let published = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(ApiEvent::NetworkStatus(status)) = events.recv().await {
                    break status;
                }
            }
        })
        .await
        .expect("the check ran");
        assert_eq!(published, down(Some("yt")));
        assert_eq!(asks(&upstream), 1);
    }

    fn mode(fixture: &Fixture) -> OfflineMode {
        fixture.sources.network_status().offline_mode
    }

    #[tokio::test]
    async fn an_automatic_offline_mode_outlasts_the_outage_until_someone_leaves_it() {
        let upstream = scripted(&[Verdict::Down, Verdict::Up]);
        let fixture = signed_in_with(upstream, config::Settings::default()).await;
        let mut events = fixture.sources.session.subscribe();
        fixture.sources.check_network(false).await;
        assert_eq!(mode(&fixture), OfflineMode::Automatic);

        assert_eq!(fixture.sources.check_network(true).await, Verdict::Up);

        let back = fixture.sources.network_status();
        assert!(!back.internet_down);
        assert_eq!(
            back.offline_mode,
            OfflineMode::Automatic,
            "a frontend offers to leave"
        );
        assert!(fixture.sources.session.offline().offline_mode());
        let left = fixture.sources.set_offline(false);
        assert_eq!(left, NetworkStatus::default());
        assert!(!fixture.sources.session.offline().offline_mode());
        let mut invalidated = Vec::new();
        let published = loop {
            match events.recv().await.expect("an event") {
                ApiEvent::LibraryInvalidated { table } => invalidated.push(table),
                ApiEvent::NetworkStatus(status) if status.offline_mode == OfflineMode::Off => {
                    break status;
                }
                _ => continue,
            }
        };
        assert_eq!(published, NetworkStatus::default());
        assert!(invalidated.contains(&Table::Tracks), "{invalidated:?}");
    }

    #[tokio::test]
    async fn an_offline_mode_someone_asked_for_stays_through_the_internet_coming_back() {
        let upstream = scripted(&[Verdict::Down, Verdict::Up]);
        let fixture = with_local_music(upstream, config::Settings::default()).await;

        let status = fixture.sources.set_offline(true);
        assert_eq!(status.offline_mode, OfflineMode::Requested);
        assert!(fixture.sources.session.offline().offline_mode());
        fixture.sources.check_network(false).await;
        fixture.sources.check_network(true).await;

        assert_eq!(mode(&fixture), OfflineMode::Requested);
        assert_eq!(
            fixture.sources.set_offline(false).offline_mode,
            OfflineMode::Off
        );
    }

    #[tokio::test]
    async fn someone_using_the_app_while_it_is_down_brings_the_recheck_forward() {
        let upstream = scripted(&[Verdict::Down, Verdict::Up]);
        let fixture = with_local_music(upstream.clone(), config::Settings::default()).await;
        fixture.sources.check_network(false).await;

        fixture.sources.check_network_soon();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(asks(&upstream), 1, "a check this recent still stands");

        tokio::time::sleep(network::NUDGE_SPACING).await;
        let mut events = fixture.sources.session.subscribe();
        fixture.sources.check_network_soon();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(ApiEvent::NetworkStatus(status)) = events.recv().await
                    && !status.internet_down
                {
                    break;
                }
            }
        })
        .await
        .expect("the internet is back without waiting for the scheduled recheck");
        assert_eq!(asks(&upstream), 2);

        fixture.sources.check_network_soon();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(asks(&upstream), 2, "with the internet up nothing is asked");
    }

    #[tokio::test]
    async fn each_source_says_whether_it_works_without_the_internet() {
        let fixture = signed_in(scripted(&[])).await;
        let sources = fixture.sources.sources().await.expect("sources");
        let works_offline = |id: &str| {
            sources
                .iter()
                .find(|source| source.id == id)
                .map(|source| source.works_offline)
        };
        assert_eq!(works_offline(config::DEFAULT_LOCAL_ID), Some(true));
        assert_eq!(works_offline("yt"), Some(false));
    }

    #[tokio::test]
    async fn a_move_to_the_folder_library_is_no_offline_mode() {
        let fixture =
            with_local_music(scripted(&[Verdict::Down]), config::Settings::default()).await;

        fixture.sources.check_network(false).await;

        assert_eq!(mode(&fixture), OfflineMode::Off);
        assert!(!fixture.sources.session.offline().offline_mode());
    }
}
