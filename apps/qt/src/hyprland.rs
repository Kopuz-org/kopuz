//! What Kopuz reads from Hyprland over its IPC sockets. On any other desktop
//! `available` stays false and QML hides everything built on it.

use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cxx_qt::{CxxQtThread, Threading as _};
use cxx_qt_lib::QString;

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
        #[qproperty(bool, available)]
        #[qproperty(i32, rounding)]
        #[qproperty(QString, accent)]
        type Hyprland = super::HyprlandRust;

        /// A global shortcut bound through the portal was pressed.
        #[cfg(target_os = "linux")]
        #[qsignal]
        fn shortcut(self: Pin<&mut Hyprland>, id: QString);

        /// Binds `[{ id, description }]` as global shortcuts, replacing any bound before;
        /// an empty list drops them.
        #[qinvokable]
        #[cxx_name = "bindShortcuts"]
        fn bind_shortcuts(self: Pin<&mut Hyprland>, list: &QString);

        /// The app id Hyprland lists the shortcuts under, as in `<app id>:<shortcut id>`.
        #[qinvokable]
        #[cxx_name = "shortcutApp"]
        fn shortcut_app(self: &Hyprland) -> QString;

        /// Writes `{ role: "#rrggbb" }` as colors other tools can read. Answers the error, if any.
        #[qinvokable]
        #[cxx_name = "exportColors"]
        fn export_colors(self: &Hyprland, colors: &QString) -> QString;

        /// Where `exportColors` writes.
        #[qinvokable]
        #[cxx_name = "colorsDir"]
        fn colors_dir(self: &Hyprland) -> QString;

        /// Floats, pins and places the window titled `title` once it maps: click-through,
        /// without border or shadow, centered on the `edge` ("top" or "bottom") `margin` px in.
        #[qinvokable]
        #[cxx_name = "placeOverlay"]
        fn place_overlay(self: &Hyprland, title: &QString, edge: &QString, margin: i32) -> bool;

        #[qinvokable]
        #[cxx_name = "dropOverlay"]
        fn drop_overlay(self: &Hyprland);
    }

    impl cxx_qt::Threading for Hyprland {}
    impl cxx_qt::Initialize for Hyprland {}
}

#[derive(Default)]
pub struct HyprlandRust {
    available: bool,
    rounding: i32,
    accent: QString,
}

/// The options Kopuz mirrors, read in one go so a reload updates them together.
struct Options {
    rounding: i32,
    accent: Option<String>,
}

impl Options {
    fn read() -> Option<Self> {
        let rounding = ipc::option("decoration:rounding")?;
        let accent = ipc::option("general:col.active_border");
        Some(Self {
            rounding: rounding
                .get("int")
                .and_then(serde_json::Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0),
            accent: accent.as_ref().and_then(first_color),
        })
    }

    fn apply(self, mut hyprland: Pin<&mut qobject::Hyprland>) {
        hyprland.as_mut().set_rounding(self.rounding);
        hyprland
            .as_mut()
            .set_accent(QString::from(self.accent.unwrap_or_default()));
        hyprland.set_available(true);
    }
}

/// The first stop of a border gradient, as `#rrggbb`. Hyprland answers with
/// `AARRGGBB` stops followed by an angle, as in `ee33ccff 00ff99ee 45deg`.
fn first_color(option: &serde_json::Value) -> Option<String> {
    let text = ["gradient", "custom", "str"]
        .iter()
        .find_map(|key| option.get(key).and_then(serde_json::Value::as_str))?;
    let stop = text.split_whitespace().next()?;
    let hex = stop
        .trim_start_matches("rgba(")
        .trim_start_matches("rgb(")
        .trim_start_matches("0x")
        .trim_end_matches(')');
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        // `rgba(RRGGBBAA)` puts alpha last, the bare form puts it first.
        8 if stop.starts_with("rgba(") => Some(format!("#{}", &hex[..6])),
        8 => Some(format!("#{}", &hex[2..])),
        6 => Some(format!("#{hex}")),
        _ => None,
    }
}

