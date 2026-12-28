{
  lib,
  stdenv,
  craneLib,
  gitRev ? null,
  callPackage,
  installShellFiles,
  makeWrapper,
  pkg-config,
  cmake,
  git,
  openssl,
  alsa-lib,
  libopus,
  ffmpeg,
  libcdio,
  libcdio-paranoia,
  pipewire,
  libpulseaudio,
}:
let
  # The daemon and its command-line client; both frontends run on it.
  pname = "kopuzd";
  inherit ((lib.importTOML ../../Cargo.toml).workspace.package) version;

  commonArgs = {
    inherit pname version;
    nativeBuildInputs = [
      pkg-config
      cmake
      makeWrapper
      # rookie's build script shells out to git.
      git
    ];
    buildInputs = [
      openssl
      libopus
    ]
    ++ lib.optionals stdenv.hostPlatform.isLinux [ alsa-lib ];
    strictDeps = true;
    doCheck = false;
    cargoExtraArgs = "--locked -p kopuz-kopuzd -p kopuz-ctl";
    RUSTY_V8_ARCHIVE = callPackage ./rusty-v8.nix { };

    src =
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
            (s + /apps/cli)
            (s + /packaging/systemd)
            (s + /Cargo.toml)
            (s + /Cargo.lock)
            (s + /.clippy.toml)
          ]
        );
      };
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
    nativeBuildInputs = commonArgs.nativeBuildInputs ++ [ installShellFiles ];

    postInstall = ''
      install -Dm644 packaging/systemd/kopuzd.service $out/share/systemd/user/kopuzd.service
      substituteInPlace $out/share/systemd/user/kopuzd.service \
        --replace-fail "ExecStart=kopuzd" "ExecStart=$out/bin/kopuzd"

      # kopuzd dlopens libcdio for audio CDs, so it is found at runtime rather than linked.
      # Spotify's Soloist, which kopuzd downloads and starts, opens its audio output the same way.
      wrapProgram $out/bin/kopuzd --prefix PATH : ${lib.makeBinPath [ ffmpeg ]} \
        --prefix LD_LIBRARY_PATH : ${
          lib.makeLibraryPath (
            [
              libcdio
              libcdio-paranoia
            ]
            ++ lib.optionals stdenv.hostPlatform.isLinux [
              pipewire
              libpulseaudio
            ]
          )
        }

      installShellCompletion --cmd kopuzctl \
        --bash <($out/bin/kopuzctl completions bash) \
        --fish <($out/bin/kopuzctl completions fish) \
        --zsh <($out/bin/kopuzctl completions zsh)
    '';

    meta = {
      description = "The Kopuz music daemon and its command-line client";
      homepage = "https://kopuz.moe";
      license = lib.licenses.eupl12;
      maintainers = with lib.maintainers; [
        temidaradev
        NotAShelf
      ];
      mainProgram = "kopuzd";
    };
  }
)
