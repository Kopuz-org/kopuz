//! Contract tests: the same assertions run through `LocalApi` (in-process)
//! and `GrpcApi` (over a real tonic server and its Subscribe stream), proving
//! the two transports cannot drift. This is the parity mechanism the split
//! relies on.

use std::io::Cursor;

use std::sync::Arc;

use std::time::{Duration, Instant};

use api::{
    ApiError, ApiEvent, ErrorCode, Intent, KopuzApi, LoopMode, Page, Phase, PlayerCommand,
    PlayerState, QueueContext, QueueEdit, QueueMode, SetQueueRequest, TrackFilter, prelude::*,
};

use daemon::session::FactoryOverride;

use daemon::{
    ConfigService, FavoritesService, JobRunner, LibraryService, LocalApi, PlaybackServices,
    QueueMaterializer, SessionHandle,
};

use player::engine::{NullSink, SourceFactory};

use player::player::Player;

use reader::Track;

struct StubLibrary;

#[async_trait::async_trait]
impl QueueMaterializer for StubLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        match context {
            QueueContext::Tracks { keys } => Ok(keys
                .iter()
                .filter(|key| !key.contains("nope"))
                .map(|key| track(key))
                .collect()),
            // An id that says it is unknown or unsaved resolves to nothing, as a source would refuse it.
            QueueContext::Album { id } | QueueContext::Playlist { id }
                if id.contains("unknown") || id.contains("unsaved") =>
            {
                Err(ApiError::not_found("the stub holds no such container"))
            }
            // Any other context resolves to two tracks named after its album, playlist or station.
            QueueContext::Album { id } | QueueContext::Playlist { id } => Ok(vec![
                track(&format!("/lib/{id}-0")),
                track(&format!("/lib/{id}-1")),
            ]),
            QueueContext::Radio { station_id, .. } => Ok(vec![
                track(&format!("/lib/{station_id}-0")),
                track(&format!("/lib/{station_id}-1")),
            ]),
            _ => Err(ApiError::unsupported("stub resolves raw tracks only")),
        }
    }

    // A mix answers with the basis the stub's source claims.
    async fn materialize_queue(
        &self,
        context: &QueueContext,
    ) -> Result<server::source::RadioPage, ApiError> {
        let QueueContext::MixRadio { keys } = context else {
            return Ok(server::source::RadioPage::last(
                self.materialize(context).await?,
            ));
        };
        Ok(server::source::RadioPage {
            tracks: keys.iter().map(|key| track(key)).collect(),
            more: None,
            basis: Some(server::source::MixBasis::Metadata),
        })
    }
}

fn track(key: &str) -> Track {
    if key.starts_with("ytm-song:") {
        return music_video_pair(key);
    }
    Track {
        id: reader::models::TrackId::Local(std::path::PathBuf::from(key)),
        cover: None,
        album_id: String::new(),
        title: key.to_string(),
        artist: String::new(),
        album: String::new(),
        duration: 6,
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
        artists: vec![],
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits: vec![],
        explicit: false,
        plays: None,
    }
}

/// A song paired with its music video, which opens on a second of intro.
fn music_video_pair(key: &str) -> Track {
    let mut song = track("/stand-in.wav");
    song.id = reader::models::TrackId::Server {
        service: config::MusicService::YtMusic,
        item_id: key.to_string(),
    };
    song.title = key.to_string();
    song.counterpart = Some(Box::new(reader::Counterpart {
        item_id: format!("{key}-video"),
        video: true,
        duration_ms: Some(7_000),
        segments: vec![reader::SharedSegment {
            start_ms: 0,
            counterpart_start_ms: 1_000,
            duration_ms: 6_000,
        }],
    }));
    song
}

fn wav_bytes(seconds: u64) -> Vec<u8> {
    let sample_rate: u32 = 44_100;
    let channels: usize = 2;
    let frames = seconds as usize * sample_rate as usize;
    let data_len = frames * channels * 2;
    let mut bytes = Vec::with_capacity(44 + data_len);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(channels as u16).to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&((channels * 2) as u16).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
    bytes.resize(44 + data_len, 0);
    bytes
}

