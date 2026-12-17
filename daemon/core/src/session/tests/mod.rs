//! Session behavior tests: engine races, queue edits, persistence,
//! recording, and the replay ring, all over a fake sink.

use std::collections::HashMap;

use std::io::Cursor;

use std::sync::atomic::{AtomicUsize, Ordering};

use std::sync::{Condvar, Mutex};

use api::prelude::*;

use api::{ErrorCode, LoopMode, TrackKind};

use futures_util::StreamExt;

use player::engine::{AudioSink, DataCallback, DataCallbackFactory, SinkConfig};

use super::*;

use crate::wire::track_info;

mod ahead;

const TEST_CONFIG: SinkConfig = SinkConfig {
    channels: 2,
    sample_rate: 44_100,
};

#[derive(Default)]
struct FakeSinkState {
    callback: Option<DataCallback>,
    config: Option<SinkConfig>,
    playing: bool,
    pause_calls: usize,
}

#[derive(Clone, Default)]
struct FakeSinkHandle(Arc<Mutex<FakeSinkState>>);

impl FakeSinkHandle {
    fn pull(&self, samples: usize) -> Vec<f32> {
        let mut output = vec![0.0; samples];
        let mut state = self.0.lock().expect("sink lock");
        if state.playing
            && let Some(callback) = state.callback.as_mut()
        {
            callback(&mut output);
        }
        output
    }

    fn pause_calls(&self) -> usize {
        self.0.lock().expect("sink lock").pause_calls
    }
}

struct FakeSink(FakeSinkHandle);

impl AudioSink for FakeSink {
    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        Ok(SinkConfig {
            channels: TEST_CONFIG.channels,
            sample_rate: desired_sample_rate.unwrap_or(TEST_CONFIG.sample_rate),
        })
    }

    fn open(
        &mut self,
        _desired_sample_rate: Option<u32>,
        make_callback: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let callback = make_callback(TEST_CONFIG);
        let mut state = self.0.0.lock().expect("sink lock");
        state.callback = Some(callback);
        state.config = Some(TEST_CONFIG);
        state.playing = true;
        Ok(TEST_CONFIG)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.0.0.lock().expect("sink lock").config
    }

    fn play(&mut self) -> Result<(), String> {
        self.0.0.lock().expect("sink lock").playing = true;
        Ok(())
    }

    fn pause(&mut self) {
        let mut state = self.0.0.lock().expect("sink lock");
        state.playing = false;
        state.pause_calls += 1;
    }

    fn close(&mut self) {
        let mut state = self.0.0.lock().expect("sink lock");
        state.callback = None;
        state.config = None;
        state.playing = false;
    }
}

struct StubLibrary;

#[async_trait::async_trait]
impl QueueMaterializer for StubLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        match context {
            QueueContext::Tracks { keys } => Ok(keys.iter().map(test_track).collect()),
            // A source answers with the seed among its mix.
            QueueContext::TrackRadio { key } => Ok([
                key.as_str(),
                "radio-short-1",
                "radio-short-explicit-2",
                "radio-short-3",
            ]
            .iter()
            .map(|key| test_track(&key.to_string()))
            .collect()),
            container => {
                let name = match container {
                    QueueContext::Album { id }
                    | QueueContext::Playlist { id }
                    | QueueContext::PlaylistRadio { id }
                    | QueueContext::AlbumRadio { id } => id.clone(),
                    QueueContext::Artist { artist } | QueueContext::ArtistRadio { artist } => {
                        artist.clone()
                    }
                    QueueContext::Genre { name } => name.clone(),
                    QueueContext::Radio { station_id, .. } => station_id.clone(),
                    QueueContext::TrackRadio { key } => key.clone(),
                    QueueContext::Filter { .. }
                    | QueueContext::Tracks { .. }
                    | QueueContext::MixRadio { .. }
                    | QueueContext::SonicPath { .. } => "filter".into(),
                };
                // A container named "empty" has nothing in it.
                if name == "empty" {
                    return Ok(Vec::new());
                }
                Ok([format!("{name}-0"), format!("{name}-1")]
                    .iter()
                    .map(test_track)
                    .collect())
            }
        }
    }
}

fn test_track(key: &String) -> Track {
    let duration = if key.starts_with("radio:") {
        u64::MAX
    } else if key.contains("short") {
        1
    } else if key.contains("long") {
        60
    } else {
        6
    };
    Track {
        id: if key.starts_with("unavailable-server:") {
            reader::models::TrackId::Server {
                service: config::MusicService::Jellyfin,
                item_id: key.clone(),
            }
        } else if key.starts_with("ytm-") {
            reader::models::TrackId::Server {
                service: config::MusicService::YtMusic,
                item_id: key.clone(),
            }
        } else if let Some(item_id) = key.strip_prefix("spotify:") {
            reader::models::TrackId::Server {
                service: config::MusicService::Spotify,
                item_id: item_id.to_string(),
            }
        } else if let Some(item_id) = key.strip_prefix("smb:") {
            reader::models::TrackId::Server {
                service: config::MusicService::Smb,
                item_id: item_id.to_string(),
            }
        } else {
            reader::models::TrackId::Local(PathBuf::from(key))
        },
        cover: None,
        album_id: String::new(),
        title: key.clone(),
        artist: String::new(),
        album: String::new(),
        duration,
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
        credits: if key.contains("credited") {
            vec![reader::models::ArtistCredit::linked("Ada", "ar-ada")]
        } else {
            Vec::new()
        },
        artists: vec![],
        replay_gain: config::ReplayGainInfo::default(),
        explicit: key.contains("explicit"),
        plays: None,
        counterpart: key
            .starts_with("ytm-song:")
            .then(|| Box::new(music_video_of(key))),
    }
}

