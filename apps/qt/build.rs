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
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Kopuz").qml_files(files))
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .qt_module("QuickShapes")
        .qt_module("Network")
        .qrc_resources([
            "assets/logo.png",
            "assets/adwaita/window-close-symbolic.png",
            "assets/adwaita/window-maximize-symbolic.png",
            "assets/adwaita/window-restore-symbolic.png",
            "assets/adwaita/window-minimize-symbolic.png",
            "assets/adwaita/COPYING",
            "assets/breeze/window-close.png",
            "assets/breeze/window-maximize.png",
            "assets/breeze/window-restore.png",
            "assets/breeze/window-minimize.png",
            "assets/breeze/COPYING",
        ])
        .qt_module("Widgets")
        .cpp_file("cpp/app.cpp")
        .files(["src/daemon.rs", "src/hyprland.rs"]);
    wayland(builder).build();
}

fn wayland(builder: CxxQtBuilder) -> CxxQtBuilder {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return builder;
    }
    let Ok(qt) = qt_build_utils::QtBuild::new(vec![
        "Core".into(),
        "Gui".into(),
        "WaylandClient".into(),
        "WaylandGlobal".into(),
    ]) else {
        return builder;
    };
    let version = qt.version().to_string();
    let private: Vec<_> = qt
        .include_paths()
        .into_iter()
        .map(|dir| dir.join(&version))
        .filter(|dir| dir.is_dir())
        .collect();
    if !private.iter().any(|dir| {
        dir.join("QtWaylandClient/private/qwaylandwindow_p.h")
            .is_file()
    }) || !private
        .iter()
        .any(|dir| dir.join("QtGui/qpa/qplatformwindow_p.h").is_file())
    {
        return builder;
    }
    // SAFETY: add only the matching Qt installation's versioned include paths.
    unsafe {
        builder.qt_module("WaylandClient").cc_builder(|cc| {
            for dir in &private {
                cc.include(dir).include(dir.join("QtGui"));
            }
            cc.define("KOPUZ_WAYLAND", None);
        })
    }
}
