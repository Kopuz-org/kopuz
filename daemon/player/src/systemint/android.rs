use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Copy)]
pub enum SystemEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Stop,
    /// Dragging the notification's progress bar: absolute target in seconds.
    Seek(f64),
    /// Notification shuffle button. The notification has no authority over the
    /// mode — the queue does — so a tap asks for a flip rather than a value.
    ToggleShuffle,
    /// Notification repeat button, cycling off → queue → track.
    CycleRepeat,
}

/// Mirrors the desktop `RepeatMode` so the UI can push one mode enum to every
/// platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    Playlist,
    Track,
}

impl RepeatMode {
    /// Matches `MediaSessionHelper.REPEAT_*`.
    fn as_java(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Playlist => 1,
            Self::Track => 2,
        }
    }
}

static JVM: OnceLock<JavaVM> = OnceLock::new();

static CLASSLOADER: OnceLock<GlobalRef> = OnceLock::new();
type BackgroundHandler = Arc<Mutex<Option<Box<dyn Fn(SystemEvent) + Send + Sync>>>>;
static BACKGROUND_HANDLER: OnceLock<BackgroundHandler> = OnceLock::new();

fn get_bg_handler() -> BackgroundHandler {
    BACKGROUND_HANDLER
        .get_or_init(|| Arc::new(Mutex::new(None)))
        .clone()
}

pub fn set_background_handler(handler: impl Fn(SystemEvent) + Send + Sync + 'static) {
    let binding = get_bg_handler();
    let mut guard = binding.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Box::new(handler));
}

fn dispatch_event(event: SystemEvent) -> bool {
    if let Ok(guard) = get_bg_handler().lock()
        && let Some(ref handler) = *guard
    {
        handler(event);
        return true;
    }
    false
}

/// Borrow the Android `Context` from `ndk_context`, returning `None` if null.
fn android_context_obj<'local>() -> Option<JObject<'local>> {
    let raw = ndk_context::android_context().context();
    if raw.is_null() {
        None
    } else {
        Some(unsafe { JObject::from_raw(raw.cast()) })
    }
}

pub fn init() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm();
        if vm_ptr.is_null() {
            return;
        }
        match unsafe { JavaVM::from_raw(vm_ptr.cast()) } {
            Ok(vm) => {
                let _ = JVM.set(vm);
                cache_classloader();
                init_media_session();
            }
            Err(e) => tracing::warn!(error = %e, "failed to capture JVM"),
        }
    });
}

fn cache_classloader() {
    let vm = match JVM.get() {
        Some(v) => v,
        None => return,
    };
    let mut env = match vm.attach_current_thread() {
        Ok(e) => e,
        Err(_) => return,
    };
    let ctx = ndk_context::android_context();
    let raw = ctx.context();
    if raw.is_null() {
        tracing::warn!("null activity context; skipping classloader cache");
        return;
    }

    let activity = unsafe { JObject::from_raw(raw.cast()) };
    let result: Result<(), jni::errors::Error> = (|| {
        let cl = env
            .call_method(
                &activity,
                "getClassLoader",
                "()Ljava/lang/ClassLoader;",
                &[],
            )?
            .l()?;
        let global = env.new_global_ref(&cl)?;
        let _ = CLASSLOADER.set(global);
        Ok(())
    })();
    if let Err(e) = result {
        tracing::warn!(error = %e, "failed to cache classloader");
        clear_jni_exception(&mut env);
    }
}

fn find_app_class<'a>(env: &mut JNIEnv<'a>, name: &str) -> Result<JClass<'a>, jni::errors::Error> {
    if let Some(cl) = CLASSLOADER.get() {
        let dot_name = env.new_string(name.replace('/', "."))?;
        let class_obj = env
            .call_method(
                cl.as_obj(),
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&dot_name)],
            )?
            .l()?;
        Ok(JClass::from(class_obj))
    } else {
        env.find_class(name)
    }
}

fn init_media_session() {
    let vm = match JVM.get() {
        Some(v) => v,
        None => return,
    };
    let mut env = match vm.attach_current_thread() {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!(error = %e, "attach_current_thread failed");
            return;
        }
    };
    let Some(activity) = android_context_obj() else {
        tracing::warn!("null android context; skipping MediaSessionHelper.init");
        return;
    };
    let result: Result<(), jni::errors::Error> = (|| {
        let class = find_app_class(&mut env, "moe/kopuz/kopuz/MediaSessionHelper")?;
        env.call_static_method(
            &class,
            "init",
            "(Landroid/content/Context;)V",
            &[JValue::Object(&activity)],
        )?
        .v()?;
        Ok(())
    })();
    if let Err(e) = result {
        tracing::warn!(error = %e, "MediaSessionHelper.init failed");
        clear_jni_exception(&mut env);
    }
}

