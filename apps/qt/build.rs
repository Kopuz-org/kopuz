use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir("qml")
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "qml"))
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    let files = paths.iter().map(|path| {
        let singleton =
            std::fs::read_to_string(path).is_ok_and(|text| text.contains("pragma Singleton"));
        QmlFile::from(path).singleton(singleton)
    });
    println!("cargo:rerun-if-changed=qml");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=cpp");
    CxxQtBuilder::new_qml_module(QmlModule::new("Kopuz").qml_files(files))
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .qt_module("QuickShapes")
        .qt_module("Network")
        .qrc_resources(["assets/logo.png"])
        .qt_module("Widgets")
        .cpp_file("cpp/app.cpp")
        .files(["src/daemon.rs", "src/hyprland.rs"])
        .build();
}
