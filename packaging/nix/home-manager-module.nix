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
in
{
  options.programs.kopuz = {
    enable = lib.mkEnableOption "Kopuz music player";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = defaultPackage;
      defaultText = lib.literalExpression "kopuz.packages.\${pkgs.stdenv.hostPlatform.system}.kopuz";
      description = "The Kopuz package to install. Set to null to manage configuration only.";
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
      description = "Whether to run the kopuzd background daemon as a systemd user service on Linux.";
    };

    settings = lib.mkOption {
      type = tomlFormat.type;
      default = { };
      example = lib.literalExpression ''
        {
          theme = "nord";
          exclusive_output = true;
          sample_rate_mode = "Source";
          equalizer = {
            enabled = true;
            limiter = true;
          };
        }
      '';
      description = ''
        Declarative settings written to `$XDG_CONFIG_HOME/kopuz/settings.toml`.
        Keys pinned here render read-only in Kopuz; all other settings remain
        editable and persist in `settings.local.toml`.
      '';
    };

    dropins = lib.mkOption {
      type = lib.types.attrsOf tomlFormat.type;
      default = { };
      example = lib.literalExpression ''
        {
          "10-audio" = {
            audio_buffer_frames = 512;
          };
        }
      '';
      description = ''
        Named TOML drop-in layers written to `$XDG_CONFIG_HOME/kopuz/settings.d/<name>.toml`.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = lib.optional (cfg.package != null) cfg.package;

    xdg.configFile = lib.mkIf (!pkgs.stdenv.hostPlatform.isDarwin) (
      lib.optionalAttrs (cfg.settings != { }) {
        "kopuz/settings.toml".source = tomlFormat.generate "kopuz-settings.toml" cfg.settings;
      }
      // lib.mapAttrs' (
        name: value:
        lib.nameValuePair "kopuz/settings.d/${name}.toml" {
          source = tomlFormat.generate "kopuz-dropin-${name}.toml" value;
        }
      ) cfg.dropins
    );

    home.file = lib.mkIf pkgs.stdenv.hostPlatform.isDarwin (
      lib.optionalAttrs (cfg.settings != { }) {
        "Library/Application Support/moe.kopuz.kopuz/settings.toml".source =
          tomlFormat.generate "kopuz-settings.toml" cfg.settings;
      }
      // lib.mapAttrs' (
        name: value:
        lib.nameValuePair "Library/Application Support/moe.kopuz.kopuz/settings.d/${name}.toml" {
          source = tomlFormat.generate "kopuz-dropin-${name}.toml" value;
        }
      ) cfg.dropins
    );

    systemd.user.services.kopuzd =
      lib.mkIf (cfg.enableService && pkgs.stdenv.hostPlatform.isLinux && cfg.daemonPackage != null)
        {
          Unit = {
            Description = "Kopuz music daemon";
            After = [ "graphical-session.target" ];
          };
          Service = {
            Type = "simple";
            ExecStart = lib.getExe' cfg.daemonPackage "kopuzd";
            Restart = "on-failure";
            RestartSec = 5;
          };
          Install = {
            WantedBy = [ "default.target" ];
          };
        };
  };
}
