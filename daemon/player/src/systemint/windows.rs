use std::io::Read as _;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use windows::core::{Ref, w};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        Foundation::HWND,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        System::WinRT::{ISystemMediaTransportControlsInterop, RoGetActivationFactory},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, MSG, TranslateMessage, WINDOW_EX_STYLE,
            WS_OVERLAPPED,
        },
    },
};

const MAX_ARTWORK_BYTES: usize = 10 * 1024 * 1024;
const ARTWORK_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum SystemEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Seek(f64),
}

/// The live SMTC instance and the window it is bound to.
struct Binding {
    smtc: SystemMediaTransportControls,
    hwnd: isize,
}

static SMTC: StdMutex<Option<Binding>> = StdMutex::new(None);
/// The last state pushed, replayed onto SMTC once the hidden window binds.
static LAST_NOW_PLAYING: StdMutex<Option<NowPlaying>> = StdMutex::new(None);

#[derive(Clone)]
struct NowPlaying {
    title: String,
    artist: String,
    album: String,
    duration: f64,
    position: f64,
    playing: bool,
    artwork: Option<String>,
}

fn current_smtc() -> Option<SystemMediaTransportControls> {
    SMTC.lock()
        .ok()?
        .as_ref()
        .map(|binding| binding.smtc.clone())
}

static EVENT_SENDER: OnceLock<UnboundedSender<SystemEvent>> = OnceLock::new();
static EVENT_RECEIVER: OnceLock<Mutex<UnboundedReceiver<SystemEvent>>> = OnceLock::new();

fn get_tx() -> UnboundedSender<SystemEvent> {
    EVENT_SENDER
        .get_or_init(|| {
            let (tx, rx) = mpsc::unbounded_channel();
            let _ = EVENT_RECEIVER.set(Mutex::new(rx));
            tx
        })
        .clone()
}

pub async fn wait_event() -> Option<SystemEvent> {
    let _ = get_tx();
    if let Some(rx) = EVENT_RECEIVER.get() {
        let mut guard = rx.lock().await;
        guard.recv().await
    } else {
        None
    }
}

/// A hidden top-level window for SMTC to bind to.
/// Owned by the calling thread, which must keep pumping messages.
fn create_hidden_window() -> Option<HWND> {
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            w!("KopuzSMTC"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Some(h),
        _ => None,
    }
}

fn create_smtc(hwnd: HWND) -> windows::core::Result<SystemMediaTransportControls> {
    unsafe {
        let class_id = windows::core::HSTRING::from("Windows.Media.SystemMediaTransportControls");
        let interop: ISystemMediaTransportControlsInterop = RoGetActivationFactory(&class_id)?;
        let smtc: SystemMediaTransportControls = interop.GetForWindow(hwnd)?;

        smtc.SetIsEnabled(true)?;
        smtc.SetIsPlayEnabled(true)?;
        smtc.SetIsPauseEnabled(true)?;
        smtc.SetIsNextEnabled(true)?;
        smtc.SetIsPreviousEnabled(true)?;
        smtc.SetIsStopEnabled(true)?;

        let tx = get_tx();
        let seek_tx = tx.clone();

        smtc.ButtonPressed(&TypedEventHandler::new(
            move |_: Ref<SystemMediaTransportControls>,
                  args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>|
                  -> windows::core::Result<()> {
                if let Some(args) = args.as_ref() {
                    let btn: SystemMediaTransportControlsButton = args.Button()?;
                    let evt = if btn == SystemMediaTransportControlsButton::Play {
                        Some(SystemEvent::Play)
                    } else if btn == SystemMediaTransportControlsButton::Pause
                        || btn == SystemMediaTransportControlsButton::Stop
                    {
                        Some(SystemEvent::Pause)
                    } else if btn == SystemMediaTransportControlsButton::Next {
                        Some(SystemEvent::Next)
                    } else if btn == SystemMediaTransportControlsButton::Previous {
                        Some(SystemEvent::Prev)
                    } else {
                        None
                    };
                    if let Some(e) = evt {
                        let _ = tx.send(e);
                    }
                }
                Ok(())
            },
        ))?;

        smtc.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_: Ref<SystemMediaTransportControls>,
                  args: Ref<PlaybackPositionChangeRequestedEventArgs>|
                  -> windows::core::Result<()> {
                if let Some(args) = args.as_ref() {
                    let pos = args.RequestedPlaybackPosition()?;
                    let secs = pos.Duration as f64 / 10_000_000.0;
                    let _ = seek_tx.send(SystemEvent::Seek(secs));
                }
                Ok(())
            },
        ))?;

        Ok(smtc)
    }
}

