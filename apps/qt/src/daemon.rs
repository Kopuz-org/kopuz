use std::pin::Pin;

use cxx_qt::{CxxQtThread, Threading as _};
use cxx_qt_lib::{QByteArray, QString};
use futures_util::StreamExt as _;

use crate::link::{Link, link, to_json};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, connected)]
        #[qproperty(QString, status)]
        #[qproperty(QString, base)]
        #[qproperty(QString, page)]
        type Daemon = super::DaemonRust;

        #[qsignal]
        fn received(self: Pin<&mut Daemon>, json: QString);

        #[qsignal]
        #[cxx_name = "trayAction"]
        fn tray_action(self: Pin<&mut Daemon>, action: QString);

        #[qinvokable]
        #[cxx_name = "updateTray"]
        fn update_tray(self: &Daemon, menu: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "notifyTrack"]
        fn notify_track(self: &Daemon, title: &QString, artist: &QString);

        #[qinvokable]
        fn t(self: &Daemon, key: &QString, args: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "setLanguage"]
        fn set_language(self: &Daemon, language: &QString);

        #[qinvokable]
        fn languages(self: &Daemon) -> QString;

        #[qinvokable]
        #[cxx_name = "copperPalette"]
        fn copper_palette(self: &Daemon) -> QString;

        #[qinvokable]
        #[cxx_name = "defaultPalettePath"]
        fn default_palette_path(self: &Daemon) -> QString;

        #[qinvokable]
        #[cxx_name = "livePalette"]
        fn live_palette(self: &Daemon, path: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "openLogs"]
        fn open_logs(self: &Daemon) -> QString;

        #[qinvokable]
        #[cxx_name = "exportLogs"]
        fn export_logs(self: &Daemon, path: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "readText"]
        fn read_text(self: &Daemon, path: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "writeText"]
        fn write_text(self: &Daemon, path: &QString, text: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "exportImage"]
        fn export_image(self: &Daemon, bytes: &QByteArray, path: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "readBase64"]
        fn read_base64(self: &Daemon, path: &QString) -> QString;
    }

    impl cxx_qt::Threading for Daemon {}
    impl cxx_qt::Initialize for Daemon {}
}

#[derive(Default)]
pub struct DaemonRust {
    connected: bool,
    status: QString,
    base: QString,
    page: QString,
}

impl cxx_qt::Initialize for qobject::Daemon {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut()
            .set_page(QString::from(crate::launch::current().page.as_str()));
        let Some(link) = link() else {
            return;
        };
        let thread = self.qt_thread();
        link.runtime.spawn(async move {
            match crate::server::start(link).await {
                Ok(base) => {
                    let base = QString::from(base);
                    queue(&thread, move |mut daemon| daemon.as_mut().set_base(base));
                }
                Err(error) => tracing::error!(%error, "could not open the local endpoint"),
            }
            follow(link, thread).await;
        });
    }
}

fn queue(
    thread: &CxxQtThread<qobject::Daemon>,
    update: impl FnOnce(Pin<&mut qobject::Daemon>) + Send + 'static,
) {
    if thread.queue(update).is_err() {
        tracing::debug!("the Daemon object is gone");
    }
}

