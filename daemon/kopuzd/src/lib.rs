//! Serving a [`daemon::boot::Core`] over gRPC on a Unix domain socket, or
//! on Windows a named pipe.
//!
//! The core knows nothing about this crate: it is a library of services with
//! a `LocalApi` over them. Here it gains a wire (see `proto/kopuz.proto`), a
//! socket, and -- in the `kopuzd` binary -- a process lifecycle.
//!
//! The socket path is the whole rendezvous: a frontend opens it or it does
//! not exist. Its 0600 mode is the access control, so the channel carries no
//! credentials; the pipe carries a DACL that draws the same line (see
//! `proto::pipe`). A daemon started with `--listen` also serves plain HTTP/2
//! on whatever address it is given, with no credentials either, so privileged
//! host-mutating operations (plugin management, daemon updates, configuration
//! and credential writes, disk deletions, and Hub authentication/key
//! management) are refused over TCP and require the local socket or pipe.
//! Reflection is on:
//!
//! ```sh
//! kopuzd
//! grpcurl -unix -plaintext \
//!   $XDG_RUNTIME_DIR/kopuz/kopuzd.sock kopuz.v1.Kopuz/GetPlayerState
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use daemon::boot::{Core, CoreArgs};

pub mod identity;
pub mod service;
pub mod updates;

pub use service::{GrpcState, bind_socket, serve, serve_tcp};

/// What the daemon binary needs on top of a core.
#[derive(Debug, Default)]
pub struct ServeArgs {
    pub socket: Option<PathBuf>,
    /// A TCP address to serve on as well.
    pub listen: Option<std::net::SocketAddr>,
    pub db_path: Option<String>,
    pub identity: Option<identity::AppIdentity>,
    /// Start in offline mode: listings and playback keep to downloads and cached songs until `SetOffline` leaves it.
    pub offline: bool,
    /// Exit once no app has been connected for a while and nothing plays: the daemon an app starts for itself.
    pub exit_with_app: bool,
}

impl ServeArgs {
    fn core(&self) -> CoreArgs {
        CoreArgs {
            db_path: self.db_path.clone(),
            offline: self.offline,
        }
    }
}

pub use proto::default_socket_path;

/// Only the kopuzd binary updates itself: a frontend that hosts the core ships its own updater.
fn state(
    core: &Core,
    updater: Option<&Arc<updates::Updater>>,
    clients: &service::Clients,
) -> Arc<GrpcState> {
    Arc::new(GrpcState {
        api: core.api.clone(),
        artwork: Some(core.artwork.clone()),
        session: core.session.clone(),
        updater: updater.cloned(),
        started: Instant::now(),
        clients: clients.clone(),
    })
}

/// Bind the socket, then hand back the future that serves the core on it
/// until the server stops. The address is released with the listener, so a
/// path that could not be bound is never touched.
pub fn listen(
    core: &Core,
    socket: &Path,
) -> std::io::Result<impl std::future::Future<Output = std::io::Result<()>> + use<>> {
    let listener = bind_socket(socket)?;
    tracing::info!(path = %socket.display(), "kopuzd listening");
    Ok(serve(
        listener,
        state(core, None, &service::Clients::default()),
    ))
}

/// The TCP address the `listen_address` setting names, for a daemon that `--listen` gave none.
pub async fn configured_listen(core: &Core) -> Option<std::net::SocketAddr> {
    let system = core.config_service.snapshot().await.system;
    let address = system.listen_socket_address();
    if address.is_none() && !system.listen_address.trim().is_empty() {
        tracing::warn!(
            address = %system.listen_address,
            "listen_address is not an <ip>:<port>; serving the socket alone"
        );
    }
    address
}

async fn bind_tcp(address: std::net::SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let listener = tokio::net::TcpListener::bind(address).await?;
    tracing::info!(bound = %listener.local_addr()?, "kopuzd listening on tcp");
    Ok(listener)
}

