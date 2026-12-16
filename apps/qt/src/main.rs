mod daemon;
mod hyprland;
mod launch;
mod link;
mod palette;
#[cfg(target_os = "linux")]
mod portal;
mod server;
mod translate;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod tray;
mod wallpaper;

use std::ffi::{CString, c_char, c_int};

unsafe extern "C" {
    fn kopuz_exec(url: *const c_char, open: *const c_char) -> c_int;
    pub(crate) fn kopuz_retranslate();
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    i18n::init(&language());
    if let Some(base) = directories::BaseDirs::new() {
        let dir = base
            .cache_dir()
            .join(config::flavor::Flavor::current().name())
            .join("logs");
        utils::logs::set_log_dir(dir);
    }
    cxx_qt::init_qml_module!("Kopuz");
    let tcp = std::env::var("KOPUZ_DAEMON_ADDR").ok();
    let socket = link::socket();
    let message = serde_json::json!({
        "name": config::flavor::Flavor::current().display_name(),
        "desktop": format!("{}.qt", config::flavor::Flavor::current().app_id()),
        "tcp": tcp.is_some() || cfg!(windows),
        "address": tcp.or_else(|| socket.map(|p| p.to_string_lossy().into_owned())),
        "launch": launch::current(),
    });
    let Ok(payload) = CString::new(message.to_string()) else {
        tracing::error!("could not encode open requests");
        return;
    };
    let code = unsafe { kopuz_exec(c"qrc:/qt/qml/Kopuz/qml/Main.qml".as_ptr(), payload.as_ptr()) };
    daemon::pause_on_quit();
    std::process::exit(code);
}

fn language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty() && value != "C" && value != "POSIX")
        .map(|value| value.split('.').next().unwrap_or("en").replace('_', "-"))
        .unwrap_or_else(|| "en".to_owned())
}
