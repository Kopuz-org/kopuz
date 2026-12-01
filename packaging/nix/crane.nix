{
  lib,
  stdenv,
  craneLib,
  gitRev ? null,
  kopuzd,
  runCommand,
  # The legacy app's source: the apps/legacy submodule, or the pinned kopuz-legacy input where a fetch left it out.
  appSrc,
  pkg-config,
  cmake,
  git,
  openssl,
  tailwindcss_4,
  dioxus-cli,
  # Runtime deps
  ffmpeg,
  libcdio,
  libcdio-paranoia,
  # Linux Deps
  wrapGAppsHook3,
  webkitgtk_4_1,
  gtk3,
  libsoup_3,
  glib-networking,
  alsa-lib,
  xdotool,
  wayland,
  dbus,
  libayatana-appindicator,
  gst_all_1,
  # Darwin deps
  libopus,
}:
let
  pname = "kopuz-legacy";
  inherit ((lib.importTOML ../../Cargo.toml).workspace.package) version;

  nativeBuildInputs = [
    pkg-config
    cmake
    tailwindcss_4
    dioxus-cli
    git
  ]
  ++ lib.optionals stdenv.isLinux [ wrapGAppsHook3 ];

  buildInputs = [
    libcdio
    libcdio-paranoia
    libopus
  ]
  ++ lib.optionals stdenv.isLinux [
    webkitgtk_4_1
    gtk3
    libsoup_3
    glib-networking
    alsa-lib
    openssl
    xdotool
    wayland
    dbus
    libayatana-appindicator
    libopus
    # WebKit plays the music video through GStreamer and aborts when it finds no
    # audio sink. wrapGAppsHook3 puts these on GST_PLUGIN_SYSTEM_PATH_1_0.
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
    gst_all_1.gst-libav
  ];

  commonArgs = {
    inherit
      pname
      version
      src
      nativeBuildInputs
      buildInputs
      ;
    strictDeps = true;
    doCheck = false;
    # The apps/legacy submodule, built against this tree's contract crates (pin-frontend.sh points it here).
    # Not --locked: pinning moves the app's version and the contract crates' paths, and cargo follows offline.
    cargoExtraArgs = "--manifest-path apps/legacy/Cargo.toml -p kopuz-legacy";
    # The app is its own workspace; this keeps its build, and the deps build it reuses, in crane's target/.
    CARGO_TARGET_DIR = "target";
    cargoLock = "${appSrc}/Cargo.lock";
  };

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
          (s + /apps/common)
          (s + /data)
          (s + /Cargo.toml)
          (s + /Cargo.lock)
          (s + /.clippy.toml)
          (s + /scripts/pin-frontend.sh)
        ]
      );
    };

  # The app's manifests name kopuz by git; pinned, they name this tree. Done before crane sees the source, which
  # rewrites every manifest for its deps build.
  src = runCommand "kopuz-legacy-pinned-source" { } ''
    cp -r ${rawSrc} $out
    chmod -R u+w $out
    mkdir -p $out/apps
    rm -rf $out/apps/legacy
    cp -r ${appSrc} $out/apps/legacy
    chmod -R u+w $out/apps/legacy
    cd $out
    bash scripts/pin-frontend.sh --no-lock apps/legacy ${version}
  '';

  # Pre-build all external deps, this derivation is cached across source changes
  cargoArtifacts = craneLib.buildDepsOnly commonArgs;
in
craneLib.mkCargoDerivation (
  commonArgs
  # Only on the final build, so the deps build keeps one hash across commits and Cachix can serve it.
  // lib.optionalAttrs (gitRev != null) {
    KOPUZ_GIT_COMMIT = gitRev;
  }
  // {
    inherit cargoArtifacts;
    dontWrapGApps = true;

    buildPhaseCargoCommand = ''
      # The deps build's artifacts sit in this tree's target dir; dx reads it from cargo.
      export CARGO_TARGET_DIR="$PWD/target"
      pushd apps/legacy
      tailwindcss -i tailwind.css -o kopuz/assets/tailwind.css --minify

      ${lib.optionalString stdenv.isDarwin ''
              mkdir -p "$TMPDIR/fake-bin"
              cat > "$TMPDIR/fake-bin/codesign" <<'CODESIGN_EOF'
        #!/bin/sh
        exec true
        CODESIGN_EOF
              chmod +x "$TMPDIR/fake-bin/codesign"
              export PATH="$TMPDIR/fake-bin:$PATH"
      ''}

      dx build --release --platform desktop -p kopuz-legacy --offline
      popd
    '';

    installPhase = ''
      runHook preInstall

      mkdir -p $out/bin

      ${
        if stdenv.isLinux then
          ''
            cp -r target/dx/kopuz-legacy/release/linux/app/* $out/bin/

            install -Dm644 data/moe.kopuz.legacy.desktop \
              $out/share/applications/moe.kopuz.legacy.desktop
            substituteInPlace $out/share/applications/moe.kopuz.legacy.desktop \
              --replace-fail "Exec=kopuz-legacy" "Exec=$out/bin/kopuz-legacy"

            install -Dm644 apps/legacy/kopuz/assets/logo.png \
              $out/share/icons/hicolor/256x256/apps/moe.kopuz.legacy.png
          ''
        else
          ''
            cp -r target/dx/kopuz-legacy/release/macos/KopuzLegacy.app $out/bin/kopuz-legacy.app
            macBin=$(find $out/bin/kopuz-legacy.app/Contents/MacOS -maxdepth 1 -type f | head -1)
            ln -s "$macBin" $out/bin/kopuz-legacy
            # Beside the app's real binary, where it looks for the daemon.
            ln -s ${kopuzd}/bin/kopuzd $out/bin/kopuz-legacy.app/Contents/MacOS/kopuzd
            ln -s ${kopuzd}/bin/kopuzctl ${kopuzd}/bin/kopuzd $out/bin/
          ''
      }

      runHook postInstall
    '';

    preFixup = lib.optionalString stdenv.isLinux ''
      wrapProgram $out/bin/kopuz-legacy \
        "''${gappsWrapperArgs[@]}" \
        --chdir $out/bin \
        --set-default KOPUZD ${kopuzd}/bin/kopuzd \
        --prefix PATH : ${lib.makeBinPath [ ffmpeg ]} \
        --prefix LD_LIBRARY_PATH : ${
          lib.makeLibraryPath [
            libayatana-appindicator
            libcdio
            libcdio-paranoia
          ]
        }
    '';

    meta = {
      description = "The legacy Dioxus interface of the Kopuz music player";
      homepage = "https://kopuz.moe";
      license = lib.licenses.eupl12;
      maintainers = with lib.maintainers; [
        temidaradev
        NotAShelf
      ];
      platforms = lib.platforms.linux ++ lib.platforms.darwin;
      mainProgram = "kopuz-legacy";
    };
  }
)