async fn bind_tcp_listener(
    cli_listen: Option<std::net::SocketAddr>,
    config_listen: Option<std::net::SocketAddr>,
) -> std::io::Result<Option<tokio::net::TcpListener>> {
    match (cli_listen, config_listen) {
        (Some(address), _) => Ok(Some(bind_tcp(address).await?)),
        (None, Some(address)) => match bind_tcp(address).await {
            Ok(listener) => Ok(Some(listener)),
            Err(error) => {
                tracing::warn!(
                    %address,
                    %error,
                    "could not bind configured listen_address; serving the socket alone"
                );
                Ok(None)
            }
        },
        (None, None) => Ok(None),
    }
}

async fn serve_tcp_if(
    tcp: Option<tokio::net::TcpListener>,
    state: Arc<GrpcState>,
) -> std::io::Result<()> {
    match tcp {
        Some(listener) => serve_tcp(listener, state).await,
        None => std::future::pending().await,
    }
}

const APP_START_GRACE: std::time::Duration = std::time::Duration::from_secs(15);
const APP_GONE_AFTER: std::time::Duration = std::time::Duration::from_secs(1);
const EXTERNAL_PAUSE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Copy)]
struct AppGoneGrace {
    start: std::time::Duration,
    disconnect: std::time::Duration,
}

async fn wait_apps_gone<R, RFut, P, PFut>(
    clients: &service::Clients,
    mut events: tokio::sync::broadcast::Receiver<api::ApiEvent>,
    mut playing: bool,
    grace: AppGoneGrace,
    mut refresh_playing: R,
    mut on_orphaned_playback: P,
) where
    R: FnMut() -> RFut,
    RFut: std::future::Future<Output = bool>,
    P: FnMut() -> PFut,
    PFut: std::future::Future<Output = ()>,
{
    let mut clients_rx = clients.subscribe();
    let mut gone_at: Option<tokio::time::Instant> = None;
    loop {
        let (count, ever_connected) = *clients_rx.borrow_and_update();
        if count != 0 {
            gone_at = None;
        } else if gone_at.is_none() {
            let wait = if ever_connected {
                grace.disconnect
            } else {
                grace.start
            };
            gone_at = Some(tokio::time::Instant::now() + wait);
        }

        let sleep = async {
            match gone_at {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending().await,
            }
        };

        tokio::select! {
            event = events.recv() => match event {
                Ok(api::ApiEvent::PlayerState(state)) => playing = state.phase == api::Phase::Playing,
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    playing = refresh_playing().await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            },
            changed = clients_rx.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            () = sleep => {
                let (count, _) = *clients_rx.borrow();
                if count == 0 {
                    if playing {
                        on_orphaned_playback().await;
                        let (count, _) = *clients_rx.borrow_and_update();
                        if count != 0 {
                            gone_at = None;
                            continue;
                        }
                    }
                    return;
                }
                gone_at = None;
            }
        }
    }
}

async fn apps_gone(exit_with_app: bool, core: &Core, clients: &service::Clients) {
    use api::prelude::*;
    if !exit_with_app {
        return std::future::pending().await;
    }
    let events = core.session.subscribe();
    let playing = core
        .api
        .player_state()
        .await
        .is_ok_and(|state| state.phase == api::Phase::Playing);
    let grace = AppGoneGrace {
        start: APP_START_GRACE,
        disconnect: APP_GONE_AFTER,
    };
    wait_apps_gone(
        clients,
        events,
        playing,
        grace,
        || async {
            core.api
                .player_state()
                .await
                .is_ok_and(|state| state.phase == api::Phase::Playing)
        },
        || async {
            tracing::info!("every app is gone with music still playing; pausing it");
            if let Err(error) = core.session.pause_and_wait(EXTERNAL_PAUSE_TIMEOUT).await {
                tracing::warn!(%error, "could not pause the orphaned playback");
            }
        },
    )
    .await;
}

async fn terminate_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        match signal(SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "could not install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    }

    #[cfg(not(unix))]
    std::future::pending::<()>().await;
}

pub async fn run(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let core = daemon::boot::assemble(&args.core()).await?;
    let result = run_assembled(args, &core).await;
    daemon::boot::shutdown(core).await;
    result
}