/// A video whose first second is an intro the song does not have.
fn music_video_of(key: &str) -> reader::Counterpart {
    reader::Counterpart {
        item_id: format!("{key}-video"),
        video: true,
        duration_ms: Some(7_000),
        segments: vec![reader::SharedSegment {
            start_ms: 0,
            counterpart_start_ms: 1_000,
            duration_ms: 6_000,
        }],
    }
}

fn wav_bytes(seconds: u64) -> Vec<u8> {
    let frames = seconds as usize * TEST_CONFIG.sample_rate as usize;
    let data_len = frames * TEST_CONFIG.channels * 2;
    let mut bytes = Vec::with_capacity(44 + data_len);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(TEST_CONFIG.channels as u16).to_le_bytes());
    bytes.extend_from_slice(&TEST_CONFIG.sample_rate.to_le_bytes());
    bytes.extend_from_slice(
        &(TEST_CONFIG.sample_rate * TEST_CONFIG.channels as u32 * 2).to_le_bytes(),
    );
    bytes.extend_from_slice(&((TEST_CONFIG.channels * 2) as u16).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
    for frame in 0..frames {
        let sample = (((frame % 100) as i16) + 1) * 100;
        for _ in 0..TEST_CONFIG.channels {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
    }
    bytes
}

pub(crate) fn wav_factory(seconds: u64) -> SourceFactory {
    let bytes = wav_bytes(seconds);
    Box::new(move || Ok(player::decoder::from_stream(Cursor::new(bytes))))
}

fn gated_factory(seconds: u64, gate: Arc<(Mutex<bool>, Condvar)>) -> SourceFactory {
    let bytes = wav_bytes(seconds);
    Box::new(move || {
        let (lock, ready) = &*gate;
        let mut blocked = lock.lock().expect("gate lock");
        while *blocked {
            blocked = ready.wait(blocked).expect("gate wait");
        }
        drop(blocked);
        Ok(player::decoder::from_stream(Cursor::new(bytes)))
    })
}

fn gated_failing_factory(gate: Arc<(Mutex<bool>, Condvar)>) -> SourceFactory {
    Box::new(move || {
        let (lock, ready) = &*gate;
        let mut blocked = lock.lock().expect("gate lock");
        while *blocked {
            blocked = ready.wait(blocked).expect("gate wait");
        }
        Err(std::io::Error::other("synthetic source failure"))
    })
}

struct Harness {
    api: LocalApi,
    sink: FakeSinkHandle,
    engine_events: mpsc::UnboundedReceiver<EngineEvent>,
}

fn harness(configure: impl FnOnce(&mut config::Settings)) -> Harness {
    harness_with_provider(
        configure,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    )
}

fn harness_with_provider(
    configure: impl FnOnce(&mut config::Settings),
    provider: FactoryOverride,
) -> Harness {
    harness_with_services(configure, provider, None)
}

fn harness_with_services(
    configure: impl FnOnce(&mut config::Settings),
    provider: FactoryOverride,
    recorder: Option<Arc<dyn PlaybackRecorder>>,
) -> Harness {
    let mut services = PlaybackServices {
        recorder,
        ..Default::default()
    };
    services.settings.playback.crossfade_seconds = 0;
    configure(&mut services.settings);
    spawn_harness(services, provider)
}

fn harness_at_volume(volume: f32, muted: bool) -> Harness {
    let mut services = PlaybackServices {
        volume,
        muted,
        ..Default::default()
    };
    services.settings.playback.crossfade_seconds = 0;
    spawn_harness(
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    )
}

fn spawn_harness(services: PlaybackServices, provider: FactoryOverride) -> Harness {
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let engine_events = player.subscribe();
    let session =
        SessionHandle::spawn_with_factory(Arc::new(StubLibrary), player, services, provider);
    Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    }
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

fn replay_gain_harness(provider: FactoryOverride) -> Harness {
    struct GainLibrary;
    #[async_trait::async_trait]
    impl QueueMaterializer for GainLibrary {
        async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
            let mut tracks = StubLibrary.materialize(context).await?;
            for track in &mut tracks {
                track.album_id = "album".into();
                track.replay_gain = config::ReplayGainInfo {
                    track_gain_db: Some(-6.0),
                    album_gain_db: Some(-12.0),
                    ..Default::default()
                };
            }
            Ok(tracks)
        }
    }
    let sink = FakeSinkHandle::default();
    let player = Player::try_with_sink(Box::new(FakeSink(sink.clone()))).unwrap();
    let engine_events = player.subscribe();
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    services.settings.playback.replay_gain.mode = config::ReplayGainMode::Auto;
    let session =
        SessionHandle::spawn_with_factory(Arc::new(GainLibrary), player, services, provider);
    Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    }
}