fn bind_smtc(hwnd: HWND) -> bool {
    let Ok(mut slot) = SMTC.lock() else {
        return false;
    };
    if slot
        .as_ref()
        .is_some_and(|binding| binding.hwnd == hwnd.0 as isize)
    {
        return false;
    }
    match create_smtc(hwnd) {
        Ok(smtc) => {
            if let Some(old) = slot.replace(Binding {
                smtc,
                hwnd: hwnd.0 as isize,
            }) {
                let _ = old.smtc.SetIsEnabled(false);
            }
            tracing::debug!("SMTC bound to window");
            true
        }
        Err(e) => {
            tracing::warn!(error = ?e, "SMTC setup failed");
            false
        }
    }
}

pub fn init() {
    let _ = get_tx();
    static INIT_ONCE: OnceLock<()> = OnceLock::new();
    INIT_ONCE.get_or_init(|| {
        std::thread::spawn(|| {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }

            let Some(hwnd) = create_hidden_window() else {
                tracing::warn!("could not create a window for SMTC");
                return;
            };
            if bind_smtc(hwnd) {
                replay_now_playing();
            }

            let mut msg = MSG::default();

            unsafe {
                // GetMessageW returns -1 on error, 0 on WM_QUIT, >0 for a message.
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
    });
}

fn replay_now_playing() {
    let last = LAST_NOW_PLAYING.lock().ok().and_then(|last| last.clone());
    if let Some(it) = last {
        update_now_playing(
            &it.title,
            &it.artist,
            &it.album,
            it.duration,
            it.position,
            it.playing,
            1.0,
            it.artwork.as_deref(),
        );
    }
}

#[inline]
fn secs_to_timespan(secs: f64) -> TimeSpan {
    let clamped = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
    TimeSpan {
        Duration: (clamped * 10_000_000.0) as i64,
    }
}

fn stream_ref_from_bytes(bytes: &[u8]) -> Option<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream).ok()?;
    writer.WriteBytes(bytes).ok()?;
    writer.StoreAsync().ok()?.join().ok()?;
    writer.DetachStream().ok()?;
    stream.Seek(0).ok()?;
    RandomAccessStreamReference::CreateFromStream(&stream).ok()
}