async fn run_assembled(args: ServeArgs, core: &Core) -> Result<(), Box<dyn std::error::Error>> {
    let Some(socket) = args.socket.clone().or_else(default_socket_path) else {
        return Err("no usable address for the daemon socket".into());
    };

    let listener = bind_socket(&socket)?;
    let clients = service::Clients::default();
    let updater = updates::Updater::new(core.session.clone());
    updater.spawn_checks(core.config_service.clone());
    tracing::info!(path = %socket.display(), "kopuzd listening");
    let config_listen = match args.listen {
        Some(_) => None,
        None => configured_listen(core).await,
    };
    let tcp = bind_tcp_listener(args.listen, config_listen).await?;
    tokio::select! {
        served = serve(listener, state(core, Some(&updater), &clients)) => served.map_err(Into::into),
        served = serve_tcp_if(tcp, state(core, Some(&updater), &clients)) => served.map_err(Into::into),
        signal = tokio::signal::ctrl_c() => {
            signal?;
            tracing::info!("shutting down");
            Ok(())
        }
        () = apps_gone(args.exit_with_app, core, &clients) => {
            tracing::info!("no app left and nothing playing; shutting down");
            Ok(())
        }
        () = updater.exit_requested() => {
            tracing::info!("shutting down to apply an update");
            Ok(())
        }
        () = terminate_signal() => {
            tracing::info!("shutting down");
            Ok(())
        }
    }
}

pub type LogGuard = tracing_appender::non_blocking::WorkerGuard;

fn install_panic_hook(dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panic");
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let _ = utils::logs::write_crash_report_named(
            &dir,
            utils::logs::DAEMON_LATEST,
            message,
            &location,
            &backtrace,
        );
        prev(info);
    }));
}

/// Initialize daemon file logging and panic crash reporting into `dir` for hosts
/// that embed the core in-process (such as the Android app) without running `kopuzd`'s `main`.
pub fn init_embedded_logging(dir: PathBuf) -> Option<LogGuard> {
    use tracing_subscriber::Layer;
    use tracing_subscriber::layer::SubscriberExt;

    if let Err(error) = std::fs::create_dir_all(&dir) {
        tracing::warn!(%error, path = %dir.display(), "no embedded daemon log directory");
        return None;
    }
    utils::logs::set_log_dir(dir.clone());
    utils::logs::rotate_session_log_named(
        &dir,
        utils::logs::DAEMON_LATEST,
        utils::logs::DAEMON_SESSION_PREFIX,
    );
    install_panic_hook(dir.clone());
    let (writer, guard) = tracing_appender::non_blocking(tracing_appender::rolling::never(
        &dir,
        utils::logs::DAEMON_LATEST,
    ));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(writer)
            .with_filter(filter),
    );
    // Use `set_global_default` instead of `try_init` so hosts that already installed
    // `android_logger` as the global `log` logger still attach the tracing file layer.
    let _ = tracing::subscriber::set_global_default(subscriber);
    tracing::info!(
        path = %dir.join(utils::logs::DAEMON_LATEST).display(),
        "embedded daemon log"
    );
    Some(guard)
}

pub fn init_logging() -> Option<LogGuard> {
    use tracing_subscriber::Layer;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let filter = || {
        tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
    };
    let console = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);

    let Some(dir) = log_dir() else {
        tracing_subscriber::registry()
            .with(console.with_filter(filter()))
            .init();
        return None;
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        tracing_subscriber::registry()
            .with(console.with_filter(filter()))
            .init();
        tracing::warn!(%error, path = %dir.display(), "no daemon log directory");
        return None;
    }
    utils::logs::set_log_dir(dir.clone());
    utils::logs::rotate_session_log_named(
        &dir,
        utils::logs::DAEMON_LATEST,
        utils::logs::DAEMON_SESSION_PREFIX,
    );
    install_panic_hook(dir.clone());
    let (writer, guard) = tracing_appender::non_blocking(tracing_appender::rolling::never(
        &dir,
        utils::logs::DAEMON_LATEST,
    ));
    tracing_subscriber::registry()
        .with(console.with_filter(filter()))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter()),
        )
        .init();
    tracing::info!(path = %dir.join(utils::logs::DAEMON_LATEST).display(), "daemon log");
    Some(guard)
}