fn dir_via_jni(method: &str) -> Option<String> {
    init();
    let vm = JVM.get()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = android_context_obj()?;
    let r: Result<String, jni::errors::Error> = (|| {
        let file = env
            .call_method(&activity, method, "()Ljava/io/File;", &[])?
            .l()?;
        let path = env
            .call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[])?
            .l()?;
        Ok(env.get_string(&JString::from(path))?.into())
    })();
    r.map_err(|_| {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
    })
    .ok()
}

pub fn get_files_dir() -> Option<String> {
    dir_via_jni("getFilesDir").or_else(|| {
        std::env::var("FILES_DIR").ok().or_else(|| {
            let home = std::env::var("HOME").ok()?;
            if home.contains("moe.kopuz.kopuz") {
                Some(format!("{}/files", home))
            } else {
                None
            }
        })
    })
}

pub fn get_android_music_dir() -> Option<String> {
    init();
    let vm = JVM.get()?;
    let mut env = vm.attach_current_thread().ok()?;
    let result: Result<String, jni::errors::Error> = (|env: &mut JNIEnv| {
        let env_class = env.find_class("android/os/Environment")?;
        let dir_type = env.new_string("Music")?;
        let file = env
            .call_static_method(
                env_class,
                "getExternalStoragePublicDirectory",
                "(Ljava/lang/String;)Ljava/io/File;",
                &[JValue::Object(&dir_type)],
            )?
            .l()?;
        let path = env
            .call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[])?
            .l()?;
        Ok(env.get_string(&JString::from(path))?.into())
    })(&mut env);
    if let Err(e) = result {
        tracing::warn!(error = %e, "get_android_music_dir failed");
        clear_jni_exception(&mut env);
        None
    } else {
        result.ok()
    }
}

/// Normalises an artwork URL to something Kotlin can consume:
/// - `artwork://local?p=…` → decoded absolute file path
/// - `http(s)://…`         → passed through as-is for Kotlin to download
/// - anything else         → None
fn normalize_artwork(url: &str) -> Option<String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return Some(url.to_string());
    }
    let query = url.strip_prefix("artwork://local?")?;
    let encoded = query.split('&').find_map(|kv| {
        let mut parts = kv.splitn(2, '=');
        if parts.next() == Some("p") {
            parts.next()
        } else {
            None
        }
    })?;
    let decoded = percent_decode(encoded);
    let path = if decoded.starts_with("/~") {
        std::env::var("HOME")
            .ok()
            .map(|h| decoded.replacen("/~", &h, 1))
            .unwrap_or(decoded)
    } else if decoded.starts_with('~') {
        std::env::var("HOME")
            .ok()
            .map(|h| decoded.replacen('~', &h, 1))
            .unwrap_or(decoded)
    } else {
        decoded
    };
    Some(path)
}

/// Cache of the last decoded `data:` artwork: (content hash, written file path).
/// The player re-sends the same artwork every position tick (~1s); without this
/// we'd base64-decode and rewrite the file each tick.
static LAST_DATA_ART: Mutex<Option<(u64, String)>> = Mutex::new(None);

/// Resolve an artwork URL to something `MediaSessionHelper` can load: an http(s)
/// URL, a local file path, or — for the base64 `data:` URLs the Android UI uses —
/// a file decoded into app storage (the notification can't render a data URL).
fn resolve_artwork(url: &str) -> Option<String> {
    let resolved = if url.starts_with("data:") {
        data_url_to_file(url)
    } else if let Some(stripped) = url.strip_prefix("file://") {
        Some(stripped.to_string())
    } else if url.starts_with('/') {
        Some(url.to_string())
    } else {
        normalize_artwork(url)
    };
    tracing::trace!(
        input = &url[..url.floor_char_boundary(48)],
        ?resolved,
        "resolve_artwork"
    );
    resolved
}

