{
  lib,
  craneLib,
  gitRev ? null,
  pkg-config,
  pipewire,
  qt6,
  libGL,
  libglvnd,
  libxkbcommon,
  wayland,
  fontconfig,
  kopuzd,
  runCommand,
}:
let
  # The Qt Quick app (apps/qt), with kopuzd and kopuzctl beside it in bin/, where the app looks for
  # the daemon. Installable next to the GPUI app: its own binary, desktop file and icon.
  pname = "kopuz-qt";
  inherit ((lib.importTOML ../../Cargo.toml).workspace.package) version;

  # The version is stamped before crane sees the source, which rewrites every manifest for its deps build.
  src = runCommand "kopuz-qt-pinned-source" { } ''
    cp -r ${rawSrc} $out
    chmod -R u+w $out
    cd $out
    bash scripts/pin-frontend.sh --no-lock apps/qt ${version}
  '';

  rawSrc =
    let
      fs = lib.fileset;
      s = ../../.;
    in
    fs.toSource {
      root = s;
      fileset = fs.intersection (fs.fromSource (lib.sources.cleanSource s)) (
        fs.unions [
          (s + /.cargo)
          (s + /shared)
          (s + /daemon)
          (s + /apps/common)
          (s + /apps/qt)
          # A dev-dependency of daemon/kopuzd, so the root workspace loads.
          (s + /apps/cli)
          (s + /Cargo.toml)
          (s + /Cargo.lock)
          (s + /.clippy.toml)
          (s + /scripts/pin-frontend.sh)
        ]
      );
    };

  # cxx-qt finds every module's .prl through a single qmake prefix.
  qtEnv = qt6.env "kopuz-qt-build" (with qt6; [
    qtdeclarative
    qtmultimedia
    qtsvg
    qtwayland
  ]);

  commonArgs = {
    # qtbase's setup hook resets QMAKE to its own prefix.
    preBuild = ''
      export QMAKE="${qtEnv}/bin/qmake6"
    '';
    inherit pname version src;
    nativeBuildInputs = [
      pkg-config
      qt6.wrapQtAppsHook
    ];
    buildInputs = [
      qt6.qtbase
      qt6.qtdeclarative
      qt6.qtmultimedia
      qt6.qtsvg
      qt6.qtwayland
      libGL
      libglvnd
      libxkbcommon
      wayland
      fontconfig
    ];
    strictDeps = true;
    doCheck = false;
    # Not --locked: pinning moves the app's version, and cargo follows offline.
    cargoExtraArgs = "--manifest-path apps/qt/Cargo.toml -p kopuz-qt";
    # The app is its own workspace; this keeps its build, and the deps build it reuses, in crane's target/.
    CARGO_TARGET_DIR = "target";
    # Both lockfiles: the app builds from its own, and crane's install step loads kopuz's workspace too.
    cargoVendorDir = craneLib.vendorMultipleCargoDeps {
      cargoLockList = [
        ../../Cargo.lock
        ../../apps/qt/Cargo.lock
      ];
    };
    # The hook would wrap the kopuzd links too; only the app is wrapped, below.
    dontWrapQtApps = true;
  };

  cargoArtifacts = craneLib.buildDepsOnly commonArgs;
in
craneLib.buildPackage (
  commonArgs
  # Only on the final build, so the deps build keeps one hash across commits and Cachix can serve it.
  // lib.optionalAttrs (gitRev != null) {
    KOPUZ_GIT_COMMIT = gitRev;
  }
  // {
    inherit cargoArtifacts;

    # crane's own install only finds binaries of kopuz's workspace, and the app is in its own.
    installPhaseCommand = ''
      install -Dm755 -t $out/bin target/release/kopuz-qt
    '';

    postInstall = ''
      ln -s ${kopuzd}/bin/kopuzd ${kopuzd}/bin/kopuzctl $out/bin/

      install -Dm644 apps/qt/data/moe.kopuz.kopuz.qt.desktop \
        $out/share/applications/moe.kopuz.kopuz.qt.desktop
      substituteInPlace $out/share/applications/moe.kopuz.kopuz.qt.desktop \
        --replace-fail "Exec=kopuz-qt" "Exec=$out/bin/kopuz-qt"
      install -Dm644 apps/qt/assets/logo.png \
        $out/share/icons/hicolor/128x128/apps/moe.kopuz.kopuz.qt.png
    '';

    postFixup = ''
      # Qt Multimedia loads PipeWire at runtime.
      wrapQtApp $out/bin/kopuz-qt --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ pipewire ]}
    '';

    meta = {
      description = "Fast, modern music player with Jellyfin and local library support (Qt Quick frontend)";
      homepage = "https://kopuz.moe";
      license = lib.licenses.eupl12;
      maintainers = with lib.maintainers; [
        temidaradev
        NotAShelf
      ];
      platforms = lib.platforms.linux;
      mainProgram = "kopuz-qt";
    };
  }
)