async fn wait_replay_gain(harness: &Harness, db: f32) {
    let expected = (10_000.0 / 32_768.0) * 10.0_f32.powf(db / 20.0);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let peak = harness
            .sink
            .pull(1024)
            .into_iter()
            .fold(0.0_f32, |p, s| p.max(s.abs()));
        if (peak - expected).abs() < expected * 0.01 {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "gain {db} dB: {peak} vs {expected}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn enqueue(mode: QueueMode, keys: &[&str]) -> SetQueueRequest {
    SetQueueRequest {
        mode,
        context: QueueContext::Tracks {
            keys: keys.iter().map(|key| (*key).to_string()).collect(),
        },
        start_index: None,
        shuffle: None,
    }
}

async fn wait_state(
    api: &LocalApi,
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

async fn drive_until(
    harness: &Harness,
    description: &str,
    predicate: impl Fn(&PlayerState) -> bool,
) -> PlayerState {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        harness.sink.pull(2048);
        let state = harness.api.player_state().await.expect("player state");
        if predicate(&state) {
            return state;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out driving audio until {description}: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub(crate) async fn wait_committed(api: &LocalApi) -> PlayerState {
    wait_state(api, "committed playback", |state| {
        state.phase == ApiPhase::Playing && matches!(state.intent, Intent::Committed { .. })
    })
    .await
}

/// Play far enough into the first track that the crossfade into the second is
/// pending, and leave it there: the fake sink only advances while `drive_until`
/// pulls, so the transition cannot commit under the assertions that follow.
async fn armed_crossfade(harness: &Harness) {
    drive_until(harness, "crossfade armed", |state| {
        state.fading.is_some()
            || matches!(
                state.intent,
                Intent::Loading {
                    from_token: Some(_),
                    ..
                }
            )
    })
    .await;
}

async fn queue_titles(api: &LocalApi) -> Vec<String> {
    api.queue_window(Page::default())
        .await
        .expect("window")
        .items
        .into_iter()
        .map(|item| item.track.title)
        .collect()
}

/// A track's bytes as a stream that has delivered only so many of them yet; reading further blocks until more arrive.
struct Trickle {
    bytes: Cursor<Vec<u8>>,
    arrived: Arc<(Mutex<u64>, Condvar)>,
}

impl std::io::Read for Trickle {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let at = self.bytes.position();
        let len = self.bytes.get_ref().len() as u64;
        // The probe looks for tags at the end, which a server answers with a range request.
        if at >= len.saturating_sub(TRICKLE_TAIL) {
            return self.bytes.read(buf);
        }
        let (lock, more) = &*self.arrived;
        let mut arrived = lock.lock().expect("trickle lock");
        while *arrived <= at {
            arrived = more.wait(arrived).expect("trickle wait");
        }
        let room = usize::try_from(*arrived - at).unwrap_or(usize::MAX);
        drop(arrived);
        let len = buf.len().min(room);
        self.bytes.read(&mut buf[..len])
    }
}

impl std::io::Seek for Trickle {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.bytes.seek(to)
    }
}

/// One second of audio and the header have arrived.
const FIRST_SECOND: u64 = 44 + 44_100 * 4;

const TRICKLE_TAIL: u64 = 64 * 1024;

fn trickle_harness() -> (Harness, Arc<(Mutex<u64>, Condvar)>) {
    let arrived = Arc::new((Mutex::new(FIRST_SECOND), Condvar::new()));
    let provider = arrived.clone();
    let harness = harness_with_provider(
        |_| {},
        Arc::new(move |track| {
            let stream = Trickle {
                bytes: Cursor::new(wav_bytes(track.duration.min(6))),
                arrived: provider.clone(),
            };
            Some(Box::new(move || Ok(player::decoder::from_stream(stream))) as SourceFactory)
        }),
    );
    (harness, arrived)
}

fn arrive_all(arrived: &(Mutex<u64>, Condvar)) {
    *arrived.0.lock().expect("trickle lock") = u64::MAX;
    arrived.1.notify_all();
}

#[derive(Default)]
struct MemoryStore {
    saved: Mutex<Vec<(config::Source, db::QueueSnapshot)>>,
    synced: Mutex<HashMap<String, String>>,
}

#[async_trait::async_trait]
impl crate::persistence::QueueStore for MemoryStore {
    async fn load(&self, source: &config::Source) -> Result<db::QueueSnapshot, db::DbError> {
        let saved = self.saved.lock().expect("store lock");
        Ok(saved
            .iter()
            .rev()
            .find(|(at, _)| at == source)
            .map(|(_, snapshot)| snapshot.clone())
            .unwrap_or_default())
    }

    async fn save(&self, source: &config::Source, snapshot: db::QueueSnapshot) {
        self.saved
            .lock()
            .expect("store lock")
            .push((source.clone(), snapshot));
    }

    async fn forget(&self, source: &config::Source) {
        self.saved
            .lock()
            .expect("store lock")
            .retain(|(at, _)| at != source);
    }

    async fn synced_remote(&self, source: &config::Source) -> Option<String> {
        self.synced
            .lock()
            .expect("store lock")
            .get(source.as_str())
            .cloned()
    }

    async fn set_synced_remote(&self, source: &config::Source, fingerprint: &str) {
        self.synced
            .lock()
            .expect("store lock")
            .insert(source.as_str().to_string(), fingerprint.to_string());
    }
}

struct MemoryRecorder {
    recents: Mutex<Vec<String>>,
    listens: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl PlaybackRecorder for MemoryRecorder {
    async fn record_recent(&self, _: Option<&server::source::ActiveSource>, track: &Track) {
        self.recents
            .lock()
            .expect("recorder lock")
            .push(track.title.clone());
    }

    async fn bump_listen_count(&self, _: Option<&server::source::ActiveSource>, track: &Track) {
        self.listens
            .lock()
            .expect("recorder lock")
            .push(track.title.clone());
    }
}

/// Notes which source each listen was credited to.
#[derive(Default)]
struct CreditRecorder {
    listens: Mutex<Vec<Option<String>>>,
}

#[async_trait::async_trait]
impl PlaybackRecorder for CreditRecorder {
    async fn record_recent(&self, _: Option<&server::source::ActiveSource>, _: &Track) {}

    async fn bump_listen_count(&self, source: Option<&server::source::ActiveSource>, _: &Track) {
        self.listens
            .lock()
            .expect("recorder lock")
            .push(source.map(|source| source.source().as_str().to_string()));
    }
}

/// Writes play history slowly, into the same log a listening client writes what it hears.
struct SlowRecorder {
    log: Arc<Mutex<Vec<&'static str>>>,
}

impl SlowRecorder {
    async fn write(&self) {
        tokio::time::sleep(Duration::from_millis(30)).await;
        self.log.lock().expect("log lock").push("written");
    }
}

#[async_trait::async_trait]
impl PlaybackRecorder for SlowRecorder {
    async fn record_recent(&self, _: Option<&server::source::ActiveSource>, _: &Track) {
        self.write().await;
    }

    async fn bump_listen_count(&self, _: Option<&server::source::ActiveSource>, _: &Track) {
        self.write().await;
    }
}

fn active_on(source: config::Source) -> Arc<server::sources::Sources> {
    Arc::new(server::sources::Sources {
        active: source,
        ..Default::default()
    })
}

/// Records what the daemon asked the integration to do, standing in for a
/// Spotify Connect device.
#[derive(Default)]
struct StubExternal {
    calls: Mutex<Vec<String>>,
}

impl StubExternal {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("calls").clone()
    }

    fn record(&self, call: &str) {
        self.calls.lock().expect("calls").push(call.to_string());
    }
}

#[async_trait::async_trait]
impl crate::external::ExternalPlayer for StubExternal {
    fn kind(&self) -> &'static str {
        "stub"
    }

    fn service(&self) -> config::MusicService {
        config::MusicService::Spotify
    }

    async fn load(&self, track: &Track, _artwork: Option<String>) -> Result<(), ApiError> {
        self.record(&format!("load:{}", track.title));
        Ok(())
    }

    async fn resume(&self) -> Result<(), ApiError> {
        self.record("resume");
        Ok(())
    }

    async fn pause(&self) -> Result<(), ApiError> {
        self.record("pause");
        Ok(())
    }

    async fn seek(&self, position_ms: u64) -> Result<(), ApiError> {
        self.record(&format!("seek:{position_ms}"));
        Ok(())
    }

    async fn set_volume(&self, volume: f32) -> Result<(), ApiError> {
        self.record(&format!("volume:{volume}"));
        Ok(())
    }

    async fn stop(&self) -> Result<(), ApiError> {
        self.record("stop");
        Ok(())
    }
}

fn external_track(title: &str) -> Track {
    Track {
        id: reader::models::TrackId::Server {
            service: config::MusicService::Spotify,
            item_id: title.to_string(),
        },
        cover: None,
        album_id: String::new(),
        title: title.to_string(),
        artist: "Artist".into(),
        album: "Album".into(),
        duration: 180,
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
    }
}

/// Cannot read one source's queue, as a damaged or locked database would.
struct UnreadableStore {
    inner: MemoryStore,
    unreadable: config::Source,
}

#[async_trait::async_trait]
impl crate::persistence::QueueStore for UnreadableStore {
    async fn load(&self, source: &config::Source) -> Result<db::QueueSnapshot, db::DbError> {
        if *source == self.unreadable {
            return Err(db::DbError::Backend("unreadable".into()));
        }
        self.inner.load(source).await
    }

    async fn save(&self, source: &config::Source, snapshot: db::QueueSnapshot) {
        self.inner.save(source, snapshot).await;
    }

    async fn forget(&self, source: &config::Source) {
        self.inner.forget(source).await;
    }

    async fn synced_remote(&self, source: &config::Source) -> Option<String> {
        self.inner.synced_remote(source).await
    }

    async fn set_synced_remote(&self, source: &config::Source, fingerprint: &str) {
        self.inner.set_synced_remote(source, fingerprint).await;
    }
}

async fn play_order(api: &LocalApi) -> Vec<String> {
    api.queue_window(Page::default())
        .await
        .expect("window")
        .items
        .into_iter()
        .map(|item| item.track.title)
        .collect()
}

async fn shuffled_harness() -> Harness {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&[
            "track-0", "track-1", "track-2", "track-3", "track-4", "track-5", "track-6", "track-7",
        ]))
        .await
        .expect("set queue");
    harness
        .api
        .player_command(PlayerCommand::SetMode {
            shuffle: Some(true),
            loop_mode: None,
        })
        .await
        .expect("shuffle on");
    harness
}

