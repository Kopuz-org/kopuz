# Evaluates the overlay and both modules. Home Manager is not a flake input, so the options its module sets are stubs.
{
  self,
  lib,
  pkgs,
}:
let
  inherit (pkgs.stdenv.hostPlatform) system;
  kopuz = {
    enable = true;
    enableService = true;
    settings.block_ai_music = true;
  };
  stub = type: lib.mkOption { inherit type; };

  nixos = lib.nixosSystem {
    modules = [
      self.nixosModules.default
      (
        { pkgs, ... }:
        {
          nixpkgs.hostPlatform = system;
          system.stateVersion = lib.trivial.release;
          nixpkgs.overlays = [ self.overlays.default ];
          programs.kopuz = kopuz // {
            package = pkgs.kopuz;
          };
        }
      )
    ];
  };

  homeManager = lib.evalModules {
    specialArgs = { inherit pkgs; };
    modules = [
      self.homeManagerModules.default
      {
        options = with lib.types; {
          home.packages = stub (listOf package);
          home.file = stub (attrsOf anything);
          xdg.configFile = stub (attrsOf anything);
          systemd.user.services = stub (attrsOf anything);
        };
        config.programs.kopuz = kopuz // {
          dropins."10-audio".audio_buffer_frames = 512;
        };
      }
    ];
  };
in
{
  home-manager-module = pkgs.writeText "kopuz-home-manager-module" (
    builtins.toJSON { inherit (homeManager.config) home xdg systemd; }
  );
}
// lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
  nixos-module = pkgs.writeText "kopuz-nixos-module" (
    builtins.toJSON [
      nixos.config.systemd.user.units."kopuzd.service".unit
      nixos.config.systemd.user.tmpfiles.rules
      nixos.config.environment.etc."kopuz/settings.toml".source
      nixos.config.programs.kopuz.package
    ]
  );
}
