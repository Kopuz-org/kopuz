//! Wallpaper-driven themes from [matugen](https://github.com/InioX/matugen) and
//! [pywal](https://github.com/dylanaraps/pywal).
//!
//! A generator can replace its file or rewrite it in place. Readers should
//! retain the last successful palette until the next complete write.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Upper bound on palette file size; real matugen/pywal JSON files are a few KiB.
const MAX_PALETTE_BYTES: u64 = 2 * 1024 * 1024;

/// Theme id the palette is injected under, and the value `Settings::ui.theme` carries while a generator drives the colours.
pub const THEME_ID: &str = "live";

/// Default matugen target, under the config dir so a template can point at it
/// without knowing the install layout.
const MATUGEN_FILE: &str = "matugen.json";

/// Pywal's colour groups mapped onto Kopuz's theme vars. Pywal always emits all
/// sixteen, so this only has to pick sensible roles for them.
const PYWAL_MAP: &[(&str, &str, &str)] = &[
    ("bg", "special", "background"),
    ("text", "special", "foreground"),
    ("text-muted", "colors", "color8"),
    ("surface", "colors", "color7"),
    ("progress", "colors", "color2"),
    ("accent-soft", "colors", "color12"),
    ("accent", "colors", "color4"),
    ("accent-alt", "colors", "color6"),
    ("accent-deep", "colors", "color0"),
    ("highlight", "colors", "color13"),
    ("highlight-dark", "colors", "color5"),
    ("danger", "colors", "color1"),
    ("raised", "colors", "color0"),
];

/// Where the palette is read from: the configured path, otherwise whichever
/// default already exists. Falls back to the matugen one so the settings screen
/// always has a concrete path to show.
pub fn resolve_path(configured: &str) -> PathBuf {
    if !configured.is_empty() {
        return PathBuf::from(configured);
    }
    let (matugen, wal) = default_paths();
    if matugen.exists() {
        return matugen;
    }
    wal.filter(|p| p.exists()).unwrap_or(matugen)
}

/// Watch both locations even when one generator has not written its file yet.
pub fn default_paths() -> (PathBuf, Option<PathBuf>) {
    (kopuz_config_dir().join(MATUGEN_FILE), pywal_path())
}

/// Where matugen writes for kopuz. A live theme is a desktop palette generator
/// following the running window manager, so the desktop config dir is the only
/// place it can be; the database's copy of this answer is not needed here.
fn kopuz_config_dir() -> PathBuf {
    config::flavor::project_dirs()
        .map(|dirs| dirs.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("./config"))
}

/// Where pywal writes its palette. It follows XDG on every platform it runs on,
/// so this doesn't go through `directories`.
fn pywal_path() -> Option<PathBuf> {
    let cache = match std::env::var_os("XDG_CACHE_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".cache"),
    };
    Some(cache.join("wal").join("colors.json"))
}

/// Raw palette text, `None` while the file doesn't exist. A generator that
/// hasn't run yet is the normal case, so that stays quiet.
///
/// Polling compares this verbatim rather than a modification time and length
/// stamp. Every palette is the same length, because the values are all
/// fixed-width hex, so a stamp would rest entirely on the filesystem's mtime
/// resolution and miss two wallpapers picked inside the same tick.
pub fn read(path: &Path) -> Option<String> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) => {
            tracing::debug!("live palette {} unreadable: {e}", path.display());
            return None;
        }
    };
    if !meta.is_file() {
        tracing::debug!("live palette {} is not a regular file", path.display());
        return None;
    }
    if meta.len() > MAX_PALETTE_BYTES {
        tracing::debug!(
            "live palette {} exceeds {} bytes ({} bytes)",
            path.display(),
            MAX_PALETTE_BYTES,
            meta.len()
        );
        return None;
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) => {
            tracing::debug!("live palette {} unreadable: {e}", path.display());
            return None;
        }
    };
    let mut raw = String::new();
    if let Err(e) = file.take(MAX_PALETTE_BYTES + 1).read_to_string(&mut raw) {
        tracing::debug!("live palette {} unreadable: {e}", path.display());
        return None;
    }
    if raw.len() as u64 > MAX_PALETTE_BYTES {
        tracing::debug!(
            "live palette {} grew past {} bytes",
            path.display(),
            MAX_PALETTE_BYTES
        );
        return None;
    }
    Some(raw)
}

/// Material and Kopuz use "surface" for different purposes. Keep the original
/// roles separate from the mapped theme so a look can use either set directly.
#[derive(Debug, serde::Serialize)]
pub struct Palette {
    pub vars: HashMap<String, String>,
    pub roles: HashMap<String, String>,
}

const MATERIAL_MAP: &[(&str, &str)] = &[
    ("bg", "surface"),
    ("text", "onSurface"),
    ("text-muted", "onSurfaceVariant"),
    ("surface", "outline"),
    ("progress", "primary"),
    ("accent-soft", "onPrimaryContainer"),
    ("accent", "primary"),
    ("accent-alt", "inversePrimary"),
    ("accent-deep", "primaryContainer"),
    ("highlight", "tertiary"),
    ("highlight-dark", "tertiaryContainer"),
    ("danger", "error"),
    ("raised", "surfaceContainer"),
];