async fn follow(link: &'static Link, thread: CxxQtThread<qobject::Daemon>) {
    loop {
        let answers = || async { link.call("GetStatus", "{}").await.is_ok() };
        if link.managed
            && let client::Address::Socket(socket) = &link.address
            && let Err(reason) = client::launch::start(socket.clone(), answers).await
        {
            report(&thread, false, &reason);
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            continue;
        }
        let mut events = match link.stream("Subscribe", "{}").await {
            Ok(events) => events,
            Err(failure) => {
                report(&thread, false, &failure.message);
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                continue;
            }
        };
        report(&thread, true, "");
        while let Some(envelope) = events.next().await {
            match envelope {
                Ok(envelope) => {
                    let Some(event) = envelope.get_field_by_name("event") else {
                        continue;
                    };
                    let prost_reflect::Value::Message(event) = event.as_ref() else {
                        continue;
                    };
                    let json = QString::from(to_json(event));
                    queue(&thread, move |mut daemon| daemon.as_mut().received(json));
                }
                Err(status) => {
                    tracing::debug!(%status, "the event stream ended");
                    break;
                }
            }
        }
        report(&thread, false, "kopuzd closed the connection");
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

fn report(thread: &CxxQtThread<qobject::Daemon>, connected: bool, status: &str) {
    let status = QString::from(status);
    queue(thread, move |mut daemon| {
        daemon.as_mut().set_connected(connected);
        daemon.as_mut().set_status(status);
    });
}

impl qobject::Daemon {
    fn notify_track(&self, title: &QString, artist: &QString) {
        let Some(link) = link() else { return };
        let (title, artist) = (title.to_string(), artist.to_string());
        link.runtime.spawn_blocking(move || {
            let result = notify_rust::Notification::new()
                .appname(config::flavor::Flavor::current().display_name())
                .summary(&title)
                .body(&artist)
                .icon("audio-x-generic")
                .show();
            if let Err(error) = result {
                tracing::warn!(%error, "could not show track notification");
            }
        });
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn update_tray(&self, menu: &QString) -> bool {
        let thread = self.qt_thread();
        crate::tray::update(&menu.to_string(), move |action| {
            queue(&thread, move |mut daemon| {
                daemon.as_mut().tray_action(QString::from(action))
            });
        })
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn update_tray(&self, _menu: &QString) -> bool {
        false
    }

    fn set_language(&self, language: &QString) {
        i18n::set_locale(&language.to_string());
        unsafe {
            crate::kopuz_retranslate();
        }
    }

    fn languages(&self) -> QString {
        QString::from(serde_json::json!(i18n::available_languages()).to_string())
    }

    fn copper_palette(&self) -> QString {
        QString::from(crate::palette::copper())
    }

    fn default_palette_path(&self) -> QString {
        QString::from(utils::live_theme::resolve_path("").display().to_string())
    }

    fn live_palette(&self, path: &QString) -> QString {
        let path = utils::live_theme::resolve_path(&path.to_string());
        let Some(raw) = utils::live_theme::read(&path) else {
            return QString::from("null");
        };
        utils::live_theme::parse(&raw, &path)
            .map(|vars| serde_json::json!(vars).to_string())
            .map(QString::from)
            .unwrap_or_default()
    }

    fn open_logs(&self) -> QString {
        utils::logs::open_log_dir()
            .err()
            .map(|error| QString::from(error.to_string()))
            .unwrap_or_default()
    }

    fn export_logs(&self, path: &QString) -> QString {
        let path = std::path::PathBuf::from(path.to_string());
        utils::logs::export_logs_named(&path, &[utils::logs::DAEMON_LATEST])
            .err()
            .map(|error| QString::from(error.to_string()))
            .unwrap_or_default()
    }

    fn read_text(&self, path: &QString) -> QString {
        match std::fs::read(path.to_string()) {
            Ok(bytes) => QString::from(String::from_utf8_lossy(&bytes).as_ref()),
            Err(error) => {
                tracing::warn!(%error, "could not read a file");
                QString::default()
            }
        }
    }

    fn export_image(&self, bytes: &QByteArray, path: &QString) -> bool {
        unsafe extern "C" {
            fn kopuz_export_image(
                data: *const u8,
                size: usize,
                path: *const u8,
                len: usize,
            ) -> bool;
        }
        let bytes = bytes.as_slice();
        let path = path.to_string();
        // Both slices live across the synchronous Qt call on the GUI thread.
        unsafe { kopuz_export_image(bytes.as_ptr(), bytes.len(), path.as_ptr(), path.len()) }
    }

    fn read_base64(&self, path: &QString) -> QString {
        use base64::Engine as _;
        match std::fs::read(path.to_string()) {
            Ok(bytes) => QString::from(base64::engine::general_purpose::STANDARD.encode(bytes)),
            Err(error) => {
                tracing::warn!(%error, "could not read a file");
                QString::default()
            }
        }
    }

    fn write_text(&self, path: &QString, text: &QString) -> QString {
        match std::fs::write(path.to_string(), text.to_string()) {
            Ok(()) => QString::default(),
            Err(error) => QString::from(error.to_string()),
        }
    }

    fn t(&self, key: &QString, args: &QString) -> QString {
        let key = key.to_string();
        let args = args.to_string();
        let parsed = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&args)
            .unwrap_or_default();
        if parsed.is_empty() {
            return QString::from(i18n::t(&key));
        }
        let values: Vec<(&str, fluent_bundle::FluentValue<'_>)> = parsed
            .iter()
            .map(|(name, value)| {
                let value = match value {
                    serde_json::Value::Number(number) => {
                        fluent_bundle::FluentValue::from(number.as_f64().unwrap_or_default())
                    }
                    serde_json::Value::String(text) => {
                        fluent_bundle::FluentValue::from(text.as_str())
                    }
                    other => fluent_bundle::FluentValue::from(other.to_string()),
                };
                (name.as_str(), value)
            })
            .collect();
        QString::from(i18n::t_with(&key, &values))
    }
}