/// Decode a `data:<mime>;base64,<payload>` URL to a file under the app's files dir
/// and return its path. Cached by content hash so repeated identical updates reuse
/// the same file instead of rewriting it.
fn data_url_to_file(url: &str) -> Option<String> {
    use base64::{Engine as _, engine::general_purpose};
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let meta = url.strip_prefix("data:")?;
    let comma = meta.find(',')?;
    let header = &meta[..comma];
    let payload = &meta[comma + 1..];
    if !header.contains("base64") {
        return None;
    }
    let ext = if header.contains("image/png") {
        "png"
    } else if header.contains("image/webp") {
        "webp"
    } else if header.contains("image/gif") {
        "gif"
    } else {
        "jpg"
    };

    let mut hasher = DefaultHasher::new();
    payload.hash(&mut hasher);
    let hash = hasher.finish();

    if let Ok(guard) = LAST_DATA_ART.lock()
        && let Some((last_hash, path)) = guard.as_ref()
        && *last_hash == hash
        && std::path::Path::new(path).exists()
    {
        return Some(path.clone());
    }

    let files_dir = get_files_dir()?;
    let path = format!("{files_dir}/np_art_{hash}.{ext}");
    let bytes = general_purpose::STANDARD.decode(payload).ok()?;
    std::fs::write(&path, &bytes).ok()?;
    if let Ok(mut guard) = LAST_DATA_ART.lock() {
        if let Some((_, old_path)) = guard.as_ref()
            && old_path != &path
        {
            let _ = std::fs::remove_file(old_path);
        }
        *guard = Some((hash, path.clone()));
    }
    Some(path)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h1), Some(h2)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h1 << 4) | h2);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_now_playing(
    title: &str,
    artist: &str,
    album: &str,
    duration: f64,
    position: f64,
    playing: bool,
    speed: f32,
    artwork_path: Option<&str>,
) {
    init();
    let vm = match JVM.get() {
        Some(v) => v,
        None => return,
    };
    let mut env = match vm.attach_current_thread() {
        Ok(e) => e,
        Err(_) => return,
    };
    let Some(activity) = android_context_obj() else {
        return;
    };
    let duration_ms = (duration * 1000.0) as i64;
    let position_ms = (position * 1000.0) as i64;
    let resolved_art = artwork_path.and_then(resolve_artwork);
    let result: Result<(), jni::errors::Error> = (|| {
        let class = find_app_class(&mut env, "moe/kopuz/kopuz/MediaSessionHelper")?;
        let j_title = env.new_string(title)?;
        let j_artist = env.new_string(artist)?;
        let j_album = env.new_string(album)?;
        let null_obj = JObject::null();
        let j_art_owned;
        let j_art: &JObject = if let Some(ref path) = resolved_art {
            j_art_owned = env.new_string(path)?;
            &j_art_owned
        } else {
            &null_obj
        };
        env.call_static_method(
            &class,
            "updateNowPlaying",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JJZFLjava/lang/String;)V",
            &[
                JValue::Object(&activity),
                JValue::Object(&j_title),
                JValue::Object(&j_artist),
                JValue::Object(&j_album),
                JValue::Long(duration_ms),
                JValue::Long(position_ms),
                JValue::Bool(playing as u8),
                JValue::Float(speed),
                JValue::Object(j_art),
            ],
        )?
        .v()?;
        Ok(())
    })();
    if let Err(e) = result {
        tracing::warn!(error = %e, "MediaSessionHelper.updateNowPlaying failed");
        clear_jni_exception(&mut env);
    }
}

/// Push the queue's shuffle/repeat state to the notification so its buttons show
/// what is actually in effect.
pub fn update_modes(shuffle: bool, repeat: RepeatMode) {
    init();
    let Some(vm) = JVM.get() else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let Some(activity) = android_context_obj() else {
        return;
    };
    let result: Result<(), jni::errors::Error> = (|env: &mut JNIEnv| {
        let class = find_app_class(env, "moe/kopuz/kopuz/MediaSessionHelper")?;
        env.call_static_method(
            &class,
            "updateModes",
            "(Landroid/content/Context;ZI)V",
            &[
                JValue::Object(&activity),
                JValue::Bool(shuffle as u8),
                JValue::Int(repeat.as_java()),
            ],
        )?
        .v()?;
        Ok(())
    })(&mut env);
    if let Err(e) = result {
        tracing::warn!(error = %e, "MediaSessionHelper.updateModes failed");
        clear_jni_exception(&mut env);
    }
}

