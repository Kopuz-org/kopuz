use std::ptr::NonNull;
use std::sync::Mutex as StdMutex;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use block2::RcBlock;
use objc2::AllocAnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::NSImage;
use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSActivityOptions, NSMutableDictionary, NSNumber, NSProcessInfo, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPRemoteCommandCenter, MPRemoteCommandEvent,
    MPRemoteCommandHandlerStatus,
};

unsafe extern "C" {
    fn CFRunLoopGetMain() -> *mut std::ffi::c_void;
    fn CFRunLoopWakeUp(rl: *mut std::ffi::c_void);
    fn CFRunLoopRunInMode(mode: *const std::ffi::c_void, seconds: f64, after_source: u8) -> i32;
    static kCFRunLoopDefaultMode: *const std::ffi::c_void;
}

const RUN_LOOP_FINISHED: i32 = 1;

type IOPMAssertionID = u32;
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        assertion_type: *const std::ffi::c_void,
        assertion_level: u32,
        reason: *const std::ffi::c_void,
        assertion_id: *mut IOPMAssertionID,
    ) -> i32;
    fn IOPMAssertionRelease(assertion_id: IOPMAssertionID) -> i32;
}

/// Run the main CFRunLoop until `done` answers true. A headless daemon must
/// call this from its main thread (with async work on other threads) or the
/// MPRemoteCommandCenter callbacks installed by [`init`] never fire. `done` is
/// polled between bounded runs, so a worker that finishes before the loop
/// starts is still noticed.
pub fn park_main_loop_until(mut done: impl FnMut() -> bool) {
    while !done() {
        if HELPER_APP.load(std::sync::atomic::Ordering::Relaxed) {
            pump_helper_app_events();
            continue;
        }
        let result = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.5, 0) };
        if result == RUN_LOOP_FINISHED {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

pub fn wake_run_loop() {
    unsafe { CFRunLoopWakeUp(CFRunLoopGetMain()) }
}

/// What macOS asks of kopuzd as the helper app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperAppEvent {
    /// Something opened or activated the helper, as a click on Now Playing does.
    Open,
    /// Logout, restart or a scripted quit.
    Quit,
}

static HELPER_APP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HELPER_APP_HANDLER: OnceLock<Box<dyn Fn(HelperAppEvent) + Send + Sync>> = OnceLock::new();

const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");
const QUIT_APPLICATION: u32 = u32::from_be_bytes(*b"quit");

fn helper_app_event(event: HelperAppEvent) {
    if let Some(handler) = HELPER_APP_HANDLER.get() {
        handler(event);
    }
}

extern "C-unwind" fn handle_apple_event(
    _this: &AnyObject,
    _cmd: objc2::runtime::Sel,
    event: *mut AnyObject,
    _reply: *mut AnyObject,
) {
    let id: u32 = unsafe { objc2::msg_send![event, eventID] };
    helper_app_event(if id == QUIT_APPLICATION {
        HelperAppEvent::Quit
    } else {
        HelperAppEvent::Open
    });
}

/// Check in with LaunchServices when this process is the executable of a
/// helper app (`LSUIElement`), as kopuzd is inside the Kopuz bundle, and hand
/// what macOS asks of that app to `handler`. Call it from the main thread,
/// before [`park_main_loop_until`].
///
/// Apps that draw a live waveform look the Now Playing client up among the
/// running applications by bundle identifier and tap that process's audio;
/// without the check-in they find none, or the window process, which plays
/// nothing. They open the same application when its entry is clicked.
pub fn register_helper_app(handler: impl Fn(HelperAppEvent) + Send + Sync + 'static) {
    use objc2::ClassType;
    use objc2::runtime::{ClassBuilder, NSObject};
    autoreleasepool(|_| unsafe {
        let bundle: *mut AnyObject = objc2::msg_send![objc2::class!(NSBundle), mainBundle];
        let key = NSString::from_str("LSUIElement");
        let value: *mut AnyObject = objc2::msg_send![bundle, objectForInfoDictionaryKey: &*key];
        if value.is_null() {
            return;
        }
        let is_helper: bool = objc2::msg_send![value, boolValue];
        if !is_helper || HELPER_APP_HANDLER.set(Box::new(handler)).is_err() {
            return;
        }

        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        let _: () = objc2::msg_send![app, finishLaunching];

        // After finishLaunching, which installs NSApplication's own handlers: its
        // quit one exits on the spot, with no chance to stop playback and save.
        let Some(mut builder) = ClassBuilder::new(c"KopuzHelperAppEvents", NSObject::class())
        else {
            return;
        };
        builder.add_method(
            objc2::sel!(handleAppleEvent:withReplyEvent:),
            handle_apple_event as extern "C-unwind" fn(_, _, _, _),
        );
        let target: *mut AnyObject = objc2::msg_send![builder.register(), new];
        let manager: *mut AnyObject =
            objc2::msg_send![objc2::class!(NSAppleEventManager), sharedAppleEventManager];
        for event in [REOPEN_APPLICATION, QUIT_APPLICATION] {
            let _: () = objc2::msg_send![
                manager,
                setEventHandler: target,
                andSelector: objc2::sel!(handleAppleEvent:withReplyEvent:),
                forEventClass: CORE_EVENT_CLASS,
                andEventID: event,
            ];
        }

        let center: *mut AnyObject =
            objc2::msg_send![objc2::class!(NSNotificationCenter), defaultCenter];
        let name = NSString::from_str("NSApplicationDidBecomeActiveNotification");
        let block = RcBlock::new(|_: NonNull<AnyObject>| helper_app_event(HelperAppEvent::Open));
        let observer: *mut AnyObject = objc2::msg_send![
            center,
            addObserverForName: &*name,
            object: std::ptr::null::<AnyObject>(),
            queue: std::ptr::null::<AnyObject>(),
            usingBlock: &*block,
        ];
        let _: *mut AnyObject = objc2::msg_send![observer, retain];

        HELPER_APP.store(true, std::sync::atomic::Ordering::Relaxed);
    });
}

