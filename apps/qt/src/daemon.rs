//! The one connection to kopuzd, as a QML singleton: the Rust client dials the socket (a named pipe
//! on Windows), starts the daemon when nothing answers, and follows its event stream.

use std::pin::Pin;
use std::sync::{Arc, OnceLock};

use api::{ApiEvent, KopuzApi, Phase, PlayerCommand, PlayerState};
use client::GrpcApi;
use cxx_qt::{CxxQtThread, Threading as _};
use cxx_qt_lib::QString;
use futures_util::StreamExt as _;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, connected)]
        #[qproperty(QString, status)]
        #[qproperty(bool, playing)]
        #[qproperty(bool, loaded)]
        #[qproperty(QString, title)]
        #[qproperty(QString, artist)]
        #[qproperty(QString, album)]
        type Daemon = super::DaemonRust;

        #[qinvokable]
        fn toggle(self: &Daemon);

        #[qinvokable]
        fn next(self: &Daemon);

        #[qinvokable]
        fn previous(self: &Daemon);
    }

    impl cxx_qt::Threading for Daemon {}
    impl cxx_qt::Initialize for Daemon {}
}

#[derive(Default)]
pub struct DaemonRust {
    connected: bool,
    status: QString,
    playing: bool,
    loaded: bool,
    title: QString,
    artist: QString,
    album: QString,
}

/// The client and the runtime tonic needs, shared by every call the UI makes.
struct Link {
    runtime: tokio::runtime::Runtime,
    api: Arc<dyn KopuzApi>,
    socket: std::path::PathBuf,
}

fn link() -> Option<&'static Link> {
    static LINK: OnceLock<Option<Link>> = OnceLock::new();
    LINK.get_or_init(|| {
        let socket = client::default_socket_path()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .inspect_err(|error| tracing::error!(%error, "could not start the client runtime"))
            .ok()?;
        let _context = runtime.enter();
        let api = GrpcApi::new(socket.clone())
            .inspect_err(|error| tracing::error!(%error, "could not build the client"))
            .ok()?;
        Some(Link {
            runtime,
            api: Arc::new(api),
            socket,
        })
    })
    .as_ref()
}

impl cxx_qt::Initialize for qobject::Daemon {
    fn initialize(self: Pin<&mut Self>) {
        let Some(link) = link() else {
            return;
        };
        let thread = self.qt_thread();
        link.runtime.spawn(follow(link, thread));
    }
}

/// Start kopuzd if it is not answering, read the player, then follow events until the stream ends; then again.
async fn follow(link: &'static Link, thread: CxxQtThread<qobject::Daemon>) {
    loop {
        let api = link.api.clone();
        let answers = move || {
            let api = api.clone();
            async move { api.player_state().await.is_ok() }
        };
        if let Err(reason) = client::launch::start(link.socket.clone(), answers).await {
            report(&thread, false, &reason);
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            continue;
        }
        match link.api.player_state().await {
            Ok(state) => {
                report(&thread, true, "");
                show(&thread, &state);
            }
            Err(error) => {
                report(&thread, false, &error.to_string());
                continue;
            }
        }
        let mut events = link.api.events();
        while let Some(event) = events.next().await {
            match event {
                ApiEvent::PlayerState(state) => show(&thread, &state),
                ApiEvent::Resync => {
                    if let Ok(state) = link.api.player_state().await {
                        show(&thread, &state);
                    }
                }
                _ => {}
            }
        }
        report(&thread, false, "kopuzd closed the connection");
    }
}

fn report(thread: &CxxQtThread<qobject::Daemon>, connected: bool, status: &str) {
    let status = QString::from(status);
    let queued = thread.queue(move |mut daemon| {
        daemon.as_mut().set_connected(connected);
        daemon.as_mut().set_status(status);
    });
    if queued.is_err() {
        tracing::debug!("the Daemon object is gone");
    }
}

fn show(thread: &CxxQtThread<qobject::Daemon>, state: &PlayerState) {
    let playing = state.phase == Phase::Playing;
    let track = state.track.as_ref();
    let text =
        |field: fn(&api::TrackInfo) -> &str| QString::from(track.map(field).unwrap_or_default());
    let (title, artist, album) = (text(|t| &t.title), text(|t| &t.artist), text(|t| &t.album));
    let loaded = track.is_some();
    let queued = thread.queue(move |mut daemon| {
        daemon.as_mut().set_playing(playing);
        daemon.as_mut().set_loaded(loaded);
        daemon.as_mut().set_title(title);
        daemon.as_mut().set_artist(artist);
        daemon.as_mut().set_album(album);
    });
    if queued.is_err() {
        tracing::debug!("the Daemon object is gone");
    }
}

fn send(command: PlayerCommand) {
    let Some(link) = link() else {
        return;
    };
    let api = link.api.clone();
    link.runtime.spawn(async move {
        if let Err(error) = api.player_command(command).await {
            tracing::warn!(%error, "kopuzd refused a player command");
        }
    });
}

impl qobject::Daemon {
    fn toggle(&self) {
        send(PlayerCommand::Toggle);
    }

    fn next(&self) {
        send(PlayerCommand::Next);
    }

    fn previous(&self) {
        send(PlayerCommand::Previous);
    }
}