/// A session spawned the way boot spawns it, from the playback state the database holds.
async fn session_from_database(database: &db::Db) -> SessionHandle {
    let (volume, muted) = database.playback_state().await.expect("playback state");
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices {
            volume,
            muted,
            ..Default::default()
        },
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    )
}

/// Like `drive_until`, keeping every sample, plus `tail` more pulls.
async fn record_until(
    harness: &Harness,
    description: &str,
    tail: usize,
    predicate: impl Fn(&PlayerState) -> bool,
) -> (PlayerState, Vec<f32>) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut samples = Vec::new();
    loop {
        samples.extend(harness.sink.pull(2048));
        let state = harness.api.player_state().await.expect("player state");
        if predicate(&state) {
            for _ in 0..tail {
                samples.extend(harness.sink.pull(2048));
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            return (state, samples);
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out driving audio until {description}: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn longest_inner_silence(samples: &[f32]) -> usize {
    let audible = |sample: &f32| *sample != 0.0;
    let (Some(first), Some(last)) = (
        samples.iter().position(audible),
        samples.iter().rposition(audible),
    ) else {
        return samples.len();
    };
    samples[first..=last]
        .split(audible)
        .map(<[f32]>::len)
        .max()
        .unwrap_or(0)
}

async fn finish_track_during_preload(harness: &mut Harness) {
    wait_state(&harness.api, "next track preloading", |state| {
        matches!(state.intent, Intent::Loading { token: 2, .. })
    })
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            harness.sink.pull(2048);
            while let Ok(event) = harness.engine_events.try_recv() {
                if event == (EngineEvent::Ended { token: 1 }) {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("outgoing track ends while the preload is blocked");
}

/// A source whose radio pages by cursor: `p1` and `p2` add tracks, and `p2`
/// hands back `p1` again, the loop a source echoing its token makes.
#[derive(Default)]
struct RadioLibrary {
    asked: Mutex<Vec<String>>,
    gate: Option<tokio::sync::Semaphore>,
}

impl RadioLibrary {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("asked lock").clone()
    }
}

fn radio_tracks(keys: &[&str]) -> Vec<Track> {
    keys.iter()
        .map(|key| test_track(&(*key).to_string()))
        .collect()
}

#[async_trait::async_trait]
impl QueueMaterializer for RadioLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    async fn materialize_queue(&self, context: &QueueContext) -> Result<RadioPage, ApiError> {
        match context {
            QueueContext::TrackRadio { key } => Ok(RadioPage {
                tracks: radio_tracks(&[key, "r1", "r2", "r3", "r4", "r5"]),
                more: Some("p1".into()),
                basis: None,
            }),
            other => Ok(RadioPage::last(self.materialize(other).await?)),
        }
    }

    async fn more_radio(&self, cursor: &str) -> Result<RadioPage, ApiError> {
        self.asked
            .lock()
            .expect("asked lock")
            .push(cursor.to_string());
        if let Some(gate) = &self.gate {
            gate.acquire().await.expect("gate open").forget();
        }
        Ok(match cursor {
            "p1" => RadioPage {
                tracks: radio_tracks(&["r6", "r3", "r7", "r8", "r9", "r10"]),
                more: Some("p2".into()),
                basis: None,
            },
            "p2" => RadioPage {
                tracks: radio_tracks(&["r11", "r12", "r13"]),
                more: Some("p1".into()),
                basis: None,
            },
            _ => RadioPage::default(),
        })
    }
}

fn radio_harness(library: Arc<RadioLibrary>) -> Harness {
    let sink = FakeSinkHandle::default();
    let player = Player::try_with_sink(Box::new(FakeSink(sink.clone()))).unwrap();
    let engine_events = player.subscribe();
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    let session = SessionHandle::spawn_with_factory(
        library,
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    }
}

fn track_radio(key: &str) -> SetQueueRequest {
    SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::TrackRadio { key: key.into() },
        start_index: Some(0),
        shuffle: None,
    }
}

fn from_context(mode: QueueMode, context: QueueContext) -> SetQueueRequest {
    SetQueueRequest {
        mode,
        context,
        start_index: None,
        shuffle: None,
    }
}

async fn queue_keys(api: &LocalApi) -> Vec<String> {
    let snapshot = api.queue_snapshot().await.expect("queue snapshot");
    snapshot.items.into_iter().map(|track| track.key).collect()
}

/// A server keeping a play queue of its own, recording each queue it takes and refusing them while `failing` is set.
struct QueueServer {
    inner: server::source::ActiveSource,
    saves: Mutex<Vec<Vec<String>>>,
    failing: std::sync::atomic::AtomicBool,
}

#[async_trait::async_trait]
impl server::source::MediaSource for QueueServer {
    fn source(&self) -> &config::Source {
        self.inner.source()
    }

    fn db(&self) -> &db::Db {
        self.inner.db()
    }

    fn capabilities(&self) -> server::source::Capabilities {
        server::source::Capabilities {
            play_queue: true,
            ..self.inner.capabilities()
        }
    }

    async fn add_to_playlist(
        &self,
        playlist_id: &str,
        item_refs: &[String],
    ) -> Result<Vec<String>, server::source::SourceError> {
        self.inner.add_to_playlist(playlist_id, item_refs).await
    }

    async fn create_playlist(
        &self,
        name: &str,
        item_refs: &[String],
    ) -> Result<String, server::source::SourceError> {
        self.inner.create_playlist(name, item_refs).await
    }

    async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        track: &Track,
        position: usize,
    ) -> Result<(), server::source::SourceError> {
        self.inner
            .remove_from_playlist(playlist_id, track, position)
            .await
    }

    async fn resolve_stream(
        &self,
        item_id: &str,
        quality: config::StreamQuality,
    ) -> Result<server::source::StreamInfo, server::source::SourceError> {
        self.inner.resolve_stream(item_id, quality).await
    }

    async fn validate(&self) -> server::source::AuthOutcome {
        self.inner.validate().await
    }

    async fn fetch_favorites(&self) -> Result<Vec<String>, server::source::SourceError> {
        self.inner.fetch_favorites().await
    }

    async fn push_favorite(
        &self,
        item_id: &str,
        on: bool,
    ) -> Result<(), server::source::SourceError> {
        self.inner.push_favorite(item_id, on).await
    }

    async fn save_play_queue(
        &self,
        queue: &[Track],
        _current_index: usize,
        _position_ms: u64,
    ) -> Result<bool, server::source::SourceError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(server::source::SourceError::Connectivity);
        }
        self.saves
            .lock()
            .expect("saves lock")
            .push(queue.iter().map(|track| track.title.clone()).collect());
        Ok(true)
    }
}