/// One bounded turn of the helper app's event loop, which also runs the main
/// run loop. Apple events only reach an application that takes its events.
fn pump_helper_app_events() {
    autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        let until: *mut AnyObject =
            objc2::msg_send![objc2::class!(NSDate), dateWithTimeIntervalSinceNow: 0.5f64];
        let event: *mut AnyObject = objc2::msg_send![
            app,
            nextEventMatchingMask: u64::MAX,
            untilDate: until,
            inMode: kCFRunLoopDefaultMode.cast::<AnyObject>(),
            dequeue: true,
        ];
        if !event.is_null() {
            let _: () = objc2::msg_send![app, sendEvent: event];
        }
    });
}

#[derive(Debug)]
pub enum SystemEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Seek(f64),
}

type BgHandler = Arc<StdMutex<Option<Box<dyn Fn(SystemEvent) + Send + Sync>>>>;

static BACKGROUND_HANDLER: OnceLock<BgHandler> = OnceLock::new();

fn get_bg_handler() -> BgHandler {
    BACKGROUND_HANDLER
        .get_or_init(|| Arc::new(StdMutex::new(None)))
        .clone()
}

pub fn set_background_handler(handler: impl Fn(SystemEvent) + Send + Sync + 'static) {
    let arc = get_bg_handler();
    let mut guard = arc.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Box::new(handler));
}

fn dispatch_event(event: SystemEvent) {
    if let Ok(guard) = get_bg_handler().lock()
        && let Some(ref handler) = *guard
    {
        handler(event);
    }
    wake_run_loop();
}

struct PlayingHold {
    assertion: Option<IOPMAssertionID>,
    activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

// SAFETY: `NSProcessInfo` activity tokens are opaque thread-safe handles
// documented for `endActivity:` from any thread.
unsafe impl Send for PlayingHold {}

/// Keep the Mac from idle sleeping and App Nap while something plays, and let
/// it sleep and nap otherwise.
pub fn set_playing(playing: bool) {
    static HELD: StdMutex<Option<PlayingHold>> = StdMutex::new(None);
    autoreleasepool(|_| {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        if !playing {
            if let Some(hold) = held.take() {
                if let Some(id) = hold.assertion {
                    let kr = unsafe { IOPMAssertionRelease(id) };
                    if kr != 0 {
                        tracing::warn!(kr, "failed to release the sleep assertion");
                    }
                }
                unsafe {
                    NSProcessInfo::processInfo().endActivity(&hold.activity);
                }
            }
            return;
        }
        if held.as_ref().is_some_and(|hold| hold.assertion.is_some()) {
            return;
        }
        let assertion_type = NSString::from_str("NoIdleSleepAssertion");
        let reason = NSString::from_str("Kopuz is playing audio");
        let mut id: IOPMAssertionID = 0;
        let kr = unsafe {
            IOPMAssertionCreateWithName(
                (&raw const *assertion_type).cast(),
                255,
                (&raw const *reason).cast(),
                &mut id,
            )
        };
        let assertion = if kr == 0 {
            Some(id)
        } else {
            tracing::warn!(kr, "failed to create the sleep assertion");
            None
        };
        if let Some(hold) = held.as_mut() {
            hold.assertion = assertion;
            return;
        }
        let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
                | NSActivityOptions::LatencyCritical,
            &NSString::from_str("Kopuz Background Audio Playback"),
        );
        *held = Some(PlayingHold {
            assertion,
            activity,
        });
    });
}