fn wav_factory(seconds: u64) -> SourceFactory {
    let bytes = wav_bytes(seconds);
    Box::new(move || Ok(player::decoder::from_stream(Cursor::new(bytes))))
}

struct Pair {
    local: LocalApi,
    wire: client::GrpcApi,
    tcp: client::GrpcApi,
    tcp_address: String,
    jobs: Arc<JobRunner>,
    config_service: Arc<ConfigService>,
    library: Arc<LibraryService>,
    favorites: Arc<FavoritesService>,
    playlists: Arc<daemon::PlaylistService>,
    sources: Arc<daemon::SourceService>,
    database: db::Db,
    session: SessionHandle,
    _dir: tempfile::TempDir,
}

async fn spawn_pair() -> Pair {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("contract.db"))
        .await
        .expect("db init");
    let seeded: Vec<Track> = ["/lib/seed-0.flac", "/lib/seed-1.flac"]
        .iter()
        .map(|key| track(key))
        .collect();
    database
        .upsert_tracks(&config::Source::default(), &seeded)
        .await
        .expect("seed tracks");
    // No test may ask the real internet whether it is there; one that needs a check names its own address.
    let quiet = config::Settings {
        system: config::System {
            connectivity_check_urls: Vec::new(),
            ..config::System::default()
        },
        ..config::Settings::default()
    };
    let config_service = Arc::new(ConfigService::new(
        database.clone(),
        dir.path().join("settings.toml"),
        quiet,
    ));
    let credentials = daemon::CredentialStore::load(&database)
        .await
        .expect("credentials");
    let library = Arc::new(LibraryService::new(
        database.clone(),
        config::Source::default(),
        Arc::new(radio::registry::StationRegistry::default()),
        dir.path().join("covers"),
    ));
    let player = Player::try_with_sink(Box::new(NullSink::new())).expect("headless player starts");
    let provider: FactoryOverride = Arc::new(|_| Some(wav_factory(6)));
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices::default(),
        provider,
    );
    library.attach_session(session.clone());
    config_service.attach_session(session.clone());
    let jobs = Arc::new(JobRunner::new(session.clone()));
    let favorites = FavoritesService::new(database.clone(), session.clone());
    let artwork = daemon::ArtworkService::new(
        database.clone(),
        session.clone(),
        dir.path().join("artwork"),
    );
    let playlists = daemon::PlaylistService::new(database.clone(), session.clone());
    let mutations = daemon::MutationService::new(
        database.clone(),
        session.clone(),
        dir.path().join("uploads"),
    );
    let downloads = daemon::DownloadsService::new(
        database.clone(),
        session.clone(),
        dir.path().join("offline"),
    );
    let sources = daemon::SourceService::new(
        database.clone(),
        session.clone(),
        config_service.clone(),
        session.sources(),
    );
    sources.watch_active(session.sources_watch());
    let presence_pause = daemon::PresencePause::load(&database)
        .await
        .expect("presence pause");
    let integrations =
        daemon::IntegrationService::new(config_service.clone(), credentials, presence_pause);
    let downloader =
        daemon::UrlDownloadService::new(database.clone(), config_service.clone(), sources.clone());
    let prefs = daemon::PrefsService::new(database.clone(), session.clone());
    let catalog = daemon::CatalogService::new(database.clone(), session.clone(), library.clone());
    let build_api = |session: SessionHandle| {
        LocalApi::new(session)
            .with_config(config_service.clone())
            .with_catalog(catalog.clone())
            .with_prefs(prefs.clone())
            .with_library(library.clone())
            .with_jobs(jobs.clone())
            .with_favorites(favorites.clone())
            .with_artwork(artwork.clone())
            .with_playlists(playlists.clone())
            .with_mutations(mutations.clone())
            .with_sources(sources.clone())
            .with_integrations(integrations.clone())
            .with_downloads(downloads.clone())
            .with_downloader(downloader.clone())
    };
    let state = Arc::new(kopuzd::GrpcState {
        api: Arc::new(build_api(session.clone())),
        artwork: Some(artwork.clone()),
        session: session.clone(),
        started: Instant::now(),
        clients: Default::default(),
        updater: None,
    });
    let socket = dir.path().join("kopuzd.sock");
    let listener = kopuzd::bind_socket(&socket).expect("bind socket");
    tokio::spawn(kopuzd::serve(listener, state.clone()));
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let tcp_address = tcp.local_addr().expect("bound address").to_string();
    tokio::spawn(kopuzd::serve_tcp(tcp, state));
    Pair {
        local: build_api(session.clone()),
        wire: client::GrpcApi::new(&socket).expect("wire client"),
        tcp: client::GrpcApi::connect_tcp(&tcp_address).expect("tcp client"),
        tcp_address,
        jobs,
        config_service,
        library,
        favorites,
        playlists,
        sources,
        database,
        session,
        _dir: dir,
    }
}