async fn queue_server() -> (Arc<QueueServer>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("server.db")).await.expect("db");
    let inner = Arc::from(server::source::active(
        db,
        &server::sources::Sources::default(),
    ));
    let server = Arc::new(QueueServer {
        inner,
        saves: Mutex::new(Vec::new()),
        failing: std::sync::atomic::AtomicBool::new(false),
    });
    (server, dir)
}

async fn flush_remote_queue(jobs: &mpsc::UnboundedSender<RemoteQueueJob>) {
    let (done, flushed) = oneshot::channel();
    jobs.send(RemoteQueueJob::Flush(done))
        .expect("writer alive");
    flushed.await.expect("writer answers");
}

struct RadioSource {
    db: db::Db,
    source: config::Source,
    /// How a track streams; none cannot.
    stream: Option<ahead::TestStream>,
}

#[async_trait::async_trait]
impl server::source::MediaSource for RadioSource {
    fn source(&self) -> &config::Source {
        &self.source
    }
    fn db(&self) -> &db::Db {
        &self.db
    }
    fn capabilities(&self) -> server::source::Capabilities {
        use server::source::{AlbumType, ArtistView, FavoritesSync, PlaylistOps, RadioSeeds};
        server::source::Capabilities {
            edit_tags: false,
            delete_from_disk: false,
            scan_folders: false,
            folders: false,
            browse_folders: false,
            external_devices: false,
            browser_playback: false,
            sync: false,
            downloads: false,
            uploads: false,
            storage_quota: false,
            discover: false,
            dont_recommend: false,
            radio: RadioSeeds {
                track: true,
                ..RadioSeeds::NONE
            },
            play_queue: false,
            playlists: PlaylistOps::None,
            artist_view: ArtistView::Library,
            albums: AlbumType::Standard,
            favorites_sync: FavoritesSync::Instant,
            account_avatar: false,
            stream_quality: false,
            explicit_flags: true,
            watch_history: false,
            complete_play_history: false,
            ratings: false,
            artist_info: false,
            radio_stations: false,
            sonic_path: false,
            accounts: false,
            music_videos: false,
            library_actions: server::source::LibraryActions::NONE,
        }
    }
    async fn add_to_playlist(
        &self,
        _: &str,
        _: &[String],
    ) -> Result<Vec<String>, server::source::SourceError> {
        Err(server::source::SourceError::unsupported("playlists"))
    }
    async fn create_playlist(
        &self,
        _: &str,
        _: &[String],
    ) -> Result<String, server::source::SourceError> {
        Err(server::source::SourceError::unsupported("playlists"))
    }
    async fn remove_from_playlist(
        &self,
        _: &str,
        _: &reader::Track,
        _: usize,
    ) -> Result<(), server::source::SourceError> {
        Err(server::source::SourceError::unsupported("playlists"))
    }
    async fn resolve_stream(
        &self,
        _: &str,
        _: config::StreamQuality,
    ) -> Result<server::source::StreamInfo, server::source::SourceError> {
        let Some(ahead::TestStream::Http(url)) = &self.stream else {
            return Err(server::source::SourceError::unsupported("streams"));
        };
        Ok(server::source::StreamInfo {
            url: url.clone(),
            guard: None,
            format: None,
            user_agent: None,
            duration_secs: None,
            bitrate: None,
            content_length: None,
            loudness_db: None,
        })
    }
    async fn open_stream(
        &self,
        _: &str,
        _: config::StreamQuality,
        _: Option<server::stream::stream_buffer::BufferProgressCallback>,
    ) -> Result<server::source::Opened, server::source::SourceError> {
        Ok(match self.stream {
            Some(ahead::TestStream::Native) => {
                server::source::Opened::Native(Box::new(std::io::Cursor::new(wav_bytes(6))))
            }
            _ => server::source::Opened::Unopened,
        })
    }
    async fn validate(&self) -> server::source::AuthOutcome {
        server::source::AuthOutcome::Valid
    }
    async fn fetch_favorites(&self) -> Result<Vec<String>, server::source::SourceError> {
        Ok(Vec::new())
    }
    async fn push_favorite(&self, _: &str, _: bool) -> Result<(), server::source::SourceError> {
        Ok(())
    }
}