fn log_dir() -> Option<PathBuf> {
    Some(
        directories::BaseDirs::new()?
            .cache_dir()
            .join(config::flavor::Flavor::current().name())
            .join("logs"),
    )
}

/// A click on Now Playing opens the helper app kopuzd runs as, so it opens the
/// app around it; a quit takes the same way out as SIGTERM.
#[cfg(target_os = "macos")]
fn helper_app_event(event: player::systemint::HelperAppEvent) {
    use player::systemint::HelperAppEvent;
    match event {
        HelperAppEvent::Open => {
            // Opening the bundle kopuzd itself runs from would deliver this event
            // again, without end. Canonical, so a path that reaches the helper
            // through `..` still resolves to the app around it.
            let Some(app) = std::env::current_exe()
                .and_then(std::fs::canonicalize)
                .ok()
                .and_then(|exe| {
                    let app = updates::mac_bundle_of(&exe)?;
                    (!exe.starts_with(app.join("Contents/MacOS"))).then_some(app)
                })
            else {
                return;
            };
            std::thread::spawn(move || {
                if let Err(error) = std::process::Command::new("/usr/bin/open")
                    .arg(&app)
                    .status()
                {
                    tracing::warn!(%error, app = %app.display(), "could not open the app");
                }
            });
        }
        // SAFETY: raise only signals this process; run() handles SIGTERM.
        HelperAppEvent::Quit => unsafe {
            libc::raise(libc::SIGTERM);
        },
    }
}