pub fn stop_session() {
    let vm = match JVM.get() {
        Some(v) => v,
        None => return,
    };
    let mut env = match vm.attach_current_thread() {
        Ok(e) => e,
        Err(_) => return,
    };
    let Some(activity) = android_context_obj() else {
        return;
    };
    let result: Result<(), jni::errors::Error> = (|| {
        let class = find_app_class(&mut env, "moe/kopuz/kopuz/MediaSessionHelper")?;
        env.call_static_method(
            &class,
            "stopSession",
            "(Landroid/content/Context;)V",
            &[JValue::Object(&activity)],
        )?
        .v()?;
        Ok(())
    })();
    if let Err(e) = result {
        tracing::warn!(error = %e, "MediaSessionHelper.stopSession failed");
        clear_jni_exception(&mut env);
    }
}

fn clear_jni_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

/// `seek:<ms>` from `MediaSessionHelper.onSeekTo`, as seconds.
fn parse_seek(action: &str) -> Option<f64> {
    let ms: u64 = action.strip_prefix("seek:")?.parse().ok()?;
    Some(ms as f64 / 1000.0)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_moe_kopuz_kopuz_MediaReceiver_nativeOnAction(
    mut env: JNIEnv,
    _class: JClass,
    action: JString,
) -> jni::sys::jboolean {
    let action_str: String = match env.get_string(&action) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    let handled = match action_str.as_str() {
        "duck" => {
            crate::engine::DUCKING.store(true, Ordering::Relaxed);
            true
        }
        "unduck" => {
            crate::engine::DUCKING.store(false, Ordering::Relaxed);
            true
        }
        "play" => dispatch_event(SystemEvent::Play),
        "pause" => dispatch_event(SystemEvent::Pause),
        "toggle" => dispatch_event(SystemEvent::Toggle),
        "next" => dispatch_event(SystemEvent::Next),
        "prev" => dispatch_event(SystemEvent::Prev),
        "stop" => dispatch_event(SystemEvent::Stop),
        "shuffle" => dispatch_event(SystemEvent::ToggleShuffle),
        "loop" => dispatch_event(SystemEvent::CycleRepeat),
        "folder-cancelled" => {
            finish_folder_pick(None);
            true
        }
        "folder-unsupported" => {
            tracing::warn!("picked folder has no filesystem path (not on device storage)");
            finish_folder_pick(None);
            true
        }
        "media-granted" => true,
        "media-denied" => {
            tracing::warn!("media permission denied — the library scan cannot read shared storage");
            true
        }
        other => {
            if let Some(path) = other.strip_prefix("folder-picked:") {
                finish_folder_pick(Some(path.to_owned()));
                true
            } else if let Some(seconds) = parse_seek(other) {
                dispatch_event(SystemEvent::Seek(seconds))
            } else {
                false
            }
        }
    };
    handled.into()
}

/// Open the in-app sign-in browser (`LoginActivity`) at `url`, wiping WebView
/// cookies first so only the fresh session satisfies the caller's poll.
pub fn login_open(url: &str) -> Result<(), String> {
    init();
    let vm = JVM.get().ok_or("Android sign-in is not initialized")?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| error.to_string())?;
    let activity = android_context_obj().ok_or("Android context is not available")?;
    let result: Result<(), jni::errors::Error> = (|env: &mut JNIEnv| {
        let class = find_app_class(env, "moe/kopuz/kopuz/LoginActivity")?;
        let j_url = env.new_string(url)?;
        env.call_static_method(
            &class,
            "open",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(&activity), JValue::Object(&j_url)],
        )?
        .v()?;
        Ok(())
    })(&mut env);
    if let Err(e) = result {
        tracing::warn!(error = %e, "LoginActivity.open failed");
        clear_jni_exception(&mut env);
        return Err("Could not open the sign-in WebView".into());
    }
    Ok(())
}

/// The `Cookie:`-header string the WebView holds for `url`, if any.
pub fn login_cookies(url: &str) -> Option<String> {
    let vm = JVM.get()?;
    let mut env = vm.attach_current_thread().ok()?;
    let result: Result<Option<String>, jni::errors::Error> = (|env: &mut JNIEnv| {
        let class = find_app_class(env, "moe/kopuz/kopuz/LoginActivity")?;
        let j_url = env.new_string(url)?;
        let obj = env
            .call_static_method(
                &class,
                "cookies",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&j_url)],
            )?
            .l()?;
        if obj.is_null() {
            Ok(None)
        } else {
            Ok(Some(env.get_string(&JString::from(obj))?.into()))
        }
    })(&mut env);
    match result {
        Ok(cookies) => cookies,
        Err(e) => {
            tracing::warn!(error = %e, "LoginActivity.cookies failed");
            clear_jni_exception(&mut env);
            None
        }
    }
}

