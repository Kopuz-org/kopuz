use std::io::Read as _;
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::time::timeout;

use cxx_qt::{CxxQtThread, Threading as _};
use cxx_qt_lib::{QByteArray, QList, QString};
use futures_util::StreamExt as _;

use crate::link::{Link, link, to_json};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        include!("cxx-qt-lib/qbytearray.h");
        include!("cxx-qt-lib/qlist.h");
        type QByteArray = cxx_qt_lib::QByteArray;
        type QList_f64 = cxx_qt_lib::QList<f64>;
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, connected)]
        #[qproperty(QString, status)]
        #[qproperty(QString, phase)]
        #[qproperty(i32, attempt)]
        #[qproperty(QString, base)]
        #[qproperty(QString, page)]
        #[qproperty(QString, portal)]
        #[qproperty(QString, customization)]
        type Daemon = super::DaemonRust;

        #[qinvokable]
        #[cxx_name = "interfaceToml"]
        fn interface_toml(self: &Daemon, values: &QString, defaults: &QString) -> QString;

        #[qinvokable]
        fn pid(self: &Daemon) -> u32;

        #[qinvokable]
        fn retry(self: &Daemon);

        #[qinvokable]
        #[cxx_name = "reportFailure"]
        fn report_failure(self: &Daemon, operation: &QString, code: i32);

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
        #[cxx_name = "themePalette"]
        fn theme_palette(self: &Daemon, seed: &QString, dark: bool, artwork: bool) -> QString;

        #[qinvokable]
        #[cxx_name = "imageSeed"]
        fn image_seed(self: &Daemon, path: &QString, request: i32);

        #[qsignal]
        #[cxx_name = "imageSeedRead"]
        fn image_seed_read(self: Pin<&mut Daemon>, request: i32, seed: QString);

        #[qinvokable]
        #[cxx_name = "watchPalette"]
        fn watch_palette(self: &Daemon, path: &QString, dark: bool, request: i32);

        #[qsignal]
        #[cxx_name = "paletteRead"]
        fn palette_read(
            self: Pin<&mut Daemon>,
            request: i32,
            path: QString,
            colors: QString,
            error: QString,
        );

        #[qinvokable]
        #[cxx_name = "watchSpectrum"]
        fn watch_spectrum(self: &Daemon, active: bool, bands: i32, fps: i32);

        #[qsignal]
        #[cxx_name = "spectrumFrame"]
        fn spectrum_frame(
            self: Pin<&mut Daemon>,
            bands: QList_f64,
            waveform: QList_f64,
            active: bool,
        );

        #[qinvokable]
        #[cxx_name = "isPublicHub"]
        fn is_public_hub(self: &Daemon, url: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "buildInfo"]
        fn build_info(self: &Daemon) -> QString;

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
    phase: QString,
    attempt: i32,
    base: QString,
    page: QString,
    portal: QString,
    customization: QString,
    wallpaper: std::cell::RefCell<Option<tokio::task::JoinHandle<()>>>,
    spectrum: std::cell::RefCell<Option<tokio::task::JoinHandle<()>>>,
}

