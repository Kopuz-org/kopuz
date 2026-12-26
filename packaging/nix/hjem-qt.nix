kopuz:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.kopuz-qt;
  toml = pkgs.formats.toml { };
in
{
  options.programs.kopuz-qt = {
    enable = lib.mkEnableOption "Kopuz for Qt";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = kopuz.packages.${pkgs.stdenv.hostPlatform.system}.kopuz-qt or null;
      defaultText = lib.literalExpression "kopuz.packages.${pkgs.stdenv.hostPlatform.system}.kopuz-qt";
      description = "Qt package to install. Set to null to manage configuration only.";
    };

    settings = lib.mkOption {
      type = toml.type;
      default = { };
      example = {
        navigation.position = "left";
        sidebar.always_visible = true;
        defaults.player.quality = true;
      };
      description = "Qt preferences in qt.toml. Put editable starting values under defaults.";
    };

    sharedSettings = lib.mkOption {
      type = toml.type;
      default = { };
      example.ui_style = "Material3";
      description = "Shared daemon settings in settings.d/50-hjem.toml, applied to all clients.";
    };
  };

  config = lib.mkIf cfg.enable {
    packages = lib.optional (cfg.package != null) cfg.package;
    xdg.config.files =
      lib.optionalAttrs (cfg.settings != { }) {
        "kopuz/qt.toml" = {
          generator = toml.generate "kopuz-qt.toml";
          value = cfg.settings;
        };
      }
      // lib.optionalAttrs (cfg.sharedSettings != { }) {
        "kopuz/settings.d/50-hjem.toml" = {
          generator = toml.generate "kopuz-shared.toml";
          value = cfg.sharedSettings;
        };
      };
  };
}