/// Whether the sign-in browser is still on screen; `false` after the user
/// backs out, which the polling caller reports as a cancelled sign-in.
pub fn login_is_open() -> bool {
    let Some(vm) = JVM.get() else {
        return false;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    let result: Result<bool, jni::errors::Error> = (|env: &mut JNIEnv| {
        let class = find_app_class(env, "moe/kopuz/kopuz/LoginActivity")?;
        env.call_static_method(&class, "isOpen", "()Z", &[])?.z()
    })(&mut env);
    match result {
        Ok(open) => open,
        Err(e) => {
            tracing::warn!(error = %e, "LoginActivity.isOpen failed");
            clear_jni_exception(&mut env);
            false
        }
    }
}

/// Dismiss the sign-in browser once the caller has what it needs.
pub fn login_close() {
    let Some(vm) = JVM.get() else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let result: Result<(), jni::errors::Error> = (|env: &mut JNIEnv| {
        let class = find_app_class(env, "moe/kopuz/kopuz/LoginActivity")?;
        env.call_static_method(&class, "close", "()V", &[])?.v()?;
        Ok(())
    })(&mut env);
    if let Err(e) = result {
        tracing::warn!(error = %e, "LoginActivity.close failed");
        clear_jni_exception(&mut env);
    }
}

/// Calls a static `SpotifyApp` method that takes the context and maybe a string, for its boolean answer.
fn spotify_call(method: &str, uri: Option<&str>) -> bool {
    init();
    let Some(vm) = JVM.get() else {
        return false;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    let Some(context) = android_context_obj() else {
        return false;
    };
    let result: Result<bool, jni::errors::Error> = (|env: &mut JNIEnv| {
        let class = find_app_class(env, "moe/kopuz/kopuz/SpotifyApp")?;
        match uri {
            Some(uri) => {
                let j_uri = env.new_string(uri)?;
                env.call_static_method(
                    &class,
                    method,
                    "(Landroid/content/Context;Ljava/lang/String;)Z",
                    &[JValue::Object(&context), JValue::Object(&j_uri)],
                )?
                .z()
            }
            None => env
                .call_static_method(
                    &class,
                    method,
                    "(Landroid/content/Context;)Z",
                    &[JValue::Object(&context)],
                )?
                .z(),
        }
    })(&mut env);
    result.unwrap_or_else(|error| {
        tracing::warn!(%error, method, "SpotifyApp call failed");
        clear_jni_exception(&mut env);
        false
    })
}

/// Whether the official Spotify app is installed, the only way Spotify plays on Android.
pub fn spotify_installed() -> bool {
    spotify_call("isInstalled", None)
}

/// Start the Spotify app's process in the background so it registers as a Connect device.
pub fn spotify_wake_quietly() -> bool {
    spotify_call("wakeQuietly", None)
}

/// Open the Spotify app on `uri`, for when the quiet wake registers no device.
pub fn spotify_open(uri: &str) -> bool {
    spotify_call("open", Some(uri))
}

type FolderReply = tokio::sync::oneshot::Sender<Option<String>>;
static FOLDER_PICK: Mutex<Option<FolderReply>> = Mutex::new(None);

/// Hand the picker's answer to whoever is waiting in `pick_folder`.
fn finish_folder_pick(path: Option<String>) {
    let waiter = FOLDER_PICK.lock().ok().and_then(|mut slot| slot.take());
    if let Some(waiter) = waiter {
        let _ = waiter.send(path);
    }
}

/// Show the system folder picker (Storage Access Framework) and resolve to the
/// picked folder's filesystem path, or `None` when the user backs out or picks a
/// folder from a provider with no path behind it. A second call while one is
/// open supersedes the first, which resolves to `None`.
pub async fn pick_folder() -> Option<String> {
    init();
    let (reply, answer) = tokio::sync::oneshot::channel();
    if let Ok(mut slot) = FOLDER_PICK.lock() {
        *slot = Some(reply);
    }
    let launched = (|| {
        let vm = JVM.get()?;
        let mut env = vm.attach_current_thread().ok()?;
        let result = find_app_class(&mut env, "moe/kopuz/kopuz/AppHost").and_then(|class| {
            env.call_static_method(&class, "pickFolder", "()Z", &[])?
                .z()
        });
        match result {
            Ok(launched) => Some(launched),
            Err(e) => {
                tracing::warn!(error = %e, "AppHost.pickFolder failed");
                clear_jni_exception(&mut env);
                None
            }
        }
    })()
    .unwrap_or(false);
    if !launched {
        finish_folder_pick(None);
    }
    answer.await.ok().flatten()
}
