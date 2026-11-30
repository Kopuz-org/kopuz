//! The daemon the app talks to.
//!
//! The app is a client of `kopuzd`, the same as the GPUI frontend: it reaches
//! the daemon over its socket through [`client::GrpcApi`], and starts its own
//! kopuzd on that socket when nothing answers there. `KOPUZ_DAEMON_ADDR`
//! (`host:port`) or `KOPUZ_SOCKET` attach to a daemon run elsewhere instead,
//! which this app then never starts or replaces.
//!
//! The client lives on its own runtime, on its own thread, for the life of the
//! process: Dioxus owns the main thread, and the gRPC channel has to outlive
//! any single UI future.

use std::path::Path;
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

use api::KopuzApi;
use client::Address;

/// A daemon this slow to say what state it is in is wedged, however it holds the socket.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

static API: OnceLock<Arc<dyn KopuzApi>> = OnceLock::new();

/// What the window is built from before the UI exists.
pub struct Started {
    pub settings: config::Settings,
}

/// What the app was launched with that changes how it attaches.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// `--offline`: put the daemon in offline mode once attached.
    pub offline: bool,
}

pub fn args(argv: impl IntoIterator<Item = String>) -> Args {
    Args {
        offline: argv.into_iter().any(|arg| arg == "--offline"),
    }
}

/// Where the daemon is, and whether it is this app's own to start.
fn address() -> Result<(Address, bool), String> {
    if let Ok(host) = std::env::var("KOPUZ_DAEMON_ADDR") {
        return Ok((Address::Tcp(host), false));
    }
    if let Some(socket) = std::env::var_os("KOPUZ_SOCKET") {
        return Ok((Address::Socket(socket.into()), false));
    }
    let socket = client::default_socket_path()
        .ok_or_else(|| "no runtime directory to find the daemon socket in".to_string())?;
    Ok((Address::Socket(socket), true))
}

/// Attach to the daemon, starting this app's own when nothing answers, and read
/// the settings. Blocks until both are done, because the tracing subscriber and
/// the window are built from those settings before the UI exists.
pub fn start(args: Args) -> Result<Started, String> {
    let (address, start_own) = address()?;
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("kopuz-client".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready_tx.send(Err(format!("client runtime: {error}")));
                    return;
                }
            };
            runtime.block_on(async move {
                let _ = ready_tx.send(attach(address, start_own, args).await);
                // The channel's connection is driven from this runtime, so it has to stay up.
                std::future::pending::<()>().await;
            });
        })
        .map_err(|error| format!("could not start the client thread: {error}"))?;

    match ready_rx.recv() {
        Ok(result) => result,
        Err(_) => Err("the client thread stopped before it was ready".into()),
    }
}

async fn attach(address: Address, start_own: bool, args: Args) -> Result<Started, String> {
    let api: Arc<dyn KopuzApi> = Arc::new(
        match &address {
            Address::Socket(path) => client::GrpcApi::new(path.clone()),
            Address::Tcp(host) => client::GrpcApi::connect_tcp(host.clone()),
        }
        .map_err(|error| error.to_string())?,
    );
    let own_socket = match (&address, start_own) {
        (Address::Socket(path), true) => Some(path.clone()),
        _ => None,
    };

    if let Some(socket) = &own_socket {
        replace_older(&api, socket).await;
        if !answers(&api).await {
            if client::launch::socket_taken(socket) {
                return Err(format!(
                    "{} is held by a daemon that does not answer",
                    socket.display()
                ));
            }
            let probe = api.clone();
            client::launch::start(socket.clone(), move || {
                let api = probe.clone();
                async move { answers(&api).await }
            })
            .await?;
        }
    }

    let status = api
        .daemon_status()
        .await
        .map_err(|error| format!("the daemon at {address:?} does not answer: {error}"))?;
    if status.proto_revision != api::WIRE_REVISION {
        return Err(format!(
            "protocol mismatch: daemon {}, client {}; install matching Kopuz versions",
            status.proto_revision,
            api::WIRE_REVISION
        ));
    }
    let settings = api
        .config()
        .await
        .map_err(|error| format!("could not read the settings: {error}"))?
        .settings;
    if args.offline
        && let Err(error) = api.set_offline(true).await
    {
        tracing::warn!(%error, "could not start offline");
    }
    // WebKitGTK's media element takes only http(s), so music videos come through loopback HTTP.
    #[cfg(target_os = "linux")]
    {
        let endpoint = crate::video_http::start()
            .await
            .map_err(|error| format!("video server: {error}"))?;
        utils::set_video_endpoint(endpoint)?;
    }
    let _ = API.set(api);
    Ok(Started { settings })
}

/// An upgrade leaves the older kopuzd on this app's own socket; stop it so a matching one starts.
async fn replace_older(api: &Arc<dyn KopuzApi>, socket: &Path) {
    let Ok(Ok(status)) = tokio::time::timeout(PROBE_TIMEOUT, api.daemon_status()).await else {
        return;
    };
    let older = status.proto_revision < api::WIRE_REVISION
        || client::launch::older_than(&status.version, utils::build_info::VERSION);
    if older && !client::launch::stop(socket.to_path_buf()).await {
        tracing::warn!("could not stop the older kopuzd on this app's socket");
    }
}

async fn answers(api: &Arc<dyn KopuzApi>) -> bool {
    matches!(
        tokio::time::timeout(PROBE_TIMEOUT, api.player_state()).await,
        Ok(Ok(_))
    )
}

/// The handle every read and every mutation goes through. Panics before the
/// daemon is attached, which cannot happen: main attaches before the window exists.
pub fn api() -> Arc<dyn KopuzApi> {
    API.get()
        .cloned()
        .expect("the daemon is attached before anything asks it for something")
}

/// Whether [`start`] attached, so exit paths know there is a daemon to send to.
pub fn attached() -> bool {
    API.get().is_some()
}

#[cfg(test)]
mod tests {
    use super::{Args, args};

    fn parse(argv: &[&str]) -> Args {
        args(argv.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn offline_puts_the_daemon_offline() {
        assert!(!parse(&[]).offline);
        assert!(parse(&["--offline"]).offline);
        assert!(parse(&["--something", "--offline"]).offline);
    }
}
