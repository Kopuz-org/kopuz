//! What Kopuz reads from Hyprland over its IPC sockets. On any other desktop
//! `available` stays false and QML hides everything built on it.

use std::pin::Pin;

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
        let Some(options) = Options::read() else {
            return;
        };
        let thread = self.qt_thread();
        options.apply(self);
        let spawned = std::thread::Builder::new()
            .name("hyprland-events".into())
            .spawn(move || ipc::follow(|event| on_event(&thread, event)));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not follow Hyprland's events");
        }
    }
}

const OVERLAY_RULE: &str = "kopuz-lyrics-overlay";

/// The rule `placeOverlay` last set. A config reload drops rules added at
/// runtime, so it is set again after each one.
static OVERLAY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

impl qobject::Hyprland {
    fn place_overlay(&self, title: &QString, edge: &QString, margin: i32) -> bool {
        let rule = overlay_rule(&title.to_string(), &edge.to_string(), margin);
        let placed = eval(&rule);
        if let Ok(mut overlay) = OVERLAY.lock() {
            *overlay = Some(rule);
        }
        placed
    }

    fn drop_overlay(&self) {
        if let Ok(mut overlay) = OVERLAY.lock() {
            *overlay = None;
        }
        let rule = format!(
            "hl.window_rule({{ name = {}, enabled = false }})",
            lua_string(OVERLAY_RULE)
        );
        if let Some(link) = crate::link::link() {
            link.runtime.spawn_blocking(move || {
                eval(&rule);
            });
        } else {
            eval(&rule);
        }
    }
}

#[cfg(target_os = "linux")]
/// Stops the shortcuts bound last, which then closes their portal session.
static SHORTCUTS: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>> =
    std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
#[derive(serde::Deserialize)]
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
        if let Some(stop) = current.take() {
            let _ = stop.send(());
        }
        let Some(link) = crate::link::link() else {
            return;
        };
        if list.is_empty() {
            return;
        }
        let (stop, stopped) = tokio::sync::oneshot::channel();
        *current = Some(stop);
        let thread = self.qt_thread();
        link.runtime.spawn(async move {
            if let Err(error) = portal::bind(list, stopped, thread).await {
                tracing::warn!(%error, "could not bind global shortcuts");
            }
        });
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
        if let Some(link) = crate::link::link() {
            link.runtime.spawn_blocking(move || {
                if let Err(error) = write_colors(&dir, &colors) {
                    tracing::warn!(%error, "could not export colors");
                }
            });
            return QString::default();
        }
        match write_colors(&dir, &colors) {
            Ok(()) => QString::default(),
            Err(error) => QString::from(error.to_string()),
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
        let partial = dir.join(format!(".{name}.partial"));
        std::fs::write(&partial, text)?;
        std::fs::rename(&partial, &path)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod portal {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use cxx_qt::CxxQtThread;
    use cxx_qt_lib::QString;
    use futures_util::StreamExt as _;

    pub async fn bind(
        list: Vec<super::NewShortcut>,
        mut stopped: tokio::sync::oneshot::Receiver<()>,
        thread: CxxQtThread<super::qobject::Hyprland>,
    ) -> ashpd::Result<()> {
        // Outside a sandbox the portal only knows the app by the id registered here;
        // Hyprland lists the shortcuts under it. A second registration is refused, which is fine.
        if let Ok(app) = ashpd::AppID::try_from(super::app_id().as_str())
            && let Err(error) = ashpd::register_host_app(app).await
        {
            tracing::debug!(%error, "the portal did not register the app id");
        }
        let portal = GlobalShortcuts::new().await?;
        let session = portal.create_session(Default::default()).await?;
        let shortcuts: Vec<NewShortcut> = list
            .iter()
            .map(|entry| NewShortcut::new(entry.id.as_str(), entry.description.as_str()))
            .collect();
        portal
            .bind_shortcuts(&session, &shortcuts, None, Default::default())
            .await?
            .response()?;
        let mut activated = portal.receive_activated().await?;
        loop {
            tokio::select! {
                _ = &mut stopped => break,
                event = activated.next() => {
                    let Some(event) = event else { break };
                    tracing::debug!(id = event.shortcut_id(), "global shortcut");
                    let id = QString::from(event.shortcut_id());
                    super::queue(&thread, move |hyprland| hyprland.shortcut(id));
                }
            }
        }
        session.close().await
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

fn on_event(thread: &CxxQtThread<qobject::Hyprland>, event: &str) {
    if event == "configreloaded" {
        reloaded(thread);
    }
}

fn queue(
    thread: &CxxQtThread<qobject::Hyprland>,
    update: impl FnOnce(Pin<&mut qobject::Hyprland>) + Send + 'static,
) {
    if thread.queue(update).is_err() {
        tracing::debug!("the Hyprland object is gone");
    }
}

// Its own id beside the GPUI app's moe.kopuz.kopuz, so both can be installed: the desktop file,
// the Wayland app id and the owner of its portal shortcuts.
fn app_id() -> String {
    format!("{}.qt", config::flavor::Flavor::current().app_id())
}

fn reloaded(thread: &CxxQtThread<qobject::Hyprland>) {
    let overlay = OVERLAY.lock().ok().and_then(|overlay| overlay.clone());
    if let Some(rule) = overlay {
        eval(&rule);
    }
    let Some(options) = Options::read() else {
        return;
    };
    queue(thread, move |hyprland| options.apply(hyprland));
}

#[cfg(unix)]
mod ipc {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Duration;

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

    /// One request on the command socket; Hyprland answers and closes it.
    pub fn request(command: &str) -> Option<String> {
        let mut stream = UnixStream::connect(socket(".socket.sock")?).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        stream.write_all(command.as_bytes()).ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok()?;
        Some(answer)
    }

    pub fn option(name: &str) -> Option<serde_json::Value> {
        serde_json::from_str(&request(&format!("j/getoption {name}"))?).ok()
    }

    /// Calls `event` with each event's name until Hyprland closes the socket.
    pub fn follow(mut event: impl FnMut(&str)) {
        let Some(stream) = socket(".socket2.sock").and_then(|path| UnixStream::connect(path).ok())
        else {
            return;
        };
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else {
                return;
            };
            event(
                line.split_once(">>")
                    .map_or(line.as_str(), |(name, _)| name),
            );
        }
    }
}

#[cfg(not(unix))]
mod ipc {
    pub fn request(_command: &str) -> Option<String> {
        None
    }

    pub fn option(_name: &str) -> Option<serde_json::Value> {
        None
    }

    pub fn follow(_event: impl FnMut(&str)) {}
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
        let dir = std::env::temp_dir().join(format!("kopuz-colors-{}", std::process::id()));
        let colors = [("primary".to_owned(), "#3daee9".to_owned())];
        write_colors(&dir, &colors).expect("written");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect(name);
        assert!(read("colors.json").contains(r##""primary": "#3daee9""##));
        assert_eq!(read("colors.css"), "@define-color kopuz_primary #3daee9;\n");
        assert_eq!(read("hyprland.conf"), "$kopuz_primary = rgb(3daee9)\n");
        assert_eq!(
            read("hyprland.lua"),
            "return {\n  primary = \"rgb(3daee9)\",\n}\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