/// How many times the mock locker was asked to add track 5 to album 7.
static CLIPPSLY_ALBUM_ADDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

async fn clippsly_pair() -> (Pair, String, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let pair = spawn_pair().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let source = pair
        .local
        .upsert_source(api::SourceDraft {
            name: "Test locker".into(),
            service: "clippsly".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    pair.sources
        .mutate(|sources| {
            sources
                .servers
                .iter_mut()
                .find(|row| row.id == source.id)
                .unwrap()
                .url = address;
        })
        .await
        .unwrap();
    pair.database
        .set_server_credentials(&source.id, Some("mock-password"), Some("42"))
        .await
        .unwrap();
    let server = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut data = Vec::new();
            let end = loop {
                let mut buffer = [0; 16384];
                let length = socket.read(&mut buffer).await.unwrap();
                assert!(length > 0);
                data.extend_from_slice(&buffer[..length]);
                if let Some(end) = data.windows(4).position(|part| part == b"\r\n\r\n") {
                    break end + 4;
                }
            };
            let headers = String::from_utf8(data[..end].to_vec()).unwrap();
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer mock-password")
            );
            let length = headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
                .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                .unwrap_or(0);
            while data.len() < end + length {
                let mut buffer = [0; 16384];
                let read = socket.read(&mut buffer).await.unwrap();
                assert!(read > 0);
                data.extend_from_slice(&buffer[..read]);
            }
            let body = if headers.starts_with("GET /v1/account/storage ") {
                r#"{"track_count":1,"used_bytes":10,"quota_bytes":10000000,"quota_remaining_bytes":9999990}"#
            } else if headers.starts_with("POST /v1/upload/album ") {
                let body = &data[end..end + length];
                let holds = |part: &[u8]| body.windows(part.len()).any(|window| window == part);
                assert!(holds(b"name=\"album_title\"\r\n\r\nNew album\r\n"));
                assert!(holds(b"name=\"artist\"\r\n\r\nAda\r\n"));
                assert!(holds(b"name=\"files[]\"; filename=\"one.flac\""));
                assert!(holds(b"name=\"files[]\"; filename=\"two.flac\""));
                assert!(length > 2 * 1024 * 1024);
                r#"{"success":true}"#
            } else if headers.starts_with("POST /v1/upload ") {
                assert!(length > 4 * 1024 * 1024);
                r#"{"success":true,"track_id":5}"#
            } else if headers.starts_with("GET /v1/library/albums ") {
                r#"{"albums":[{"id":7,"title":"Hits","artist":"Ada"},{"id":"singles","title":"Singles"}]}"#
            } else if headers.starts_with("POST /v1/albums/7/tracks ") {
                assert_eq!(&data[end..end + length], br#"{"track_ids":[5]}"#);
                CLIPPSLY_ALBUM_ADDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                r#"{"success":true}"#
            } else {
                panic!("unexpected mock request: {headers}")
            };
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        }
    });
    (pair, source.id, server)
}

async fn panicking_job() -> Result<(), ApiError> {
    panic!("intentional test panic")
}

async fn wait_job(api: &dyn KopuzApi, kind: api::JobKind) -> api::JobStatus {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let jobs = api.jobs().await.expect("jobs");
            if let Some(status) = jobs.into_iter().find(|status| status.kind == kind) {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the job shows up")
}

async fn all_jobs_settled(api: &dyn KopuzApi) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let jobs = api.jobs().await.expect("jobs");
            if jobs.iter().all(|job| job.state != api::JobState::Running) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("jobs settle");
}

