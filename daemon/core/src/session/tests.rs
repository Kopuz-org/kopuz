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
mod artwork;
mod autoplay;
mod crossfade;
mod external;
mod gapless;
mod history;
mod offline;
mod persistence;
mod planned_mix;
mod queue;
mod queue_origin;
mod radio_queue;
mod remote_queue;
mod settings;
mod shuffle;
mod sources;
mod streaming;
mod transport;
mod versions;
mod volume;
mod wire;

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

fn wav_factory(seconds: u64) -> SourceFactory {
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

async fn wait_committed(api: &LocalApi) -> PlayerState {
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

fn from_context(mode: QueueMode, context: QueueContext) -> SetQueueRequest {
    SetQueueRequest {
        mode,
        context,
        start_index: None,
        shuffle: None,
    }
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

/// The stub's calls without the level every attach hands over.
fn transport_calls(stub: &StubExternal) -> Vec<String> {
    stub.calls()
        .into_iter()
        .filter(|call| !call.starts_with("volume:"))
        .collect()
}