pub fn init() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        autoreleasepool(|_| unsafe {
            let session = AVAudioSession::sharedInstance();
            if let Some(category) = AVAudioSessionCategoryPlayback {
                if let Err(e) = session.setCategory_error(category) {
                    tracing::warn!(error = ?e, "failed to set AVAudioSession category");
                }
                if let Err(e) = session.setActive_error(true) {
                    tracing::warn!(error = ?e, "failed to activate AVAudioSession");
                } else {
                    tracing::debug!("AVAudioSession configured for background playback");
                }
            } else {
                tracing::error!("AVAudioSessionCategoryPlayback not available");
            }

            let center = MPRemoteCommandCenter::sharedCommandCenter();

            center.playCommand().addTargetWithHandler(&RcBlock::new(
                move |_: NonNull<MPRemoteCommandEvent>| {
                    dispatch_event(SystemEvent::Play);
                    MPRemoteCommandHandlerStatus::Success
                },
            ));

            center.pauseCommand().addTargetWithHandler(&RcBlock::new(
                move |_: NonNull<MPRemoteCommandEvent>| {
                    dispatch_event(SystemEvent::Pause);
                    MPRemoteCommandHandlerStatus::Success
                },
            ));

            center
                .togglePlayPauseCommand()
                .addTargetWithHandler(&RcBlock::new(move |_: NonNull<MPRemoteCommandEvent>| {
                    dispatch_event(SystemEvent::Toggle);
                    MPRemoteCommandHandlerStatus::Success
                }));

            center
                .nextTrackCommand()
                .addTargetWithHandler(&RcBlock::new(move |_: NonNull<MPRemoteCommandEvent>| {
                    dispatch_event(SystemEvent::Next);
                    MPRemoteCommandHandlerStatus::Success
                }));

            center
                .previousTrackCommand()
                .addTargetWithHandler(&RcBlock::new(move |_: NonNull<MPRemoteCommandEvent>| {
                    dispatch_event(SystemEvent::Prev);
                    MPRemoteCommandHandlerStatus::Success
                }));

            center
                .changePlaybackPositionCommand()
                .addTargetWithHandler(&RcBlock::new(
                    move |event: NonNull<MPRemoteCommandEvent>| {
                        match event
                            .as_ref()
                            .downcast_ref::<MPChangePlaybackPositionCommandEvent>()
                        {
                            Some(event) => {
                                dispatch_event(SystemEvent::Seek(event.positionTime()));
                                MPRemoteCommandHandlerStatus::Success
                            }
                            None => MPRemoteCommandHandlerStatus::CommandFailed,
                        }
                    },
                ));
        });
    });
}

/// Cached `MPMediaItemArtwork` keyed by source path and file stamp. Building
/// one decodes the whole image file, far too slow to repeat on every position
/// push (scrubbing floods them); a cache hit is just a retain.
struct ArtworkCache {
    path: String,
    stamp: Option<(u64, Option<SystemTime>)>,
    artwork: Retained<MPMediaItemArtwork>,
}

unsafe impl Send for ArtworkCache {}

static ARTWORK_CACHE: StdMutex<Option<ArtworkCache>> = StdMutex::new(None);

fn file_stamp(path: &str) -> Option<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

fn artwork_for_path(path: &str) -> Option<Retained<MPMediaItemArtwork>> {
    let stamp = file_stamp(path);
    let mut cache = ARTWORK_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = cache.as_ref()
        && c.path == path
        && c.stamp == stamp
    {
        return Some(c.artwork.clone());
    }

    let artwork = autoreleasepool(|_| unsafe {
        let ns_path = NSString::from_str(path);
        let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path)?;
        let bounds = image.size();
        let handler = RcBlock::new(move |_size: CGSize| NonNull::from(&*image));
        Some(MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            bounds,
            &handler,
        ))
    })?;
    *cache = Some(ArtworkCache {
        path: path.to_string(),
        stamp,
        artwork: artwork.clone(),
    });
    Some(artwork)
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
    init();

    autoreleasepool(|_| unsafe {
        let center = MPNowPlayingInfoCenter::defaultCenter();

        let title_ns = NSString::from_str(title);
        let artist_ns = NSString::from_str(artist);
        let album_ns = NSString::from_str(album);
        let duration_ns = NSNumber::numberWithDouble(duration);
        let position_ns = NSNumber::numberWithDouble(position);
        let rate_ns = NSNumber::numberWithDouble(if playing { 1.0 } else { 0.0 });

        let info = NSMutableDictionary::<NSString, AnyObject>::new();

        info.insert(MPMediaItemPropertyTitle, title_ns.as_ref());
        info.insert(MPMediaItemPropertyArtist, artist_ns.as_ref());
        info.insert(MPMediaItemPropertyAlbumTitle, album_ns.as_ref());
        info.insert(MPMediaItemPropertyPlaybackDuration, duration_ns.as_ref());
        info.insert(
            MPNowPlayingInfoPropertyElapsedPlaybackTime,
            position_ns.as_ref(),
        );
        info.insert(MPNowPlayingInfoPropertyPlaybackRate, rate_ns.as_ref());

        if let Some(retained) = artwork_path.and_then(artwork_for_path) {
            info.insert(MPMediaItemPropertyArtwork, retained.as_ref());
        }

        center.setNowPlayingInfo(Some(&info));
    });
}