/// Build a runtime and run the daemon to completion.
///
/// macOS Now Playing and the media-key command center need the process main
/// thread running a CFRunLoop, so there the async work moves to a worker and
/// the main thread parks; elsewhere the runtime keeps the main thread.
pub fn block_on_run(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(identity) = &args.identity {
        identity.apply();
    }
    daemon::boot::prepare_thread();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    #[cfg(target_os = "macos")]
    {
        player::systemint::init();
        player::systemint::register_helper_app(helper_app_event);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        std::thread::spawn(move || {
            let result = runtime.block_on(run(args)).map_err(|e| e.to_string());
            runtime.shutdown_background();
            let _ = done_tx.send(result);
        });
        let mut outcome = Ok(());
        player::systemint::park_main_loop_until(|| match done_rx.try_recv() {
            Ok(result) => {
                outcome = result;
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                outcome = Err("the daemon thread stopped without finishing".to_string());
                true
            }
        });
        outcome.map_err(Into::into)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let result = runtime.block_on(run(args));

        runtime.shutdown_background();
        result
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::{AppGoneGrace, bind_tcp_listener, service, wait_apps_gone};

    #[tokio::test]
    async fn configured_listen_conflict_degrades_while_cli_listen_fails() {
        let occupied = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind occupied port");
        let taken = occupied.local_addr().expect("occupied addr");

        let config_result = bind_tcp_listener(None, Some(taken))
            .await
            .expect("configured listen_address conflict should not crash");
        assert!(config_result.is_none());

        let cli_err = bind_tcp_listener(Some(taken), None)
            .await
            .expect_err("explicit --listen conflict must fail");
        assert_eq!(cli_err.kind(), std::io::ErrorKind::AddrInUse);

        let free = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
        let bound = bind_tcp_listener(None, Some(free))
            .await
            .expect("available configured listen_address binds");
        assert!(bound.is_some());
    }

    #[tokio::test]
    async fn apps_gone_exits_promptly_after_last_client_disconnects() {
        let clients = service::Clients::default();
        let (_events_tx, events_rx) = tokio::sync::broadcast::channel(8);
        let guard = clients.join();
        let wait_clients = clients.clone();
        let task = tokio::spawn(async move {
            wait_apps_gone(
                &wait_clients,
                events_rx,
                false,
                AppGoneGrace {
                    start: Duration::from_secs(10),
                    disconnect: Duration::from_millis(50),
                },
                || async { false },
                || async {},
            )
            .await;
        });

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(!task.is_finished());

        drop(guard);
        tokio::time::timeout(Duration::from_millis(500), task)
            .await
            .expect("should exit promptly once last client leaves")
            .expect("task join");
    }

    #[tokio::test]
    async fn apps_gone_pauses_orphaned_playback_and_exits() {
        let clients = service::Clients::default();
        let (_events_tx, events_rx) = tokio::sync::broadcast::channel(8);
        let paused = Arc::new(AtomicBool::new(false));
        let paused_flag = Arc::clone(&paused);
        let guard = clients.join();
        let wait_clients = clients.clone();
        let task = tokio::spawn(async move {
            wait_apps_gone(
                &wait_clients,
                events_rx,
                true,
                AppGoneGrace {
                    start: Duration::from_secs(10),
                    disconnect: Duration::from_millis(40),
                },
                || async { true },
                move || {
                    let paused_flag = Arc::clone(&paused_flag);
                    async move {
                        paused_flag.store(true, Ordering::SeqCst);
                    }
                },
            )
            .await;
        });

        drop(guard);
        tokio::time::timeout(Duration::from_millis(500), task)
            .await
            .expect("should pause and exit promptly")
            .expect("task join");
        assert!(paused.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn apps_gone_waits_while_another_client_remains() {
        let clients = service::Clients::default();
        let (_events_tx, events_rx) = tokio::sync::broadcast::channel(8);
        let guard1 = clients.join();
        let guard2 = clients.join();
        let wait_clients = clients.clone();
        let task = tokio::spawn(async move {
            wait_apps_gone(
                &wait_clients,
                events_rx,
                false,
                AppGoneGrace {
                    start: Duration::from_secs(10),
                    disconnect: Duration::from_millis(40),
                },
                || async { false },
                || async {},
            )
            .await;
        });

        drop(guard1);
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(!task.is_finished());

        drop(guard2);
        tokio::time::timeout(Duration::from_millis(500), task)
            .await
            .expect("should exit once all clients leave")
            .expect("task join");
    }

    #[tokio::test]
    async fn apps_gone_stays_alive_when_client_reconnects_during_pause() {
        let clients = service::Clients::default();
        let (_events_tx, events_rx) = tokio::sync::broadcast::channel(8);
        let (pause_started_tx, pause_started_rx) = tokio::sync::oneshot::channel();
        let (release_pause_tx, release_pause_rx) = tokio::sync::oneshot::channel();
        let pause_started = Arc::new(tokio::sync::Mutex::new(Some(pause_started_tx)));
        let release_pause = Arc::new(tokio::sync::Mutex::new(Some(release_pause_rx)));
        let guard1 = clients.join();
        let wait_clients = clients.clone();
        let task = tokio::spawn(async move {
            wait_apps_gone(
                &wait_clients,
                events_rx,
                true,
                AppGoneGrace {
                    start: Duration::from_secs(10),
                    disconnect: Duration::from_millis(40),
                },
                || async { true },
                move || {
                    let pause_started = Arc::clone(&pause_started);
                    let release_pause = Arc::clone(&release_pause);
                    async move {
                        if let Some(tx) = pause_started.lock().await.take() {
                            let _ = tx.send(());
                        }
                        if let Some(rx) = release_pause.lock().await.take() {
                            let _ = rx.await;
                        }
                    }
                },
            )
            .await;
        });

        drop(guard1);
        tokio::time::timeout(Duration::from_millis(500), pause_started_rx)
            .await
            .expect("pause callback started")
            .expect("pause started signal");

        let guard2 = clients.join();
        let _ = release_pause_tx.send(());

        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(
            !task.is_finished(),
            "daemon must stay alive when a client reconnects while pausing"
        );

        drop(guard2);
        tokio::time::timeout(Duration::from_millis(500), task)
            .await
            .expect("should exit after reconnected client disconnects")
            .expect("task join");
    }
}