impl cxx_qt::Initialize for qobject::Hyprland {
    fn initialize(self: Pin<&mut Self>) {
        if !ipc::has_env() {
            return;
        }
        let thread = self.qt_thread();
        let spawned = std::thread::Builder::new()
            .name("hyprland-events".into())
            .spawn(move || follow_hyprland(thread));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not follow Hyprland's events");
        }
    }
}

fn follow_hyprland(thread: CxxQtThread<qobject::Hyprland>) {
    const INITIAL_BACKOFF: Duration = Duration::from_secs(1);
    const MAX_BACKOFF: Duration = Duration::from_secs(10);
    let mut backoff = INITIAL_BACKOFF;
    loop {
        if let Some(options) = Options::read() {
            if thread
                .queue(move |hyprland| options.apply(hyprland))
                .is_err()
            {
                return;
            }
            reapply_overlay();
        } else if thread.queue(|_| {}).is_err() {
            return;
        }
        match ipc::follow(|event| on_event(&thread, event)) {
            ipc::FollowOutcome::Stopped => return,
            ipc::FollowOutcome::Disconnected => {
                backoff = INITIAL_BACKOFF;
                std::thread::sleep(backoff);
            }
            ipc::FollowOutcome::Unavailable => {
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
        }
        if thread.queue(|_| {}).is_err() {
            return;
        }
    }
}

const OVERLAY_RULE: &str = "kopuz-lyrics-overlay";

static OVERLAY_WORKER: std::sync::Mutex<Option<std::sync::mpsc::Sender<OverlayCommand>>> =
    std::sync::Mutex::new(None);

enum OverlayCommand {
    Place {
        rule: String,
        reply: std::sync::mpsc::SyncSender<bool>,
    },
    Drop,
    Reapply,
}

fn drop_overlay_rule() -> String {
    format!(
        "hl.window_rule({{ name = {}, enabled = false }})",
        lua_string(OVERLAY_RULE)
    )
}

fn run_overlay_loop(
    rx: std::sync::mpsc::Receiver<OverlayCommand>,
    mut exec: impl FnMut(&str) -> bool,
) {
    let mut current: Option<String> = None;
    for command in rx {
        match command {
            OverlayCommand::Place { rule, reply } => {
                current = Some(rule.clone());
                let placed = exec(&rule);
                let _ = reply.send(placed);
            }
            OverlayCommand::Drop => {
                current = None;
                exec(&drop_overlay_rule());
            }
            OverlayCommand::Reapply => {
                if let Some(rule) = current.as_deref() {
                    exec(rule);
                }
            }
        }
    }
}

fn overlay_worker() -> Option<std::sync::mpsc::Sender<OverlayCommand>> {
    let mut slot = OVERLAY_WORKER.lock().ok()?;
    if let Some(existing) = slot.as_ref() {
        return Some(existing.clone());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    match std::thread::Builder::new()
        .name("hyprland-overlay".into())
        .spawn(move || run_overlay_loop(rx, eval))
    {
        Ok(_) => {
            *slot = Some(tx.clone());
            Some(tx)
        }
        Err(error) => {
            tracing::warn!(%error, "could not start Hyprland overlay worker");
            None
        }
    }
}

fn reapply_overlay() {
    if let Ok(slot) = OVERLAY_WORKER.lock()
        && let Some(tx) = slot.as_ref()
    {
        let _ = tx.send(OverlayCommand::Reapply);
    }
}

impl qobject::Hyprland {
    fn place_overlay(&self, title: &QString, edge: &QString, margin: i32) -> bool {
        if !ipc::has_env() {
            return false;
        }
        let rule = overlay_rule(&title.to_string(), &edge.to_string(), margin);
        let Some(tx) = overlay_worker() else {
            return false;
        };
        let (reply, receiver) = std::sync::mpsc::sync_channel(1);
        if tx.send(OverlayCommand::Place { rule, reply }).is_err() {
            return false;
        }
        receiver
            .recv_timeout(Duration::from_millis(50))
            .unwrap_or(false)
    }

    fn drop_overlay(&self) {
        if !ipc::has_env() {
            return;
        }
        if let Some(tx) = overlay_worker() {
            let _ = tx.send(OverlayCommand::Drop);
        }
    }
}

#[cfg(target_os = "linux")]
static SHORTCUTS: std::sync::Mutex<Option<tokio::sync::watch::Sender<Vec<NewShortcut>>>> =
    std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
struct NewShortcut {
    id: String,
    description: String,
}

impl qobject::Hyprland {
    #[cfg(not(target_os = "linux"))]
    fn bind_shortcuts(self: Pin<&mut Self>, _list: &QString) {}

    #[cfg(target_os = "linux")]
    fn bind_shortcuts(self: Pin<&mut Self>, list: &QString) {
        let list: Vec<NewShortcut> = serde_json::from_str(&list.to_string()).unwrap_or_default();
        let Ok(mut current) = SHORTCUTS.lock() else {
            return;
        };
        if let Some(tx) = current.as_ref()
            && !tx.is_closed()
        {
            tx.send_replace(list);
            return;
        }
        *current = None;
        if list.is_empty() {
            return;
        }
        let Some(link) = crate::link::link() else {
            return;
        };
        let (tx, rx) = tokio::sync::watch::channel(list);
        *current = Some(tx);
        let thread = self.qt_thread();
        link.runtime.spawn(portal::manage(rx, thread));
    }

    fn shortcut_app(&self) -> QString {
        QString::from(&app_id())
    }

    fn export_colors(&self, colors: &QString) -> QString {
        let Some(dir) = colors_dir() else {
            return QString::from(i18n::t("qt_cache"));
        };
        let colors: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&colors.to_string()).unwrap_or_default();
        let colors: Vec<(String, String)> = colors
            .into_iter()
            .filter(|(_, value)| is_hex(value))
            .map(|(role, value)| (snake(&role), value.to_ascii_lowercase()))
            .collect();
        match write_colors(&dir, &colors) {
            Ok(()) => QString::default(),
            Err(error) => {
                tracing::warn!(%error, "could not export colors");
                QString::from(error.to_string())
            }
        }
    }

    fn colors_dir(&self) -> QString {
        colors_dir()
            .map(|dir| QString::from(dir.to_string_lossy().as_ref()))
            .unwrap_or_default()
    }
}

fn colors_dir() -> Option<std::path::PathBuf> {
    let base = directories::BaseDirs::new()?;
    Some(
        base.cache_dir()
            .join(config::flavor::Flavor::current().name())
            .join("colors"),
    )
}

fn is_hex(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// `onPrimaryContainer` as `on_primary_container`.
fn snake(role: &str) -> String {
    let mut out = String::with_capacity(role.len() + 4);
    for c in role.chars().filter(char::is_ascii_alphanumeric) {
        if c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// The same colors for JSON readers, GTK CSS (Waybar), hyprlang (Hyprlock and
/// older Hyprland configs) and Lua (Hyprland's own). Each file is replaced whole,
/// so a tool watching it never reads half of one.
fn write_colors(dir: &std::path::Path, colors: &[(String, String)]) -> std::io::Result<()> {
    static EXPORT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let _guard = EXPORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dir)?;
    let json: serde_json::Map<String, serde_json::Value> = colors
        .iter()
        .map(|(role, value)| (role.clone(), value.clone().into()))
        .collect();
    let rgb = |value: &str| format!("rgb({})", &value[1..]);
    let files = [
        (
            "colors.json",
            serde_json::to_string_pretty(&json).unwrap_or_default(),
        ),
        (
            "colors.css",
            colors
                .iter()
                .map(|(role, value)| format!("@define-color kopuz_{role} {value};\n"))
                .collect(),
        ),
        (
            "hyprland.conf",
            colors
                .iter()
                .map(|(role, value)| format!("$kopuz_{role} = {}\n", rgb(value)))
                .collect(),
        ),
        (
            "hyprland.lua",
            format!(
                "return {{\n{}}}\n",
                colors
                    .iter()
                    .map(|(role, value)| format!("  {role} = \"{}\",\n", rgb(value)))
                    .collect::<String>()
            ),
        ),
    ];
    for (name, text) in files {
        let path = dir.join(name);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let partial = dir.join(format!(".{name}.{}.{seq}.partial", std::process::id()));
        if let Err(error) = std::fs::write(&partial, text) {
            let _ = std::fs::remove_file(&partial);
            return Err(error);
        }
        if let Err(error) = std::fs::rename(&partial, &path) {
            let _ = std::fs::remove_file(&partial);
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod portal {
    use std::time::Duration;

    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use cxx_qt::CxxQtThread;
    use cxx_qt_lib::QString;
    use futures_util::StreamExt as _;
    use tokio::sync::watch;

    enum SessionEnd {
        Rebind,
        Disconnected,
        Shutdown,
    }

    pub async fn manage(
        mut desired: watch::Receiver<Vec<super::NewShortcut>>,
        thread: CxxQtThread<super::qobject::Hyprland>,
    ) {
        const INITIAL_BACKOFF: Duration = Duration::from_secs(2);
        const MAX_BACKOFF: Duration = Duration::from_secs(30);
        let mut backoff = INITIAL_BACKOFF;
        loop {
            let list = desired.borrow_and_update().clone();
            if list.is_empty() {
                if desired.changed().await.is_err() {
                    return;
                }
                backoff = INITIAL_BACKOFF;
                continue;
            }
            match bind_once(&list, &mut desired, &thread).await {
                Ok(SessionEnd::Shutdown) => return,
                Ok(SessionEnd::Rebind) => {
                    backoff = INITIAL_BACKOFF;
                }
                Ok(SessionEnd::Disconnected) => {
                    backoff = INITIAL_BACKOFF;
                    tokio::select! {
                        changed = desired.changed() => {
                            if changed.is_err() {
                                return;
                            }
                        }
                        () = tokio::time::sleep(backoff) => {}
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "could not bind global shortcuts");
                    tokio::select! {
                        changed = desired.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            backoff = INITIAL_BACKOFF;
                        }
                        () = tokio::time::sleep(backoff) => {
                            backoff = (backoff * 2).min(MAX_BACKOFF);
                        }
                    }
                }
            }
        }
    }

    async fn bind_once(
        list: &[super::NewShortcut],
        desired: &mut watch::Receiver<Vec<super::NewShortcut>>,
        thread: &CxxQtThread<super::qobject::Hyprland>,
    ) -> ashpd::Result<SessionEnd> {
        if let Ok(app) = ashpd::AppID::try_from(super::app_id().as_str()) {
            let reg = tokio::select! {
                biased;
                changed = desired.changed() => {
                    return Ok(if changed.is_ok() { SessionEnd::Rebind } else { SessionEnd::Shutdown });
                }
                res = ashpd::register_host_app(app) => res,
            };
            if let Err(error) = reg {
                tracing::debug!(%error, "the portal did not register the app id");
            }
        }
        let portal = tokio::select! {
            biased;
            changed = desired.changed() => {
                return Ok(if changed.is_ok() { SessionEnd::Rebind } else { SessionEnd::Shutdown });
            }
            res = GlobalShortcuts::new() => res?,
        };
        let session = tokio::select! {
            biased;
            changed = desired.changed() => {
                return Ok(if changed.is_ok() { SessionEnd::Rebind } else { SessionEnd::Shutdown });
            }
            res = portal.create_session(Default::default()) => res?,
        };
        let shortcuts: Vec<NewShortcut> = list
            .iter()
            .map(|entry| NewShortcut::new(entry.id.as_str(), entry.description.as_str()))
            .collect();
        let bind_res = tokio::select! {
            biased;
            changed = desired.changed() => {
                let _ = session.close().await;
                return Ok(if changed.is_ok() { SessionEnd::Rebind } else { SessionEnd::Shutdown });
            }
            res = portal.bind_shortcuts(&session, &shortcuts, None, Default::default()) => res,
        };
        if let Err(error) = bind_res.and_then(|req| req.response()) {
            let _ = session.close().await;
            return Err(error);
        }
        let mut activated = match tokio::select! {
            biased;
            changed = desired.changed() => {
                let _ = session.close().await;
                return Ok(if changed.is_ok() { SessionEnd::Rebind } else { SessionEnd::Shutdown });
            }
            res = portal.receive_activated() => res,
        } {
            Ok(stream) => stream,
            Err(error) => {
                let _ = session.close().await;
                return Err(error);
            }
        };
        loop {
            tokio::select! {
                biased;
                changed = desired.changed() => {
                    let _ = session.close().await;
                    return Ok(if changed.is_ok() { SessionEnd::Rebind } else { SessionEnd::Shutdown });
                }
                event = activated.next() => {
                    let Some(event) = event else {
                        let _ = session.close().await;
                        return Ok(SessionEnd::Disconnected);
                    };
                    tracing::debug!(id = event.shortcut_id(), "global shortcut");
                    let id = QString::from(event.shortcut_id());
                    if thread.queue(move |hyprland| hyprland.shortcut(id)).is_err() {
                        let _ = session.close().await;
                        return Ok(SessionEnd::Shutdown);
                    }
                }
            }
        }
    }
}

fn overlay_rule(title: &str, edge: &str, margin: i32) -> String {
    let margin = margin.max(0);
    let y = if edge == "top" {
        margin.to_string()
    } else {
        format!("monitor_h-window_h-{margin}")
    };
    format!(
        "hl.window_rule({{ name = {}, match = {{ title = {} }}, float = true, pin = true, \
         no_focus = true, no_initial_focus = true, border_size = 0, no_shadow = true, \
         decorate = false, no_blur = true, move = {} }})",
        lua_string(OVERLAY_RULE),
        lua_string(&exact(title)),
        lua_string(&format!("(monitor_w-window_w)/2 {y}")),
    )
}

/// Runs Lua in Hyprland, which answers `ok` or the error.
fn eval(lua: &str) -> bool {
    match ipc::request(&format!("eval {lua}")) {
        Some(answer) if answer.trim() == "ok" => true,
        answer => {
            tracing::warn!(?answer, "Hyprland refused a rule");
            false
        }
    }
}

/// A Lua string literal holding `text`.
fn lua_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A regex matching exactly `text`.
fn exact(text: &str) -> String {
    let mut out = String::from("^");
    for c in text.chars() {
        if ".^$*+?()[]{}|\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('$');
    out
}

fn on_event(thread: &CxxQtThread<qobject::Hyprland>, event: &str) -> bool {
    if event == "configreloaded" {
        return reloaded(thread);
    }
    true
}

fn app_id() -> String {
    format!("{}.qt", config::flavor::Flavor::current().app_id())
}

fn reloaded(thread: &CxxQtThread<qobject::Hyprland>) -> bool {
    reapply_overlay();
    let Some(options) = Options::read() else {
        return thread.queue(|_| {}).is_ok();
    };
    thread
        .queue(move |hyprland| options.apply(hyprland))
        .is_ok()
}

#[cfg(unix)]
mod ipc {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Duration;

    pub enum FollowOutcome {
        Unavailable,
        Disconnected,
        Stopped,
    }

    fn socket(name: &str) -> Option<PathBuf> {
        let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
        Some(
            PathBuf::from(runtime)
                .join("hypr")
                .join(instance)
                .join(name),
        )
    }

    pub fn has_env() -> bool {
        socket(".socket.sock").is_some()
    }

    pub fn request(command: &str) -> Option<String> {
        let mut stream = UnixStream::connect(socket(".socket.sock")?).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .ok()?;
        stream.write_all(command.as_bytes()).ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok()?;
        Some(answer)
    }

    pub fn option(name: &str) -> Option<serde_json::Value> {
        serde_json::from_str(&request(&format!("j/getoption {name}"))?).ok()
    }

    pub fn follow(mut event: impl FnMut(&str) -> bool) -> FollowOutcome {
        let Some(stream) = socket(".socket2.sock").and_then(|path| UnixStream::connect(path).ok())
        else {
            return FollowOutcome::Unavailable;
        };
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else {
                return FollowOutcome::Disconnected;
            };
            let keep_going = event(
                line.split_once(">>")
                    .map_or(line.as_str(), |(name, _)| name),
            );
            if !keep_going {
                return FollowOutcome::Stopped;
            }
        }
        FollowOutcome::Disconnected
    }
}

#[cfg(not(unix))]
mod ipc {
    #[allow(dead_code)]
    pub enum FollowOutcome {
        Unavailable,
        Disconnected,
        Stopped,
    }

    pub fn has_env() -> bool {
        false
    }

    pub fn request(_command: &str) -> Option<String> {
        None
    }

    pub fn option(_name: &str) -> Option<serde_json::Value> {
        None
    }

    pub fn follow(_event: impl FnMut(&str) -> bool) -> FollowOutcome {
        FollowOutcome::Stopped
    }
}

#[cfg(test)]
mod tests {
    use super::{exact, first_color, is_hex, lua_string, overlay_rule, snake, write_colors};

    #[test]
    fn reads_the_first_gradient_stop() {
        let option = serde_json::json!({ "gradient": "ee33ccff 00ff99ee 45deg" });
        assert_eq!(first_color(&option).as_deref(), Some("#33ccff"));
    }

    #[test]
    fn reads_rgba_with_alpha_last() {
        let option = serde_json::json!({ "gradient": "rgba(3daee9ff) 0deg" });
        assert_eq!(first_color(&option).as_deref(), Some("#3daee9"));
    }

    #[test]
    fn ignores_what_is_not_a_color() {
        let option = serde_json::json!({ "gradient": "nothing" });
        assert_eq!(first_color(&option), None);
    }

    #[test]
    fn a_title_cannot_escape_its_lua_string() {
        assert_eq!(lua_string(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(exact("Kopuz (lyrics)"), r"^Kopuz \(lyrics\)$");
    }

    #[test]
    fn the_overlay_sits_on_the_chosen_edge() {
        let bottom = overlay_rule("Kopuz lyrics overlay", "bottom", 56);
        assert!(bottom.contains(r#"move = "(monitor_w-window_w)/2 monitor_h-window_h-56""#));
        assert!(bottom.contains(r#"title = "^Kopuz lyrics overlay$""#));
        let top = overlay_rule("Kopuz lyrics overlay", "top", -4);
        assert!(top.contains(r#"move = "(monitor_w-window_w)/2 0""#));
    }

    #[test]
    fn roles_become_snake_case_and_only_hex_passes() {
        assert_eq!(snake("onPrimaryContainer"), "on_primary_container");
        assert!(is_hex("#3daee9"));
        assert!(!is_hex("#3daee9ff"));
        assert!(!is_hex("red"));
    }

    #[test]
    fn every_format_holds_each_color() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let colors = [("primary".to_owned(), "#3daee9".to_owned())];
        write_colors(dir, &colors).expect("written");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect(name);
        assert!(read("colors.json").contains(r##""primary": "#3daee9""##));
        assert_eq!(read("colors.css"), "@define-color kopuz_primary #3daee9;\n");
        assert_eq!(read("hyprland.conf"), "$kopuz_primary = rgb(3daee9)\n");
        assert_eq!(
            read("hyprland.lua"),
            "return {\n  primary = \"rgb(3daee9)\",\n}\n"
        );
    }

    #[test]
    fn concurrent_color_exports_do_not_race_on_temp_files() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().to_path_buf();
        let handles: Vec<_> = (0..4)
            .map(|idx| {
                let dir = dir.clone();
                std::thread::spawn(move || {
                    let colors = [("primary".to_owned(), format!("#{idx:06x}"))];
                    for _ in 0..8 {
                        write_colors(&dir, &colors).expect("concurrent write");
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(dir.join("colors.json").is_file());
    }

    #[test]
    fn overlay_commands_execute_strictly_in_fifo_order() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (reply1, recv1) = std::sync::mpsc::sync_channel(1);
        let (reply2, recv2) = std::sync::mpsc::sync_channel(1);
        tx.send(super::OverlayCommand::Place {
            rule: "first".into(),
            reply: reply1,
        })
        .unwrap();
        tx.send(super::OverlayCommand::Drop).unwrap();
        tx.send(super::OverlayCommand::Place {
            rule: "second".into(),
            reply: reply2,
        })
        .unwrap();
        tx.send(super::OverlayCommand::Reapply).unwrap();
        drop(tx);
        let mut seen = Vec::new();
        super::run_overlay_loop(rx, |rule| {
            seen.push(rule.to_owned());
            true
        });
        assert!(recv1.recv().unwrap());
        assert!(recv2.recv().unwrap());
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[0], "first");
        assert!(seen[1].contains("enabled = false"));
        assert_eq!(seen[2], "second");
        assert_eq!(seen[3], "second");
    }
}
