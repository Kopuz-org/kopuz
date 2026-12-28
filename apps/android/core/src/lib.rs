//! The daemon core inside the Compose app's process, served over gRPC on a Unix socket in the
//! app's private files directory: its 0600 mode and the directory's owner are the access control.

#![cfg(target_os = "android")]

mod botguard;
mod js;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, mpsc};

use jni::JNIEnv;
use jni::objects::{JClass, JObject};
use jni::sys::jstring;

static SOCKET: OnceLock<PathBuf> = OnceLock::new();
static LOG_GUARD: OnceLock<kopuzd::LogGuard> = OnceLock::new();

/// `KopuzCore.nativeStart(context)`: start the core once and answer the socket path, or null.
#[unsafe(no_mangle)]
pub extern "system" fn Java_moe_kopuz_kopuz_compose_KopuzCore_nativeStart<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    context: JObject<'local>,
) -> jstring {
    init_logging();
    match start(&mut env, &context) {
        Ok(path) => env
            .new_string(path.to_string_lossy())
            .map(|path| path.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(error) => {
            log::error!("kopuz core: {error}");
            std::ptr::null_mut()
        }
    }
}

fn init_logging() {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("kopuz-core"),
    );
}

fn start(env: &mut JNIEnv, context: &JObject) -> Result<PathBuf, String> {
    static STARTING: Mutex<()> = Mutex::new(());
    let _starting = STARTING.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(path) = SOCKET.get() {
        return Ok(path.clone());
    }

    bind_context(env, context)?;
    if let Err(error) = js::install(env) {
        log::warn!("kopuz core: no JavaScript sandbox, YouTube falls back to unciphered streams: {error}");
    }
    if let Err(error) = botguard::install(env) {
        log::warn!(
            "kopuz core: no BotGuard WebView, free YouTube streams stop at the first range: {error}"
        );
    }
    let dir = prepare_environment()?;
    if let Some(guard) = kopuzd::init_embedded_logging(dir.join("logs")) {
        let _ = LOG_GUARD.set(guard);
    }
    init_tls();

    let socket = dir.join("kopuzd.sock");
    let args = kopuz_core::boot::CoreArgs {
        db_path: Some(dir.join("kopuz.db").to_string_lossy().into_owned()),
        ..Default::default()
    };
    let (ready_tx, ready_rx) = mpsc::channel();
    let served = socket.clone();
    std::thread::Builder::new()
        .name("kopuz-core".into())
        .spawn(move || {
            kopuz_core::boot::prepare_thread();
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .thread_name("kopuz-core-rt")
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready_tx.send(Err(format!("runtime: {error}")));
                    return;
                }
            };
            runtime.block_on(async move {
                let core = match kopuz_core::boot::assemble(&args).await {
                    Ok(core) => core,
                    Err(error) => {
                        let _ = ready_tx.send(Err(error.to_string()));
                        return;
                    }
                };
                let serve = match kopuzd::listen(&core, &served) {
                    Ok(serve) => serve,
                    Err(error) => {
                        let _ = ready_tx.send(Err(format!("socket: {error}")));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                if let Err(error) = serve.await {
                    log::error!("kopuz core: server stopped: {error}");
                }
                drop(core);
            });
        })
        .map_err(|error| format!("core thread: {error}"))?;

    match ready_rx.recv() {
        Ok(Ok(())) => {
            log::info!("kopuz core serving {}", socket.display());
            let _ = SOCKET.set(socket.clone());
            Ok(socket)
        }
        Ok(Err(error)) => Err(error),
        Err(_) => Err("the core thread stopped before it was ready".into()),
    }
}

/// Hand the JVM and the application context to `ndk_context`, where the player, the database
/// and collation look for them; NativeActivity did this for the GPUI app.
fn bind_context(env: &mut JNIEnv, context: &JObject) -> Result<(), String> {
    let vm = env.get_java_vm().map_err(|error| format!("vm: {error}"))?;
    let app = env
        .call_method(
            context,
            "getApplicationContext",
            "()Landroid/content/Context;",
            &[],
        )
        .and_then(|value| value.l())
        .map_err(|error| format!("application context: {error}"))?;
    let global = env
        .new_global_ref(app)
        .map_err(|error| format!("context ref: {error}"))?;
    let raw = global.as_obj().as_raw();
    // The process keeps the context for its whole life, so the reference is never released.
    std::mem::forget(global);
    // SAFETY: both pointers stay valid for the life of the process; this runs once, under STARTING.
    unsafe {
        ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), raw.cast());
    }
    Ok(())
}

/// Point `HOME` and `TMPDIR` into the files directory: an app has no writable home, and the
/// core's caches resolve from it.
fn prepare_environment() -> Result<PathBuf, String> {
    let dir = db::config_dir();
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).map_err(|error| format!("{}: {error}", tmp.display()))?;
    // SAFETY: runs before the core starts any thread of its own, under STARTING.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("TMPDIR", &tmp);
    }
    Ok(dir)
}

/// Give rustls a process-wide CryptoProvider and the Android trust store before
/// any TLS connection; rustls panics on first use otherwise.
fn init_tls() {
    kopuz_core::boot::ensure_crypto_provider();
    let ctx = ndk_context::android_context();
    // SAFETY: `bind_context` stored both, and they outlive the process's use of them.
    let vm = unsafe { jni22::JavaVM::from_raw(ctx.vm().cast()) };
    let raw_context = ctx.context().cast();
    let result = vm.attach_current_thread(|env| {
        // SAFETY: `raw_context` is the global reference `bind_context` leaked.
        let context = unsafe { jni22::objects::JObject::from_raw(env, raw_context) };
        rustls_platform_verifier::android::init_with_env(env, context)
    });
    if let Err(error) = result {
        let error: jni22::errors::Error = error;
        log::warn!("kopuz core: tls: {error}");
    }
}