fn fetch_artwork_bytes(path: &str) -> Option<Vec<u8>> {
    if path.starts_with("http://") || path.starts_with("https://") {
        let resp = utils::http::blocking_builder()
            .timeout(ARTWORK_TIMEOUT)
            .build()
            .ok()?
            .get(path)
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let mut buf = Vec::new();
        resp.take((MAX_ARTWORK_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .ok()?;
        if buf.len() > MAX_ARTWORK_BYTES {
            return None;
        }
        Some(buf)
    } else {
        let meta = std::fs::metadata(path).ok()?;
        if meta.len() > MAX_ARTWORK_BYTES as u64 {
            return None;
        }
        std::fs::read(path).ok()
    }
}

/// The artwork SMTC shows, keyed by the path or URL it came from: `None` while
/// it is still loading, so play/pause and seek updates reuse one fetch.
static THUMBNAIL: StdMutex<Option<(String, Option<RandomAccessStreamReference>)>> =
    StdMutex::new(None);

/// What is known about `art`: `None` when nothing has been asked for it yet,
/// `Some(None)` while it loads.
fn cached_thumbnail(art: &str) -> Option<Option<RandomAccessStreamReference>> {
    let cache = THUMBNAIL.lock().ok()?;
    cache
        .as_ref()
        .filter(|(key, _)| key == art)
        .map(|(_, stream)| stream.clone())
}

/// Fetch `art` off the calling thread and hand SMTC the bytes, URL or file
/// alike: SMTC fetching a URL itself shows nothing for an unpackaged desktop
/// app. An answer that lands after the track moved on is dropped, so a slow
/// cover cannot replace the next one.
fn load_thumbnail(art: String) {
    if let Ok(mut cache) = THUMBNAIL.lock() {
        *cache = Some((art.clone(), None));
    }
    std::thread::spawn(move || {
        let Some(stream_ref) =
            fetch_artwork_bytes(&art).and_then(|bytes| stream_ref_from_bytes(&bytes))
        else {
            tracing::debug!("SMTC artwork could not be loaded");
            if let Ok(mut cache) = THUMBNAIL.lock()
                && cache.as_ref().is_some_and(|(key, _)| *key == art)
            {
                *cache = None;
            }
            return;
        };
        let Ok(mut cache) = THUMBNAIL.lock() else {
            return;
        };
        if cache.as_ref().is_none_or(|(key, _)| *key != art) {
            return;
        }
        *cache = Some((art, Some(stream_ref.clone())));
        drop(cache);
        if let Some(updater) = current_smtc().and_then(|smtc| smtc.DisplayUpdater().ok()) {
            let _ = updater.SetThumbnail(&stream_ref);
            let _ = updater.Update();
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn update_now_playing(
    title: &str,
    artist: &str,
    album: &str,
    duration: f64,
    position: f64,
    playing: bool,
    _speed: f32,
    artwork_path: Option<&str>,
) {
    if let Ok(mut last) = LAST_NOW_PLAYING.lock() {
        *last = Some(NowPlaying {
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration,
            position,
            playing,
            artwork: artwork_path.map(str::to_string),
        });
    }

    init();

    let Some(smtc) = current_smtc() else { return };

    let _ = smtc.SetPlaybackStatus(if playing {
        MediaPlaybackStatus::Playing
    } else {
        MediaPlaybackStatus::Paused
    });

    if let Ok(updater) = smtc.DisplayUpdater() {
        let _ = updater.SetType(MediaPlaybackType::Music);
        if let Ok(props) = updater.MusicProperties() {
            let _ = props.SetTitle(&windows::core::HSTRING::from(title));
            let _ = props.SetArtist(&windows::core::HSTRING::from(artist));
            let _ = props.SetAlbumTitle(&windows::core::HSTRING::from(album));
        }

        if let Some(art) = artwork_path.filter(|art| !art.is_empty()) {
            match cached_thumbnail(art) {
                Some(Some(stream_ref)) => {
                    let _ = updater.SetThumbnail(&stream_ref);
                }
                Some(None) => {}
                None => load_thumbnail(art.to_string()),
            }
        } else {
            if let Ok(mut cache) = THUMBNAIL.lock() {
                *cache = None;
            }
            let _ = updater.SetThumbnail(None);
        }

        let _ = updater.Update();
    }

    if duration.is_finite()
        && duration > 0.0
        && let Ok(timeline) = SystemMediaTransportControlsTimelineProperties::new()
    {
        let clamped_position = if position.is_finite() {
            position.clamp(0.0, duration)
        } else {
            0.0
        };
        let _ = timeline.SetStartTime(secs_to_timespan(0.0));
        let _ = timeline.SetEndTime(secs_to_timespan(duration));
        let _ = timeline.SetPosition(secs_to_timespan(clamped_position));
        let _ = timeline.SetMinSeekTime(secs_to_timespan(0.0));
        let _ = timeline.SetMaxSeekTime(secs_to_timespan(duration));
        let _ = smtc.UpdateTimelineProperties(&timeline);
    }
}