impl cxx_qt::Initialize for qobject::Daemon {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut()
            .set_page(QString::from(crate::launch::current().page.as_str()));
        let link = match crate::link::endpoint() {
            Ok(link) => link,
            Err(reason) => {
                self.as_mut().set_status(QString::from(reason));
                self.as_mut().set_phase(QString::from("fatal"));
                return;
            }
        };
        if let Some(path) = crate::interface::path() {
            let mut files = crate::interface::Files::default();
            if let Some(snapshot) = files.refresh(&path) {
                self.as_mut().set_customization(QString::from(snapshot));
            }
            let thread = self.qt_thread();
            link.runtime.spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let path_clone = path.clone();
                    let Ok((next_files, update)) = tokio::task::spawn_blocking(move || {
                        let update = files.refresh(&path_clone);
                        (files, update)
                    })
                    .await
                    else {
                        break;
                    };
                    files = next_files;
                    if let Some(snapshot) = update
                        && thread
                            .queue(move |mut daemon| {
                                daemon.as_mut().set_customization(QString::from(snapshot))
                            })
                            .is_err()
                    {
                        break;
                    }
                }
            });
        }
        #[cfg(target_os = "linux")]
        {
            let thread = self.qt_thread();
            link.runtime.spawn(async move {
                crate::portal::follow(|settings| {
                    thread
                        .queue(move |mut daemon| {
                            daemon.as_mut().set_portal(QString::from(settings));
                        })
                        .is_ok()
                })
                .await;
            });
        }
        let thread = self.qt_thread();
        link.runtime.spawn(async move {
            set_connected_state(false);
            let base = match crate::server::start(link).await {
                Ok(base) => base,
                Err(error) => {
                    report(&thread, "fatal", &error.to_string(), 0);
                    return;
                }
            };
            follow(link, thread, base).await;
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

static RETRY: tokio::sync::Notify = tokio::sync::Notify::const_new();
static OWNED: AtomicBool = AtomicBool::new(false);
const PROBE: Duration = Duration::from_secs(3);
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
const MAX_BASE64_BYTES: usize = 24 * 1024 * 1024;

fn connected_tx() -> &'static tokio::sync::watch::Sender<bool> {
    static CONNECTED: OnceLock<tokio::sync::watch::Sender<bool>> = OnceLock::new();
    CONNECTED.get_or_init(|| tokio::sync::watch::channel(false).0)
}

fn set_connected_state(connected: bool) {
    crate::server::set_compatible(connected);
    connected_tx().send_replace(connected);
}

fn buffer_ready(
    last: Option<tokio::time::Instant>,
    now: tokio::time::Instant,
    interval: Duration,
) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= interval)
}

fn open_regular_sync(path: &str) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "aarch64",
            target_arch = "x86",
            target_arch = "arm",
            target_arch = "riscv64"
        )
    ))]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(0o4000);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(0x0004);
    }
    options.open(path)
}

fn read_bounded_sync(path: &str, max_bytes: usize) -> std::io::Result<Vec<u8>> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }
    let file = open_regular_sync(path)?;
    let info = file.metadata()?;
    if !info.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if info.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }
    let mut bytes = Vec::with_capacity((info.len() as usize).min(1024 * 1024));
    file.take(max_bytes as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }
    Ok(bytes)
}

pub(crate) fn pause_on_quit() {
    if OWNED.load(Ordering::Acquire)
        && let Some(link) = link()
    {
        link.runtime.block_on(async {
            let _ = timeout(Duration::from_secs(1), link.call("Pause", "{}")).await;
        });
    }
}

fn protocol(status: &str) -> &'static str {
    let revision = serde_json::from_str::<serde_json::Value>(status)
        .ok()
        .and_then(|value| value["protoRevision"].as_u64())
        .unwrap_or_default();
    match revision.cmp(&u64::from(api::WIRE_REVISION)) {
        std::cmp::Ordering::Less => "daemon_older",
        std::cmp::Ordering::Greater => "daemon_newer",
        std::cmp::Ordering::Equal => "connected",
    }
}

async fn probe(link: &Link) -> Result<String, String> {
    timeout(PROBE, link.call("GetStatus", "{}"))
        .await
        .map_err(|_| i18n::t("daemon_not_answering"))?
        .map_err(|failure| failure.message)
}

type Thread = CxxQtThread<qobject::Daemon>;