fn valid_hex(hex: &str) -> bool {
    hex.strip_prefix('#')
        .is_some_and(|s| matches!(s.len(), 3 | 6) && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn role_name(name: &str) -> String {
    let mut parts = name.split('_');
    let mut role = parts.next().unwrap_or_default().to_owned();
    for word in parts {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            role.push(first.to_ascii_uppercase());
            role.push_str(chars.as_str());
        }
    }
    role
}

const MATERIAL_ROLES: &[&str] = &[
    "primary",
    "onPrimary",
    "primaryContainer",
    "onPrimaryContainer",
    "secondary",
    "onSecondary",
    "secondaryContainer",
    "onSecondaryContainer",
    "tertiary",
    "onTertiary",
    "tertiaryContainer",
    "onTertiaryContainer",
    "error",
    "onError",
    "errorContainer",
    "onErrorContainer",
    "surface",
    "surfaceBright",
    "surfaceDim",
    "onSurface",
    "onSurfaceVariant",
    "surfaceContainerLowest",
    "surfaceContainerLow",
    "surfaceContainer",
    "surfaceContainerHigh",
    "surfaceContainerHighest",
    "outline",
    "outlineVariant",
    "inverseSurface",
    "inverseOnSurface",
    "inversePrimary",
    "scrim",
    "shadow",
];

/// Parse matugen dumps, rendered templates and pywal without logging. The caller
/// can distinguish an incomplete write from a valid JSON file with no colours.
pub fn decode(raw: &str, dark: bool) -> serde_json::Result<Palette> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let mut roles = HashMap::new();
    let mut vars = if let Some(vars) = pywal_vars(&value) {
        vars
    } else {
        let mode = if dark { "dark" } else { "light" };
        let fallback = if dark { "light" } else { "dark" };
        let colors = value
            .get("colors")
            .filter(|v| v.is_object())
            .unwrap_or(&value);
        let scheme = colors
            .get(mode)
            .or_else(|| colors.get("default"))
            .or_else(|| colors.get(fallback))
            .unwrap_or(colors);
        let mut vars = HashMap::new();
        for (key, color) in scheme.as_object().into_iter().flatten() {
            let color = color
                .get(mode)
                .or_else(|| color.get("default"))
                .or_else(|| color.get(fallback))
                .unwrap_or(color);
            let Some(hex) = color
                .get("color")
                .or_else(|| color.get("hex"))
                .unwrap_or(color)
                .as_str()
                .filter(|s| valid_hex(s))
            else {
                continue;
            };
            let role = role_name(key);
            if MATERIAL_ROLES.contains(&role.as_str()) {
                roles.insert(role, hex.to_owned());
            }
            if MATERIAL_MAP.iter().any(|(token, _)| token == key) {
                vars.insert(key.clone(), hex.to_owned());
            }
        }
        if roles.keys().any(|key| key != "surface") {
            if !vars.contains_key("bg") {
                vars.remove("surface");
            }
            for &(token, role) in MATERIAL_MAP {
                if let Some(color) = roles.get(role) {
                    vars.entry(token.to_owned())
                        .or_insert_with(|| color.clone());
                }
            }
        } else {
            roles.clear();
        }
        vars
    };
    vars.retain(|_, value| valid_hex(value));
    Ok(Palette { vars, roles })
}

/// Theme vars from palette text. Malformed JSON means the user's template is
/// wrong, so it warns and leaves the current colours up.
pub fn parse(raw: &str, source: &Path) -> Option<HashMap<String, String>> {
    match decode(raw, true) {
        Ok(palette) => Some(palette.vars),
        Err(e) => {
            tracing::warn!("live palette {} is malformed: {e}", source.display());
            None
        }
    }
}

