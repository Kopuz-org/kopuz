{
  lib,
  stdenv,
  craneLib,
  gitRev ? null,
  makeWrapper,
  pkg-config,
  cmake,
  git,
  openssl,
  alsa-lib,
  libopus,
  wayland,
  vulkan-loader,
  libxcb,
  libxkbcommon,
  libx11,
  fontconfig,
  freetype,
  kopuzd,
  runCommand,
}:
let
  # The GPUI app (apps/kopuz), with kopuzd and kopuzctl beside it in bin/, where the app looks for
  # the daemon. It builds against this tree's contract crates by path; pin-frontend.sh stamps the version.
  pname = "kopuz";
  inherit ((lib.importTOML ../../Cargo.toml).workspace.package) version;

  # Linked or dlopened by gpui at runtime.
  gpuiLibs = [
    wayland
    vulkan-loader
    libxcb
    libxkbcommon
    libx11
    fontconfig
    freetype
  ];

  # The version is stamped before crane sees the source, which rewrites every manifest for its deps build.
  src = runCommand "kopuz-pinned-source" { } ''
    cp -r ${rawSrc} $out
    chmod -R u+w $out
    cd $out
    bash scripts/pin-frontend.sh --no-lock apps/kopuz ${version}
  '';

  commonArgs = {
    inherit pname version src;
    nativeBuildInputs = [
      pkg-config
      cmake
      makeWrapper
      # rookie's build script shells out to git.
      git
    ];
    buildInputs = [
      openssl
      alsa-lib
      libopus
    ]
    ++ gpuiLibs;
    strictDeps = true;
    doCheck = false;
    # Not --locked: pinning moves the app's version, and cargo follows offline.
    cargoExtraArgs = "--manifest-path apps/kopuz/Cargo.toml -p kopuz";
    # The app is its own workspace; this keeps its build, and the deps build it reuses, in crane's target/.
    CARGO_TARGET_DIR = "target";
    # Both lockfiles: the app builds from its own, and crane's install step loads kopuz's workspace too.
    cargoVendorDir = craneLib.vendorMultipleCargoDeps {
      cargoLockList = [
        ../../Cargo.lock
        ../../apps/kopuz/Cargo.lock
      ];
    };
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
          (s + /daemon)
          (s + /apps/common)
          (s + /apps/kopuz)
          # A dev-dependency of daemon/kopuzd, so the root workspace loads.
          (s + /apps/cli)
          (s + /data)
          (s + /Cargo.toml)
          (s + /Cargo.lock)
          (s + /.clippy.toml)
          (s + /scripts/pin-frontend.sh)
        ]
      );
    };

  # crane stubs every crate in src for the deps build, but the patched gpui platform crate is a dependency.
  dummySrc = craneLib.mkDummySrc {
    inherit (commonArgs) src;
    extraDummyScript = ''
      rm -rf $out/apps/kopuz/vendor/gpui-pre-linux
      cp -r ${../../apps/kopuz/vendor/gpui-pre-linux} $out/apps/kopuz/vendor/gpui-pre-linux
      chmod -R u+w $out/apps/kopuz/vendor/gpui-pre-linux
    '';
  };

  cargoArtifacts = craneLib.buildDepsOnly (commonArgs // { inherit dummySrc; });
in
craneLib.buildPackage (
  commonArgs
  # Only on the final build, so the deps build keeps one hash across commits and Cachix can serve it.
  // lib.optionalAttrs (gitRev != null) {
    KOPUZ_GIT_COMMIT = gitRev;
  }
  // {
    inherit cargoArtifacts;

    # Borealis reports Vulkan conformance 0.0.0.0, so wgpu hides the Apple GPU
    # before GPUI can test it. This GPUI snapshot ignores wgpu's environment flags.
    postPatch = lib.optionalString stdenv.hostPlatform.isAarch64 ''
      cd apps/kopuz
      cp -rL "$cargoVendorDir"/*/gpui-pre-wgpu-* vendor/gpui-pre-wgpu
      chmod -R u+w vendor/gpui-pre-wgpu
      patch -d vendor/gpui-pre-wgpu -p1 < ${./gpui-apple-gpu.patch}
      substituteInPlace Cargo.toml --replace-fail '[patch.crates-io]' \
        '[patch.crates-io]
      gpui-pre-wgpu = { path = "vendor/gpui-pre-wgpu" }'
      cd ../..
    '';

    # crane's own install only finds binaries of kopuz's workspace, and the app is in its own.
    installPhaseCommand = ''
      install -Dm755 -t $out/bin target/release/kopuz
    '';

    postInstall = ''
      ln -s ${kopuzd}/bin/kopuzd ${kopuzd}/bin/kopuzctl $out/bin/
      mkdir -p $out/share/systemd/user
      ln -s ${kopuzd}/share/systemd/user/kopuzd.service $out/share/systemd/user/kopuzd.service

      install -Dm644 data/moe.kopuz.kopuz.desktop $out/share/applications/moe.kopuz.kopuz.desktop
      substituteInPlace $out/share/applications/moe.kopuz.kopuz.desktop \
        --replace-fail "Exec=kopuz" "Exec=$out/bin/kopuz"
      install -Dm644 data/moe.kopuz.kopuz.metainfo.xml $out/share/metainfo/moe.kopuz.kopuz.metainfo.xml
      install -Dm644 apps/kopuz/assets/logo.svg \
        $out/share/icons/hicolor/scalable/apps/moe.kopuz.kopuz.svg

      wrapProgram $out/bin/kopuz --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath gpuiLibs}
    '';

    meta = {
      description = "Fast, modern music player with Jellyfin and local library support";
      homepage = "https://kopuz.moe";
      license = lib.licenses.eupl12;
      maintainers = with lib.maintainers; [
        temidaradev
        NotAShelf
      ];
      # gpui compiles its Metal shaders with xcrun, which the Darwin sandbox does not have.
      platforms = lib.platforms.linux;
      mainProgram = "kopuz";
    };
  }
)