async fn connect(
    link: &Link,
    thread: &Thread,
    attempt: i32,
    replaced: &mut bool,
) -> Result<(), (&'static str, String)> {
    let mut status = probe(link).await;
    if status.is_err()
        && link.managed
        && let client::Address::Socket(socket) = &link.address
    {
        let taken = tokio::task::spawn_blocking({
            let socket = socket.clone();
            move || client::launch::socket_taken(&socket)
        })
        .await
        .unwrap_or(false);
        if taken {
            return Err(("blocked", i18n::t("daemon_not_answering")));
        }
        report(thread, "starting", "", attempt);
        client::launch::start(socket.clone(), || async { probe(link).await.is_ok() })
            .await
            .map_err(|reason| ("failed", reason))?;
        OWNED.store(true, Ordering::Release);
        status = probe(link).await;
    }
    let status = status.map_err(|reason| ("failed", reason))?;
    let phase = protocol(&status);
    if phase == "daemon_older"
        && !*replaced
        && link.managed
        && let client::Address::Socket(socket) = &link.address
    {
        *replaced = true;
        report(thread, "starting", "", attempt);
        if client::launch::stop(socket.clone()).await {
            client::launch::start(socket.clone(), || async { probe(link).await.is_ok() })
                .await
                .map_err(|reason| ("failed", reason))?;
            OWNED.store(true, Ordering::Release);
            let status = probe(link).await.map_err(|reason| ("failed", reason))?;
            let phase = protocol(&status);
            if phase == "connected" {
                return Ok(());
            }
            return Err((phase, String::new()));
        }
    }
    if phase != "connected" {
        return Err((phase, String::new()));
    }
    Ok(())
}