const SYNC_INTERVAL: config::SettingKey =
    config::SettingKey::Library(config::LibraryKey::SyncIntervalMinutes);

async fn activate_jellyfin(pair: &Pair, minutes: u32) {
    pair.config_service
        .mutate_state(&[SYNC_INTERVAL], move |config| {
            config.library.sync_interval_minutes = minutes;
        })
        .await
        .expect("config saved");
    pair.sources
        .mutate(|sources| {
            sources.server = Some(config::MusicServer {
                name: "unreachable".into(),
                url: "http://127.0.0.1:9".into(),
                access_token: Some("token".into()),
                user_id: Some("user".into()),
                id: Some("srv-1".into()),
                ..Default::default()
            });
            sources.active = config::Source::Server("srv-1".into());
        })
        .await
        .expect("sources saved");
}

fn spawn_auto_sync(pair: &Pair) {
    daemon::auto_sync::spawn(
        pair.database.clone(),
        pair.jobs.clone(),
        pair.library.clone(),
        pair.playlists.clone(),
        pair.favorites.clone(),
        pair.session.settings_watch(),
        pair.session.sources_watch(),
    );
}

fn replace(keys: &[&str]) -> SetQueueRequest {
    SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::Tracks {
            keys: keys.iter().map(|key| (*key).to_string()).collect(),
        },
        start_index: Some(0),
        shuffle: None,
    }
}

async fn wait_state(
    api: &dyn KopuzApi,
    description: &str,
    predicate: impl Fn(&PlayerState) -> bool,
) -> PlayerState {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let state = api.player_state().await.expect("player state");
        if predicate(&state) {
            return state;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {description}: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Wall-clock and anchor fields differ between the two reads by nature;
/// everything else must match bit for bit.
fn normalized(mut state: PlayerState) -> PlayerState {
    state.now_ms = 0;
    state.position = None;
    state
}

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

fn pref(key: &str, value: Option<&str>) -> api::PrefEntry {
    api::PrefEntry {
        key: key.into(),
        value: value.map(Into::into),
    }
}

fn stored(key: &str, value: &str) -> api::FrontendPref {
    api::FrontendPref {
        key: key.into(),
        value: value.into(),
    }
}

async fn next_prefs_event(
    events: &mut tokio::sync::broadcast::Receiver<ApiEvent>,
) -> (String, Vec<String>) {
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(ApiEvent::FrontendPrefsChanged { frontend, keys }) = events.recv().await {
                break (frontend, keys);
            }
        }
    })
    .await
    .expect("prefs-changed event")
}

/// Scan the library and wait for the job to finish.
async fn run_scan(pair: &Pair) {
    let job = pair
        .wire
        .start_job(api::JobKind::Scan)
        .await
        .expect("start scan");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let jobs = pair.local.jobs().await.expect("jobs");
        let status = jobs
            .iter()
            .find(|status| status.id == job.job_id)
            .expect("job listed");
        match status.state {
            api::JobState::Running => {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "scan timed out: {status:?}"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            api::JobState::Finished => return,
            other => panic!("scan ended as {other:?}: {status:?}"),
        }
    }
}

/// The library's artist names and album titles, sorted.
async fn shelves(api: &dyn KopuzApi) -> (Vec<String>, Vec<String>) {
    let mut artists: Vec<String> = api
        .artists(api::ArtistQuery::default(), Page::default())
        .await
        .expect("artists")
        .artists
        .into_iter()
        .map(|artist| artist.name)
        .collect();
    let mut albums: Vec<String> = api
        .albums(api::AlbumQuery::default(), Page::default())
        .await
        .expect("albums")
        .albums
        .into_iter()
        .map(|album| album.title)
        .collect();
    artists.sort();
    albums.sort();
    (artists, albums)
}

#[path = "contract/core.rs"]
mod core;
#[path = "contract/library.rs"]
mod library;
#[path = "contract/queue.rs"]
mod queue;