struct PlaybackSettingsHarness {
    harness: Harness,
    session: SessionHandle,
    _dir: tempfile::TempDir,
}

async fn autoplay_harness(
    configure: impl FnOnce(&mut config::Settings),
) -> PlaybackSettingsHarness {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("radio.db")).await.expect("db");
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    configure(&mut services.settings);
    services.active_source = Some(Arc::new(RadioSource {
        db: database,
        source: config::Source::default(),
        stream: None,
    }));
    let engine_events = player.subscribe();
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    PlaybackSettingsHarness {
        harness: Harness {
            api: LocalApi::new(session.clone()),
            sink,
            engine_events,
        },
        session,
        _dir: dir,
    }
}

/// A library with no track radio of its own, where a plugin provides one.
#[derive(Default)]
struct PluginRadioLibrary {
    asked: std::sync::Mutex<Vec<(String, Vec<String>)>>,
}

#[async_trait::async_trait]
impl QueueMaterializer for PluginRadioLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    async fn plugin_radio(&self, seed: &str, recent: &[String]) -> Vec<Track> {
        self.asked
            .lock()
            .expect("asked lock")
            .push((seed.to_string(), recent.to_vec()));
        let picks: Vec<String> = ["short-p1", "short-p2"]
            .into_iter()
            .filter(|key| !recent.iter().any(|seen| seen == key))
            .map(str::to_string)
            .collect();
        StubLibrary
            .materialize(&QueueContext::Tracks { keys: picks })
            .await
            .unwrap_or_default()
    }
}

fn album(id: &str) -> QueueContext {
    QueueContext::Album { id: id.into() }
}

fn playlist(id: &str) -> QueueContext {
    QueueContext::Playlist { id: id.into() }
}

async fn origin_of(api: &LocalApi) -> Option<QueueContext> {
    api.player_state().await.expect("state").queue.context
}

