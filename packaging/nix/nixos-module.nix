self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.kopuz;
  tomlFormat = pkgs.formats.toml { };
  defaultPackages = self.packages.${pkgs.stdenv.hostPlatform.system} or { };
  defaultPackage = defaultPackages.kopuz or defaultPackages.kopuzd or null;
  defaultDaemonPackage = defaultPackages.kopuzd or cfg.package;
  settingsFile = tomlFormat.generate "kopuz-nixos-settings.toml" cfg.settings;
in
{
  options.programs.kopuz = {
    enable = lib.mkEnableOption "Kopuz music player";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = defaultPackage;
      defaultText = lib.literalExpression "kopuz.packages.\${pkgs.stdenv.hostPlatform.system}.kopuz";
      description = "The Kopuz package to install system-wide.";
    };

    daemonPackage = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = defaultDaemonPackage;
      defaultText = lib.literalExpression "kopuz.packages.\${pkgs.stdenv.hostPlatform.system}.kopuzd";
      description = "The kopuzd package used when enableService is true.";
    };

    enableService = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Whether to enable the kopuzd systemd user service for all users.";
    };

    settings = lib.mkOption {
      type = tomlFormat.type;
      default = { };
      example = lib.literalExpression ''
        {
          theme = "default";
          exclusive_output = true;
          block_ai_music = true;
        }
      '';
      description = ''
        System-wide declarative settings linked into each user's
        `~/.config/kopuz/settings.d/00-nixos.toml` drop-in layer via systemd
        user tmpfiles. Keys pinned here render read-only while leaving every
        other setting editable per user.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = lib.optional (cfg.package != null) cfg.package;

    environment.etc."kopuz/settings.toml" = lib.mkIf (cfg.settings != { }) {
      source = settingsFile;
    };

    systemd.user.tmpfiles.rules = lib.mkIf (cfg.settings != { }) [
      "d %h/.config/kopuz/settings.d 0755 - - - -"
      "L+ %h/.config/kopuz/settings.d/00-nixos.toml - - - - /etc/kopuz/settings.toml"
    ];

    systemd.user.services.kopuzd = lib.mkIf (cfg.enableService && cfg.daemonPackage != null) {
      description = "Kopuz music daemon";
      # NixOS would pin PATH to coreutils, and browser sign-in looks browsers up there.
      enableDefaultPath = false;
      unitConfig.ConditionUser = "!@system";
      after = [
        "graphical-session.target"
        "sound.target"
        "pipewire-pulse.service"
        "pulseaudio.service"
      ];
      wantedBy = [ "default.target" ];
      serviceConfig = {
        Type = "simple";
        ExecStart = "${lib.getExe' cfg.daemonPackage "kopuzd"}";
        Restart = "on-failure";
        RestartSec = 5;
      };
    };
  };
}
