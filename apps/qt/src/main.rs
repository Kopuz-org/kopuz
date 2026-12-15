mod daemon;
mod hyprland;
mod link;
mod palette;
mod server;
mod translate;

use std::ffi::{c_char, c_int};

unsafe extern "C" {
    fn kopuz_exec(url: *const c_char) -> c_int;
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
    let code = unsafe { kopuz_exec(c"qrc:/qt/qml/Kopuz/qml/Main.qml".as_ptr()) };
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