/// Whether the sink is being fed sound, polled until it is (or is not) so the engine has time to see the command.
async fn wait_output(harness: &Harness, audible: bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let heard = harness.sink.pull(2048).iter().any(|sample| *sample != 0.0);
        if heard == audible {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the output never became audible={audible}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The stub's calls without the level every attach hands over.
fn transport_calls(stub: &StubExternal) -> Vec<String> {
    stub.calls()
        .into_iter()
        .filter(|call| !call.starts_with("volume:"))
        .collect()
}

fn queue_changes(events: &mut tokio::sync::broadcast::Receiver<ApiEvent>) -> usize {
    let mut changes = 0;
    while let Ok(event) = events.try_recv() {
        if matches!(event, ApiEvent::QueueChanged { .. }) {
            changes += 1;
        }
    }
    changes
}

async fn titles_and_position(api: &LocalApi) -> (Vec<String>, Option<u32>) {
    let snapshot = api.queue_snapshot().await.expect("snapshot");
    let titles = snapshot.items.iter().map(|t| t.title.clone()).collect();
    (titles, snapshot.position)
}

async fn plain_harness(keys: &[&str], playing: u32) -> Harness {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(keys))
        .await
        .expect("set queue");
    harness
        .api
        .queue_edit(QueueEdit::Jump { index: playing })
        .await
        .expect("jump");
    harness
}

async fn shuffle_off(api: &LocalApi) {
    api.player_command(PlayerCommand::SetMode {
        shuffle: Some(false),
        loop_mode: None,
    })
    .await
    .expect("shuffle off");
}

const TEN: [&str; 10] = [
    "track-0", "track-1", "track-2", "track-3", "track-4", "track-5", "track-6", "track-7",
    "track-8", "track-9",
];

/// Records what a prefetch asked for, and answers with a few bytes.
#[derive(Default)]
struct AskedFor(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl crate::offline_cache::Fetch for AskedFor {
    async fn fetch(
        &self,
        request: &crate::offline_cache::PrefetchRequest,
    ) -> Result<server::stream::stream_buffer::Captured, String> {
        self.0.lock().expect("asked").push(request.item_id.clone());
        Ok(server::stream::stream_buffer::Captured {
            bytes: b"audio".to_vec(),
            content_type: Some("audio/webm".into()),
        })
    }
}

/// The network is gone, so every prefetch fails.
struct Unreachable;

#[async_trait::async_trait]
impl crate::offline_cache::Fetch for Unreachable {
    async fn fetch(
        &self,
        _: &crate::offline_cache::PrefetchRequest,
    ) -> Result<server::stream::stream_buffer::Captured, String> {
        Err("unreachable".into())
    }
}

async fn cached_harness(
    fetcher: Arc<dyn crate::offline_cache::Fetch>,
) -> (Harness, crate::OfflineIndex, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("cache.db")).await.expect("db");
    let cache = crate::offline_cache::OfflineCache::load_with(
        &db,
        dir.path().join("cache"),
        &config::Settings::default(),
        fetcher,
    )
    .await
    .expect("cache");
    let offline = crate::OfflineIndex::default().with_cache(cache);
    let mut services = PlaybackServices {
        offline: offline.clone(),
        ..Default::default()
    };
    services.settings.playback.crossfade_seconds = 0;
    let harness = spawn_harness(
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    harness
        .api
        .session
        .set_sources(active_on(config::Source::Server("yt".into())));
    (harness, offline, dir)
}

/// Frames one `drive_until` round pulls: 2048 interleaved stereo samples.
const DRIVE_FRAMES: u32 = 1024;

/// Where the stub plan mixes track-0 (6 s) into track-1.
const PLAN_START: f64 = 3.5;

const PLAN_LENGTH: f64 = 1.0;

const PLAN_ENTRY: f64 = 1.0;

const PLAN_STEP: f64 = 0.1;

/// A library whose transition plugin plans the same mix for every pair, at once.
struct PlannedLibrary(crate::transition::TransitionPlan);

#[async_trait::async_trait]
impl QueueMaterializer for PlannedLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    async fn plugin_transition(
        &self,
        _outgoing: &str,
        _incoming: &str,
    ) -> crate::transition::TransitionAnswer {
        crate::transition::TransitionAnswer {
            plan: Some(self.0.clone()),
            again: None,
        }
    }
}

/// A plain linear crossfade starting `start` seconds into the outgoing track.
fn stub_plan(start: f64) -> crate::transition::TransitionPlan {
    use crate::transition::{Bands, DeckCurves, TransitionPlan};

    let points = (PLAN_LENGTH / PLAN_STEP) as usize + 1;
    let ramp = |rising: bool| -> Vec<f32> {
        (0..points)
            .map(|point| point as f32 / (points - 1) as f32)
            .map(|level| if rising { level } else { 1.0 - level })
            .collect()
    };
    let curves = |rising: bool| DeckCurves {
        volume: ramp(rising),
        speed: vec![1.0; points],
        high_db: vec![0.0; points],
        mid_db: vec![0.0; points],
        bass_db: vec![0.0; points],
        highpass_hz: None,
    };
    TransitionPlan {
        start,
        length: PLAN_LENGTH,
        entry: PLAN_ENTRY,
        step: PLAN_STEP,
        bands: Bands {
            high_hz: 4000.0,
            mid_hz: 1000.0,
            mid_q: 0.5,
            bass_hz: 180.0,
        },
        outgoing: curves(false),
        incoming: curves(true),
    }
}

async fn planned_harness(start: f64) -> Harness {
    planned_harness_with(
        PlannedLibrary(stub_plan(start)),
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        None,
        "track-1",
    )
    .await
}

/// `planned_harness` with its own library, sources and integration.
async fn planned_harness_with(
    library: impl QueueMaterializer + 'static,
    factory: FactoryOverride,
    external: Option<Arc<StubExternal>>,
    next: &str,
) -> Harness {
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let engine_events = player.subscribe();
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 1;
    let session = SessionHandle::spawn_with_factory(Arc::new(library), player, services, factory);
    let harness = Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    };
    if let Some(external) = external {
        harness.api.session.set_external_sink(external);
    }
    harness
        .api
        .set_queue(replace(&["track-0", next]))
        .await
        .expect("set queue");
    // Not committed: a plan may open track-1 as soon as track-0 plays.
    wait_state(&harness.api, "playing", |state| {
        state.phase == ApiPhase::Playing
    })
    .await;
    harness
}

/// `drive_until`, also returning how much audio it pulled.
async fn drive_timed(
    harness: &Harness,
    description: &str,
    predicate: impl Fn(&PlayerState) -> bool,
) -> (PlayerState, Duration) {
    let rounds = AtomicUsize::new(0);
    let state = drive_until(harness, description, |state| {
        rounds.fetch_add(1, Ordering::Relaxed);
        predicate(state)
    })
    .await;
    let frames = rounds.load(Ordering::Relaxed) as u32 * DRIVE_FRAMES;
    let pulled = Duration::from_secs_f64(f64::from(frames) / f64::from(TEST_CONFIG.sample_rate));
    (state, pulled)
}