/// Pywal's shape. Both groups together are what tells it apart from a rendered
/// matugen template, which is flat.
fn pywal_vars(value: &serde_json::Value) -> Option<HashMap<String, String>> {
    let has_group = |key| value.get(key).is_some_and(serde_json::Value::is_object);
    if !(has_group("special") && has_group("colors")) {
        return None;
    }
    Some(
        PYWAL_MAP
            .iter()
            .filter_map(|(purpose, group, key)| {
                let hex = value.get(group)?.get(key)?.as_str()?;
                Some(((*purpose).to_string(), hex.to_string()))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_str(json: &str) -> HashMap<String, String> {
        parse(json, Path::new("palette.json")).expect("test json parses")
    }

    #[test]
    fn malformed_json_leaves_the_current_colours_alone() {
        assert!(parse("{ not json", Path::new("palette.json")).is_none());
    }

    #[test]
    fn a_rendered_template_is_read_flat() {
        let vars = read_str(r##"{"bg": "#101010", "text": "#eeeeee"}"##);
        assert_eq!(vars.get("bg").map(String::as_str), Some("#101010"));
        assert_eq!(vars.get("text").map(String::as_str), Some("#eeeeee"));
    }

    #[test]
    fn non_string_values_are_dropped_rather_than_failing_the_file() {
        let vars = read_str(r##"{"bg": "#101010", "alpha": 100}"##);
        assert_eq!(vars.get("bg").map(String::as_str), Some("#101010"));
        assert!(!vars.contains_key("alpha"));
    }

    #[test]
    fn pywal_colors_json_is_mapped_without_a_template() {
        let vars = read_str(
            r##"{
                "wallpaper": "/home/me/wall.png",
                "special": {"background": "#1d2021", "foreground": "#d4be98"},
                "colors": {"color0": "#1b1b1b", "color1": "#ea6962", "color2": "#a9b665",
                           "color4": "#7daea3", "color5": "#d3869b", "color6": "#89b482",
                           "color7": "#d4be98", "color8": "#a89984", "color12": "#7daea3",
                           "color13": "#d3869b"}
            }"##,
        );
        assert_eq!(vars.get("bg").map(String::as_str), Some("#1d2021"));
        assert_eq!(vars.get("text").map(String::as_str), Some("#d4be98"));
        assert_eq!(vars.get("danger").map(String::as_str), Some("#ea6962"));
        assert!(!vars.contains_key("wallpaper"));
    }

    #[test]
    fn material_templates_keep_the_surface_and_outline_distinct() {
        let raw = r##"{"surface":"#111111","on_surface":"#eeeeee","primaryContainer":"#302224",
            "outline":"#868686","primary":{"dark":{"hex":"#ff8888"},"light":"#781111"}}"##;
        let palette = decode(raw, true).unwrap();
        assert_eq!(palette.vars["surface"], "#868686");
        assert_eq!(palette.vars["bg"], "#111111");
        assert_eq!(palette.vars["accent"], "#ff8888");
        assert_eq!(palette.roles["primaryContainer"], "#302224");
        assert_eq!(palette.roles["onSurface"], "#eeeeee");
        assert_eq!(decode(raw, false).unwrap().vars["accent"], "#781111");
        let flat = decode(r##"{"bg":"#111","surface":"#eee"}"##, false).unwrap();
        assert!(flat.roles.is_empty());
        assert_eq!(flat.vars["surface"], "#eee");
    }

    #[test]
    fn generator_outputs() {
        // matugen 4.2.0 color hex "#7961b9" --json hex and pywal16 wal -i wallpaper.png.
        let raw = include_str!("../tests/fixtures/matugen.json");
        let light = decode(raw, false).unwrap();
        let dark = decode(raw, true).unwrap();
        assert_eq!(light.roles["primary"], "#65558f");
        assert_eq!(light.vars["bg"], "#fdf7ff");
        assert_eq!(dark.roles["surfaceContainerHigh"], "#2b292f");
        assert_eq!(dark.vars["accent"], "#cfbdfe");
        let wal = decode(include_str!("../tests/fixtures/pywal.json"), true).unwrap();
        assert_eq!(wal.vars["bg"], "#2c662c");
        assert_eq!(wal.vars["accent"], "#2C2A48");
        assert!(wal.roles.is_empty());
    }

    #[test]
    fn schemes_can_also_be_keyed_by_mode() {
        let raw = r##"{"colors":{"dark":{"primary":"#deafbe"},"light":{"primary":"#234567"}}}"##;
        assert_eq!(decode(raw, false).unwrap().vars["accent"], "#234567");
        assert_eq!(decode(raw, true).unwrap().vars["accent"], "#deafbe");
    }

    #[test]
    fn invalid_or_unknown_colours_are_not_a_palette() {
        let empty = decode(r##"{"primary":"#zzzzzz","other":"#ababab"}"##, true).unwrap();
        assert!(empty.vars.is_empty() && empty.roles.is_empty());
        assert!(decode("{", true).is_err());
    }

    #[test]
    fn dark_only_palettes_fall_back_when_decoded_as_light() {
        let raw = r##"{"colors":{"dark":{"primary":"#deafbe","surface":"#121212"}}}"##;
        let palette = decode(raw, false).unwrap();
        assert_eq!(palette.vars["accent"], "#deafbe");
        assert_eq!(palette.roles["primary"], "#deafbe");
    }

    #[test]
    fn read_rejects_directories_and_oversized_files() {
        let dir =
            std::env::temp_dir().join(format!("kopuz-live-theme-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        assert!(read(&dir).is_none(), "directories must not be read");

        let big = dir.join("big.json");
        let payload = vec![b' '; (MAX_PALETTE_BYTES + 16) as usize];
        std::fs::write(&big, payload).unwrap();
        assert!(read(&big).is_none(), "oversized files must be rejected");

        let ok = dir.join("ok.json");
        std::fs::write(&ok, r##"{"bg":"#101010"}"##).unwrap();
        assert_eq!(read(&ok).as_deref(), Some(r##"{"bg":"#101010"}"##));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_configured_path_wins_over_the_defaults() {
        assert_eq!(
            resolve_path("/tmp/palette.json"),
            PathBuf::from("/tmp/palette.json")
        );
    }
}