async fn follow(link: &'static Link, thread: Thread, base: String) {
    let mut attempt: i32 = 0;
    let mut published_base = false;
    let mut replaced = false;
    loop {
        attempt = attempt.saturating_add(1);
        let result = async {
            connect(link, &thread, attempt, &mut replaced).await?;
            timeout(PROBE, link.stream("Subscribe", "{}"))
                .await
                .map_err(|_| ("blocked", i18n::t("daemon_not_answering")))?
                .map_err(|failure| ("failed", failure.message))
        }
        .await;
        match result {
            Ok(mut events) => {
                attempt = 0;
                replaced = false;
                set_connected_state(true);
                if !published_base {
                    published_base = true;
                    let base = QString::from(base.as_str());
                    queue(&thread, move |mut daemon| daemon.as_mut().set_base(base));
                }
                report(&thread, "connected", "", attempt);
                let mut reason = i18n::t("daemon_unreachable");
                let mut pending_buffered: Option<prost_reflect::DynamicMessage> = None;
                let mut last_buffered: Option<tokio::time::Instant> = None;
                let buffer_interval = Duration::from_millis(120);
                let flush_buffered = |pending: &mut Option<prost_reflect::DynamicMessage>,
                                      last: &mut Option<tokio::time::Instant>|
                 -> Result<(), String> {
                    if let Some(event) = pending.take() {
                        *last = Some(tokio::time::Instant::now());
                        let json = to_json(&event).map_err(|error| error.message)?;
                        let json = QString::from(json);
                        queue(&thread, move |mut daemon| daemon.as_mut().received(json));
                    }
                    Ok(())
                };
                loop {
                    let flush_deadline = pending_buffered.as_ref().map(|_| {
                        last_buffered
                            .map_or_else(tokio::time::Instant::now, |at| at + buffer_interval)
                    });
                    let next = tokio::select! {
                        biased;
                        () = async {
                            if let Some(at) = flush_deadline {
                                tokio::time::sleep_until(at).await;
                            } else {
                                std::future::pending::<()>().await;
                            }
                        }, if flush_deadline.is_some() => {
                            if let Err(error) = flush_buffered(&mut pending_buffered, &mut last_buffered) {
                                reason = error;
                                break;
                            }
                            continue;
                        }
                        item = events.next() => item,
                    };
                    let Some(envelope) = next else {
                        break;
                    };
                    let envelope = match envelope {
                        Ok(envelope) => envelope,
                        Err(status) => {
                            reason = status.message().to_owned();
                            break;
                        }
                    };
                    let Some(event) = envelope.get_field_by_name("event") else {
                        continue;
                    };
                    let prost_reflect::Value::Message(event) = event.as_ref() else {
                        continue;
                    };
                    if event.has_field_by_name("buffered") {
                        let now = tokio::time::Instant::now();
                        if buffer_ready(last_buffered, now, buffer_interval) {
                            last_buffered = Some(now);
                            pending_buffered = None;
                            let json = match to_json(event) {
                                Ok(json) => QString::from(json),
                                Err(error) => {
                                    reason = error.message;
                                    break;
                                }
                            };
                            queue(&thread, move |mut daemon| daemon.as_mut().received(json));
                        } else {
                            pending_buffered = Some(event.clone());
                        }
                        continue;
                    }
                    if let Err(error) = flush_buffered(&mut pending_buffered, &mut last_buffered) {
                        reason = error;
                        break;
                    }
                    let json = match to_json(event) {
                        Ok(json) => QString::from(json),
                        Err(error) => {
                            reason = error.message;
                            break;
                        }
                    };
                    queue(&thread, move |mut daemon| daemon.as_mut().received(json));
                }
                let _ = flush_buffered(&mut pending_buffered, &mut last_buffered);
                set_connected_state(false);
                OWNED.store(false, Ordering::Release);
                report(&thread, "failed", &reason, attempt);
            }
            Err((phase, reason)) => {
                set_connected_state(false);
                OWNED.store(false, Ordering::Release);
                report(&thread, phase, &reason, attempt);
            }
        }
        tokio::select! {
            () = RETRY.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}

fn report(thread: &Thread, phase: &'static str, reason: &str, attempt: i32) {
    let reason = QString::from(reason);
    queue(thread, move |mut daemon| {
        daemon.as_mut().set_status(reason);
        daemon.as_mut().set_attempt(attempt);
        daemon.as_mut().set_phase(QString::from(phase));
        daemon.as_mut().set_connected(phase == "connected");
    });
}

impl qobject::Daemon {
    fn pid(&self) -> u32 {
        std::process::id()
    }

    fn report_failure(&self, operation: &QString, code: i32) {
        tracing::warn!(operation = %operation.to_string(), code, "background request failed");
    }

    fn retry(&self) {
        RETRY.notify_one();
    }

    fn notify_track(&self, title: &QString, artist: &QString) {
        let Some(link) = link() else { return };
        let (title, artist) = (title.to_string(), artist.to_string());
        #[cfg(target_os = "linux")]
        crate::notification::enqueue(&link.runtime, title, artist);
        #[cfg(not(target_os = "linux"))]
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

    fn interface_toml(&self, values: &QString, defaults: &QString) -> QString {
        match (
            serde_json::from_str(&values.to_string()),
            serde_json::from_str(&defaults.to_string()),
        ) {
            (Ok(current), Ok(base)) => QString::from(crate::interface::export(&current, &base)),
            _ => QString::default(),
        }
    }

    fn copper_palette(&self) -> QString {
        static COPPER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        QString::from(COPPER.get_or_init(crate::palette::copper).as_str())
    }

    fn theme_palette(&self, seed: &QString, dark: bool, artwork: bool) -> QString {
        QString::from(crate::palette::editor(&seed.to_string(), dark, artwork).unwrap_or_default())
    }

    fn image_seed(&self, path: &QString, request: i32) {
        let Some(link) = link() else { return };
        let thread = self.qt_thread();
        let path = path.to_string();
        link.runtime.spawn_blocking(move || {
            let seed = crate::palette::file_seed(&path).unwrap_or_default();
            queue(&thread, move |mut daemon| {
                daemon
                    .as_mut()
                    .image_seed_read(request, QString::from(seed));
            });
        });
    }

    fn watch_palette(&self, path: &QString, dark: bool, request: i32) {
        if let Some(task) = self.wallpaper.take() {
            task.abort();
        }
        let Some(link) = link().filter(|_| request != 0) else {
            return;
        };
        let thread = self.qt_thread();
        let task = link.runtime.spawn(crate::wallpaper::follow(
            path.to_string(),
            dark,
            move |path, colors, error| {
                queue(&thread, move |mut daemon| {
                    daemon.as_mut().palette_read(
                        request,
                        QString::from(path),
                        QString::from(colors),
                        QString::from(error),
                    );
                });
            },
        ));
        self.wallpaper.replace(Some(task));
    }

    fn watch_spectrum(&self, active: bool, bands: i32, fps: i32) {
        if let Some(task) = self.spectrum.take() {
            task.abort();
        }
        let Some(link) = link().filter(|_| active) else {
            return;
        };
        let thread = self.qt_thread();
        let bands = bands.clamp(8, 64) as u32;
        let fps = fps.clamp(10, 60) as u32;
        let task = link.runtime.spawn(async move {
            let mut connected = connected_tx().subscribe();
            loop {
                if !*connected.borrow_and_update() {
                    if connected.changed().await.is_err() {
                        return;
                    }
                    continue;
                }
                match link.watch_spectrum(bands, fps).await {
                    Ok(mut stream) => {
                        while let Some(item) = stream.next().await {
                            let frame = match item {
                                Ok(frame) => frame,
                                Err(status) => {
                                    tracing::debug!(%status, "spectrum stream ended");
                                    break;
                                }
                            };
                            let mut qbands = QList::<f64>::default();
                            qbands.reserve(frame.bands.len() as isize);
                            for v in frame.bands {
                                qbands.append(f64::from(v));
                            }
                            let mut qwave = QList::<f64>::default();
                            qwave.reserve(frame.waveform.len() as isize);
                            for v in frame.waveform {
                                qwave.append(f64::from(v));
                            }
                            let active = frame.active;
                            if thread
                                .queue(move |mut daemon| {
                                    daemon.as_mut().spectrum_frame(qbands, qwave, active);
                                })
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        tracing::debug!(%error.message, "spectrum stream unavailable");
                    }
                }
                tokio::select! {
                    changed = connected.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                    () = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
            }
        });
        self.spectrum.replace(Some(task));
    }

    fn is_public_hub(&self, url: &QString) -> bool {
        config::is_public_hub(&url.to_string())
    }

    fn build_info(&self) -> QString {
        use utils::build_info::{COMMIT, VERSION};
        QString::from(format!("Kopuz {VERSION}\nGit · {COMMIT}"))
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
        match read_bounded_sync(&path.to_string(), MAX_TEXT_BYTES) {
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
        unsafe { kopuz_export_image(bytes.as_ptr(), bytes.len(), path.as_ptr(), path.len()) }
    }

    fn read_base64(&self, path: &QString) -> QString {
        use base64::Engine as _;
        match read_bounded_sync(&path.to_string(), MAX_BASE64_BYTES) {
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
        if args.is_empty() {
            return QString::from(i18n::t(&key));
        }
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    #[test]
    fn mismatch_names_the_peer_to_update() {
        for (revision, expected) in [
            (0, "daemon_older"),
            (api::WIRE_REVISION, "connected"),
            (api::WIRE_REVISION + 1, "daemon_newer"),
        ] {
            let status = serde_json::json!({ "protoRevision": revision });
            assert_eq!(super::protocol(&status.to_string()), expected);
        }
        assert_eq!(super::protocol("{}"), "daemon_older");
    }

    #[test]
    fn buffer_throttle_handles_initial_and_elapsed_instants() {
        let now = tokio::time::Instant::now();
        let interval = Duration::from_millis(120);
        assert!(super::buffer_ready(None, now, interval));
        assert!(!super::buffer_ready(Some(now), now, interval));
        assert!(super::buffer_ready(Some(now), now + interval, interval));
    }

    #[test]
    fn bounded_sync_read_enforces_limit_and_regular_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir_path = temp.path().to_string_lossy().into_owned();
        assert!(super::read_bounded_sync(&dir_path, 64).is_err());

        let file = temp.path().join("sample.txt");
        std::fs::write(&file, b"hello world").unwrap();
        let path = file.to_string_lossy().into_owned();
        assert_eq!(super::read_bounded_sync(&path, 11).unwrap(), b"hello world");
        assert!(super::read_bounded_sync(&path, 10).is_err());
    }
}
