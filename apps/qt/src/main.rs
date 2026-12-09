mod daemon;
mod link;
mod palette;
mod server;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    i18n::init(&language());
    cxx_qt::init_qml_module!("Kopuz");
    let mut app = QGuiApplication::new();
    if let Some(app) = app.as_mut() {
        let mut app = app;
        app.as_mut().set_application_name(&QString::from("Kopuz"));
        app.as_mut().set_organization_name(&QString::from("Kopuz"));
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/Kopuz/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}

/// The user's language as the catalogs name it, `pt-BR` from `pt_BR.UTF-8`.
fn language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty() && value != "C" && value != "POSIX")
        .map(|value| value.split('.').next().unwrap_or("en").replace('_', "-"))
        .unwrap_or_else(|| "en".to_owned())
}