fn crossfade_armed(state: &PlayerState) -> bool {
    state.fading.is_some()
        || matches!(
            state.intent,
            Intent::Loading {
                from_token: Some(_),
                ..
            }
        )
}

/// The planned harness with track-1's source held at `gate`, failing once
/// opened when `fails`.
async fn planned_harness_gated(gate: Arc<(Mutex<bool>, Condvar)>, fails: bool) -> Harness {
    planned_harness_with(
        PlannedLibrary(stub_plan(PLAN_START)),
        Arc::new(move |track| {
            if track.id.key() != "track-1" {
                return Some(wav_factory(track.duration.min(6)));
            }
            if fails {
                return Some(gated_failing_factory(gate.clone()));
            }
            Some(gated_factory(track.duration.min(6), gate.clone()))
        }),
        None,
        "track-1",
    )
    .await
}

fn open_gate(gate: &Arc<(Mutex<bool>, Condvar)>) {
    let (lock, ready) = &**gate;
    *lock.lock().expect("gate lock") = false;
    ready.notify_all();
}

/// Where the last position anchor stands; the fake sink pulls faster than
/// the wall clock it is carried forward by.
fn position_ms(state: &PlayerState) -> u64 {
    state.position.map(|anchor| anchor.ms).unwrap_or_default()
}

/// A library whose first plan is too late to install and asks to be asked
/// again; the second plan is in time.
struct Replanning(Arc<AtomicUsize>);

#[async_trait::async_trait]
impl QueueMaterializer for Replanning {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    async fn plugin_transition(
        &self,
        _outgoing: &str,
        _incoming: &str,
    ) -> crate::transition::TransitionAnswer {
        const TOO_LATE: f64 = 2.0;
        const ASK_AGAIN: Duration = Duration::from_millis(20);

        let first = self.0.fetch_add(1, Ordering::SeqCst) == 0;
        match first {
            true => crate::transition::TransitionAnswer {
                plan: Some(stub_plan(TOO_LATE)),
                again: Some(ASK_AGAIN),
            },
            false => crate::transition::TransitionAnswer {
                plan: Some(stub_plan(PLAN_START)),
                again: None,
            },
        }
    }
}

/// A target sink that reports where it plays.
/// A target's sink; `cast:slowopen` holds its open until the test lets it through.
struct RouteSink(FakeSink, String, Arc<Gate>);

impl AudioSink for RouteSink {
    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        self.0.probe_config(desired_sample_rate)
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_callback: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        if self.1 == "cast:slowopen" {
            let gate = &self.2.opening;
            let mut released = gate.0.lock().expect("opening lock");
            released.0 = true;
            gate.1.notify_all();
            while !released.1 {
                released = gate.1.wait(released).expect("opening lock");
            }
        }
        self.0.open(desired_sample_rate, make_callback)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.0.config()
    }

    fn play(&mut self) -> Result<(), String> {
        self.0.play()
    }

    fn pause(&mut self) {
        self.0.pause();
    }

    fn close(&mut self) {
        self.0.close();
    }

    fn route(&self) -> Option<player::OutputRoute> {
        Some(player::OutputRoute {
            id: self.1.clone(),
            name: self.1.clone(),
            kind: player::OutputKind::Cast,
            system_default: false,
        })
    }
}

/// `cast:slow` connects once the test opens the gate, `cast:fast` at once. Every
/// target plays into `sink`, and `links` holds how each one reports a loss.
#[derive(Default)]
struct Gate {
    connecting: tokio::sync::Notify,
    open: tokio::sync::Notify,
    sink: FakeSinkHandle,
    links: Mutex<Vec<player::engine::TargetLink>>,
    /// (the engine is inside the open, the test let it finish)
    opening: (Mutex<(bool, bool)>, Condvar),
}

impl Gate {
    fn wait_for_open(&self) {
        let mut state = self.opening.0.lock().expect("opening lock");
        while !state.0 {
            state = self
                .opening
                .1
                .wait_timeout(state, Duration::from_secs(10))
                .expect("opening lock")
                .0;
        }
    }

    fn finish_open(&self) {
        self.opening.0.lock().expect("opening lock").1 = true;
        self.opening.1.notify_all();
    }
}

struct Speakers(Arc<Gate>);

#[async_trait::async_trait]
impl crate::targets::TargetBackend for Speakers {
    fn prefix(&self) -> &'static str {
        "cast:"
    }

    fn label(&self) -> &'static str {
        "Google Cast"
    }

    fn targets(&self) -> Vec<crate::targets::Target> {
        Vec::new()
    }

    async fn connect(
        &self,
        id: &str,
        link: player::engine::TargetLink,
    ) -> Result<Box<dyn AudioSink>, ApiError> {
        if id == "cast:slow" {
            self.0.connecting.notify_one();
            self.0.open.notified().await;
        }
        self.0.links.lock().expect("links lock").push(link);
        Ok(Box::new(RouteSink(
            FakeSink(self.0.sink.clone()),
            id.to_string(),
            self.0.clone(),
        )))
    }
}

fn harness_with_speakers() -> (Harness, Arc<Gate>) {
    harness_with_speakers_and(|_| {})
}

fn harness_with_speakers_and(
    configure: impl FnOnce(&mut config::Settings),
) -> (Harness, Arc<Gate>) {
    let mut harness = harness(configure);
    let gate = Arc::new(Gate::default());
    harness.api.targets = crate::targets::Targets::new(vec![Arc::new(Speakers(gate.clone()))]);
    (harness, gate)
}

/// Lets an overtaken pick's play-on, already sent, reach the engine if it was going to.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(100)).await;
}

async fn output_id(api: &LocalApi) -> Option<String> {
    api.player_state()
        .await
        .expect("player state")
        .output
        .map(|route| route.id)
}

mod external;
mod persistence;
mod playback;
mod queue;
mod transitions;
