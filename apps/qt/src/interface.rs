//! Local presentation policy for this Qt client, independent of the connected daemon.
//! An allowlist keeps transient state, library data and credentials out of exports.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use Kind::*;

#[derive(Clone, Copy)]
enum Kind {
    Flag,
    Text,
    Color,
    Image,
    Zoom,
    Number(i64, i64),
    PanelWidth(i64, i64, i64),
    Choice(&'static str),
    List(&'static str),
}

const DESTINATIONS: &str = "home library discover search radio stats downloads playlists favorites";
const HOME: &str = "dial hero mix jump listen added releases genre artists lists recent";
const FEED: &str = "dial hero mix catalog lists jump added genre artists recent";
const SIDES: Kind = Choice("left right");
const SIZES: Kind = Choice("small medium large");

// File name, UiPrefs key, accepted values. This also drives the copyable TOML reference.
const OPTIONS: &[(&str, &str, Kind)] = &[
    ("appearance.style", "customStyle", Text),
    (
        "appearance.mode",
        "appearance",
        Choice("style system light dark"),
    ),
    (
        "appearance.theme_source",
        "themeSource",
        Choice("style desktop palette cover gradient live"),
    ),
    ("appearance.accent", "accent", Choice("auto on sheet off")),
    ("appearance.accent_color", "accentColor", Color),
    ("appearance.ambient", "ambient", Choice("off glow full")),
    ("appearance.font", "font", Text),
    ("appearance.scale", "scale", Number(80, 140)),
    ("appearance.motion", "motion", Choice("full reduced off")),
    ("appearance.snow", "snow", Flag),
    ("appearance.corner_radius", "cornerRadius", Number(-1, 36)),
    ("appearance.spacing", "spacingUnit", Number(0, 12)),
    (
        "appearance.page_width",
        "pageWidth",
        Choice("standard wide full"),
    ),
    ("navigation.position", "navPosition", Choice("top left")),
    ("navigation.controls_up_top", "controlsUpTop", Flag),
    (
        "navigation.scroll_sensitivity",
        "scrollSensitivity",
        Number(20, 300),
    ),
    ("navigation.start", "start", Choice(DESTINATIONS)),
    ("navigation.order", "navOrder", List(DESTINATIONS)),
    ("navigation.hidden", "hiddenNav", List(DESTINATIONS)),
    ("sidebar.expanded", "railExpanded", Flag),
    ("sidebar.side", "panelSide", SIDES),
    ("sidebar.width", "panelWidth", PanelWidth(150, 420, 72)),
    ("sidebar.always_visible", "panelAlwaysVisible", Flag),
    ("sidebar.pins", "pins", Flag),
    ("sidebar.playlists", "playlists", Flag),
    ("sidebar.covers", "playlistCovers", Flag),
    ("home.order", "homeOrder", List(HOME)),
    ("home.hidden", "hiddenHome", List(HOME)),
    ("home.catalog_order", "feedOrder", List(FEED)),
    ("home.catalog_hidden", "hiddenFeed", List(FEED)),
    ("home.hero_height", "homeHeroHeight", Number(220, 800)),
    ("home.hero_image", "heroImage", Image),
    ("home.dial_rows", "dialRows", Number(1, 4)),
    ("home.listen_layout", "listenLayout", Choice("cards list")),
    (
        "library.density",
        "density",
        Choice("system compact comfortable"),
    ),
    ("library.view", "view", Choice("grid table")),
    ("library.tile_size", "tileSize", SIZES),
    ("library.similar_artists", "similarArtists", Flag),
    ("player.size", "playerSize", Choice("small normal large")),
    ("player.cover_size", "playerCover", SIZES),
    ("player.shuffle", "shuffle", Flag),
    ("player.repeat", "repeat", Flag),
    ("player.volume", "volume", Flag),
    ("player.disable_volume_wheel", "wheelVolumeOff", Flag),
    ("player.queue", "queue", Flag),
    ("player.lyrics", "lyrics", Flag),
    ("player.favorite", "favorite", Flag),
    ("player.quality", "quality", Flag),
    ("player.mini_frameless", "miniFrameless", Flag),
    ("player.mini_hides_main", "miniHidesMain", Flag),
    ("player.tray_lyrics", "trayLyrics", Flag),
    ("now_playing.zoom", "playerZoom", Zoom),
    ("now_playing.side", "sheetSide", SIDES),
    ("now_playing.tab", "sheetTab", Choice("queue lyrics panels")),
    (
        "now_playing.cover_size",
        "heroSize",
        Choice("auto small medium large xl"),
    ),
    (
        "now_playing.backdrop",
        "backdrop",
        Choice("artwork palette solid"),
    ),
    ("now_playing.queue_side", "queueSide", SIDES),
    (
        "now_playing.queue_style",
        "queueStyle",
        Choice("classic sections"),
    ),
    ("now_playing.queue_width", "queueWidth", Number(280, 600)),
    ("now_playing.lyrics_width", "lyricsWidth", Number(280, 600)),
    ("now_playing.lyrics_size", "lyricsSize", Number(80, 300)),
    (
        "visualizer.style",
        "visualizer",
        Choice("off bars wave mirror radial"),
    ),
    (
        "visualizer.place",
        "visualizerPlace",
        Choice("now_playing bar both"),
    ),
    (
        "visualizer.intensity",
        "visualizerIntensity",
        Number(20, 100),
    ),
    ("notifications.errors", "errors", Flag),
    (
        "notifications.track",
        "trackToast",
        Choice("off app desktop"),
    ),
    ("palette.history", "history", Flag),
    ("palette.recents", "recents", Number(1, 20)),
    ("palette.current_track_first", "currentTrackFirst", Flag),
    ("hyprland.rounding", "hyprRounding", Flag),
    ("hyprland.accent", "hyprAccent", Flag),
    ("hyprland.lyrics", "hyprLyrics", Flag),
    (
        "hyprland.lyrics_edge",
        "hyprLyricsEdge",
        Choice("top bottom"),
    ),
    ("hyprland.shortcuts", "hyprShortcuts", Flag),
    ("hyprland.export_colors", "hyprExport", Flag),
];

impl Kind {
    fn accepts(self, v: &Value) -> bool {
        match self {
            Flag => v.is_boolean(),
            Text => v.is_string(),
            Color => v.as_str().is_some_and(|s| {
                s.is_empty()
                    || (s.len() == 7
                        && s.starts_with('#')
                        && s[1..].bytes().all(|c| c.is_ascii_hexdigit()))
            }),
            Image => v
                .as_str()
                .is_some_and(|s| s.is_empty() || Path::new(s).is_absolute()),
            Zoom => v.as_f64().is_some_and(|n| (0.7..=1.8).contains(&n)),
            Number(min, max) => v.as_i64().is_some_and(|n| (min..=max).contains(&n)),
            PanelWidth(min, max, rail) => v
                .as_i64()
                .is_some_and(|n| n == rail || (min..=max).contains(&n)),
            Choice(names) => names.split_whitespace().any(|name| v == name),
            List(names) => v.as_array().is_some_and(|items| {
                items.len() <= names.split_whitespace().count()
                    && items
                        .iter()
                        .enumerate()
                        .all(|(i, item)| Choice(names).accepts(item) && !items[..i].contains(item))
            }),
        }
    }

    fn hint(self) -> String {
        match self {
            Flag => "true | false".into(),
            Text => "string".into(),
            Color => "#RRGGBB".into(),
            Image => "absolute path".into(),
            Zoom => "0.7..1.8".into(),
            Number(min, max) => format!("{min}..{max}"),
            PanelWidth(min, max, rail) => format!("{rail} | {min}..{max}"),
            Choice(names) => names.replace(' ', " | "),
            List(names) => format!("[{names}]"),
        }
    }
}

#[derive(Default, Clone)]
struct StyleLayer {
    name: Option<String>,
    base: Option<String>,
    defaults: Map<String, Value>,
    values: Map<String, Value>,
}

#[derive(Default)]
struct Layer {
    defaults: Map<String, Value>,
    values: Map<String, Value>,
    style_overrides: BTreeMap<String, StyleLayer>,
    styles: BTreeMap<String, StyleLayer>,
}

fn builtin_style_key(id: &str) -> Option<&'static str> {
    match id.to_ascii_lowercase().as_str() {
        "kopuz" | "normal" => Some("kopuz"),
        "vaxry" => Some("vaxry"),
        "material" | "material3" => Some("material"),
        _ => None,
    }
}

fn valid_style_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn parse(text: &str) -> Result<Layer, String> {
    let mut table = text
        .parse::<toml::Table>()
        .map_err(|error| error.to_string())?;
    let mut layer = Layer::default();
    if let Some(defaults) = table.remove("defaults") {
        read_groups(
            defaults.as_table().ok_or("expected [defaults]")?,
            &mut layer.defaults,
            true,
        )?;
    }
    if let Some(styles) = table.remove("styles") {
        let styles = styles.as_table().ok_or("expected [styles]")?;
        for (id, entry) in styles {
            if !valid_style_id(id) {
                return Err(format!("invalid style id '{id}'"));
            }
            let mut entries = entry
                .as_table()
                .ok_or_else(|| format!("expected [styles.{id}]"))?
                .clone();
            let mut style = StyleLayer::default();
            let builtin = builtin_style_key(id);
            if let Some(name) = entries.remove("name") {
                if builtin.is_some() {
                    return Err(format!("built-in style '{id}' cannot set name"));
                }
                let text = name
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| format!("styles.{id}.name expects a non-empty string"))?;
                style.name = Some(text.trim().to_owned());
            }
            if let Some(base) = entries.remove("base") {
                if builtin.is_some() {
                    return Err(format!("built-in style '{id}' cannot set base"));
                }
                let text = base
                    .as_str()
                    .and_then(builtin_style_key)
                    .ok_or_else(|| format!("styles.{id}.base expects kopuz | vaxry | material"))?;
                style.base = Some(text.to_owned());
            }
            if let Some(defaults) = entries.remove("defaults") {
                read_groups(
                    defaults
                        .as_table()
                        .ok_or_else(|| format!("expected [styles.{id}.defaults]"))?,
                    &mut style.defaults,
                    false,
                )?;
            }
            read_groups(&entries, &mut style.values, false)?;
            if let Some(key) = builtin {
                let target = layer.style_overrides.entry(key.to_owned()).or_default();
                target.defaults.extend(style.defaults);
                target.values.extend(style.values);
            } else {
                layer.styles.insert(id.clone(), style);
            }
        }
    }
    read_groups(&table, &mut layer.values, true)?;
    Ok(layer)
}

fn read_groups(
    groups: &toml::Table,
    settings: &mut Map<String, Value>,
    allow_style_select: bool,
) -> Result<(), String> {
    for (group, entries) in groups {
        let entries = entries
            .as_table()
            .ok_or_else(|| format!("expected [{group}]"))?;
        if group == "shortcuts" {
            for (id, keys) in entries {
                if !id.contains('.')
                    || !keys.as_array().is_some_and(|items| {
                        items
                            .iter()
                            .all(|k| k.as_str().is_some_and(|s| !s.trim().is_empty()))
                    })
                {
                    return Err(format!(
                        "shortcuts.{id} expects a quoted command ID and an array of keys"
                    ));
                }
            }
            settings.insert(group.clone(), json!(entries));
            continue;
        }
        if !OPTIONS.iter().any(|(path, _, _)| {
            path.split_once('.')
                .is_some_and(|(section, _)| section == group)
        }) {
            return Err(format!("unknown section [{group}]"));
        }
        for (name, value) in entries {
            let path = format!("{group}.{name}");
            if !allow_style_select && path == "appearance.style" {
                return Err("appearance.style cannot be nested inside [styles.*]".into());
            }
            let Some((_, key, kind)) = OPTIONS.iter().find(|(option, _, _)| *option == path) else {
                return Err(format!("unknown option {path}"));
            };
            let value = json!(value);
            if !kind.accepts(&value) {
                return Err(format!("{path} expects {}", kind.hint()));
            }
            settings.insert((*key).to_owned(), value);
        }
    }
    Ok(())
}

pub fn export(current: &Value, defaults: &Value) -> String {
    let mut output = String::new();
    let mut section = "";
    for &(path, key, kind) in OPTIONS {
        let Some((group, name)) = path.split_once('.') else {
            continue;
        };
        let value = &current[key];
        if !kind.accepts(value) {
            continue;
        }
        if group != section {
            section = group;
            let _ = writeln!(output, "\n[{group}]");
        }
        let prefix = if value == &defaults[key] { "# " } else { "" };
        if let Ok(value) = toml::Value::try_from(value) {
            let _ = writeln!(output, "{prefix}{name} = {value}  # {}", kind.hint());
        }
    }
    if let Some(keys) = current["shortcuts"]
        .as_object()
        .filter(|map| !map.is_empty())
        && let Ok(text) = toml::to_string(keys)
    {
        let _ = write!(output, "\n[shortcuts]\n{text}");
    }
    output
}

pub fn path() -> Option<PathBuf> {
    std::env::var_os("KOPUZ_QT_CONFIG_PATH")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| config::flavor::project_dirs().map(|dirs| dirs.config_dir().join("qt.toml")))
}

#[derive(Default)]
pub struct Files {
    good: BTreeMap<PathBuf, Layer>,
    previous: Option<Input>,
    last_stamp: Option<Stamp>,
    last_read: Option<Instant>,
}

#[derive(PartialEq)]
struct MetaStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
}

#[derive(PartialEq)]
struct FileStamp {
    path: PathBuf,
    link_target: Option<PathBuf>,
    meta: Option<MetaStamp>,
}

#[derive(PartialEq)]
struct Stamp {
    files: Vec<FileStamp>,
    dir_error: Option<io::ErrorKind>,
}

#[derive(PartialEq)]
struct Input {
    files: Vec<(PathBuf, Result<String, String>)>,
    error: Option<String>,
}

fn file_stamp(file: &Path) -> FileStamp {
    let link_target = std::fs::read_link(file).ok();
    let meta = std::fs::metadata(file).ok().map(|info| {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        MetaStamp {
            len: info.len(),
            modified: info.modified().ok(),
            #[cfg(unix)]
            dev: info.dev(),
            #[cfg(unix)]
            ino: info.ino(),
            #[cfg(unix)]
            ctime: info.ctime(),
            #[cfg(unix)]
            ctime_nsec: info.ctime_nsec(),
        }
    });
    FileStamp {
        path: file.to_owned(),
        link_target,
        meta,
    }
}

fn collect_stamp(path: &Path) -> (Vec<PathBuf>, Option<String>, Stamp) {
    let dir = config::store::dropin_dir_for(path);
    let mut paths = vec![path.to_owned()];
    let mut error = None;
    let mut dir_error = None;
    match std::fs::read_dir(&dir) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) if entry.path().extension().is_some_and(|ext| ext == "toml") => {
                        paths.push(entry.path())
                    }
                    Ok(_) => {}
                    Err(e) => {
                        dir_error = Some(e.kind());
                        error = Some(format!("{}: {e}", dir.display()));
                    }
                }
            }
            paths[1..].sort();
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            dir_error = Some(e.kind());
            error = Some(format!("{}: {e}", dir.display()));
        }
    }
    let files = paths.iter().map(|file| file_stamp(file)).collect();
    (paths, error, Stamp { files, dir_error })
}

fn read(path: &Path, paths: Vec<PathBuf>, error: Option<String>) -> Input {
    let files = paths
        .into_iter()
        .map(|file| {
            let text = match std::fs::read_to_string(&file) {
                Ok(text) => Ok(text),
                Err(e)
                    if e.kind() == io::ErrorKind::NotFound
                        && file == path
                        && !file.is_symlink() =>
                {
                    Ok(String::new())
                }
                Err(e) => Err(e.to_string()),
            };
            (file, text)
        })
        .collect();
    Input { files, error }
}

impl Files {
    pub fn refresh(&mut self, path: &Path) -> Option<String> {
        let (paths, error, stamp) = collect_stamp(path);
        if self.last_stamp.as_ref() == Some(&stamp)
            && self
                .last_read
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(1))
        {
            return None;
        }
        let input = read(path, paths, error);
        self.last_stamp = Some(stamp);
        self.last_read = Some(Instant::now());
        if self.previous.as_ref() == Some(&input) {
            return None;
        }
        let mut errors = Vec::new();
        if let Some(error) = &input.error {
            errors.push(error.clone());
        } else {
            self.good
                .retain(|p, _| input.files.iter().any(|(file, _)| file == p));
        }
        for (file, text) in &input.files {
            match text.as_deref().map_err(Clone::clone).and_then(parse) {
                Ok(layer) => {
                    self.good.insert(file.clone(), layer);
                }
                Err(error) => errors.push(format!("{}: {error}", file.display())),
            }
        }
        self.previous = Some(input);
        let mut defaults = Map::new();
        let mut values = Map::new();
        let mut locks = Map::new();
        #[derive(Default)]
        struct MergedStyle {
            name: Option<String>,
            base: Option<String>,
            defaults: Map<String, Value>,
            values: Map<String, Value>,
            locks: Map<String, Value>,
        }
        let mut merged_overrides: BTreeMap<String, MergedStyle> = BTreeMap::new();
        let mut merged_styles: BTreeMap<String, MergedStyle> = BTreeMap::new();
        let main = self.good.get_key_value(path);
        for (file, layer) in main
            .into_iter()
            .chain(self.good.iter().filter(|(p, _)| *p != path))
        {
            defaults.extend(layer.defaults.clone());
            values.extend(layer.values.clone());
            for key in layer.values.keys() {
                locks.insert(key.clone(), json!(file));
            }
            for (id, style) in &layer.style_overrides {
                let target = merged_overrides.entry(id.clone()).or_default();
                target.defaults.extend(style.defaults.clone());
                target.values.extend(style.values.clone());
                for key in style.values.keys() {
                    target.locks.insert(key.clone(), json!(file));
                }
            }
            for (id, style) in &layer.styles {
                let target = merged_styles.entry(id.clone()).or_default();
                if let Some(name) = &style.name {
                    target.name = Some(name.clone());
                }
                if let Some(base) = &style.base {
                    target.base = Some(base.clone());
                }
                target.defaults.extend(style.defaults.clone());
                target.values.extend(style.values.clone());
                for key in style.values.keys() {
                    target.locks.insert(key.clone(), json!(file));
                }
            }
        }
        let style_overrides: Map<String, Value> = merged_overrides
            .into_iter()
            .map(|(id, style)| {
                (
                    id,
                    json!({
                        "defaults": style.defaults,
                        "values": style.values,
                        "locks": style.locks,
                    }),
                )
            })
            .collect();
        let styles: Map<String, Value> = merged_styles
            .into_iter()
            .map(|(id, style)| {
                let name = style.name.unwrap_or_else(|| id.clone());
                let base = style.base.unwrap_or_else(|| "kopuz".into());
                (
                    id.clone(),
                    json!({
                        "id": id,
                        "name": name,
                        "base": base,
                        "defaults": style.defaults,
                        "values": style.values,
                        "locks": style.locks,
                    }),
                )
            })
            .collect();
        for error in &errors {
            tracing::warn!(%error, "could not load Qt configuration");
        }
        Some(json!({"path": path, "defaults": defaults, "values": values, "locks": locks, "styleOverrides": style_overrides, "styles": styles, "error": errors.join("\n")}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn snapshot(files: &mut Files, path: &Path) -> Value {
        serde_json::from_str(&files.refresh(path).unwrap()).unwrap()
    }

    #[test]
    fn sample_and_all_options_round_trip() {
        let sample = parse(include_str!("../examples/qt.toml")).unwrap();
        assert_eq!(sample.values["panelWidth"], 300);
        assert_eq!(sample.defaults["quality"], true);
        let mut current = Map::new();
        for &(name, key, kind) in OPTIONS {
            let value = match kind {
                Flag => json!(true),
                Text => json!("A \"quoted\" font"),
                Image => json!(""),
                Color => json!("#33aaff"),
                Number(_, max) | PanelWidth(_, max, _) => json!(max),
                Zoom => json!(1.25),
                Choice(options) => json!(options.split_whitespace().next().unwrap()),
                List(options) => json!(options.split_whitespace().collect::<Vec<_>>()),
            };
            assert!(current.insert(key.into(), value).is_none(), "{name}");
            assert!(
                include_str!("../qml/UiPrefs.qml").contains(&format!("{key}:")),
                "{key}"
            );
        }
        current.insert(
            "shortcuts".into(),
            json!({"view.lyrics":["Shift+L"], "player.next":[]}),
        );
        let exported = export(&Value::Object(current.clone()), &Value::Null);
        let parsed = parse(&exported).unwrap();
        assert_eq!(parsed.values, current);
        let rail = parse("sidebar.width = 72").unwrap();
        assert_eq!(rail.values["panelWidth"], 72);
        let rail_toml = export(&json!({"panelWidth": 72}), &Value::Null);
        assert_eq!(parse(&rail_toml).unwrap().values["panelWidth"], 72);
    }

    #[test]
    fn exported_defaults_are_comments_and_session_data_stays_private() {
        let text = export(
            &json!({"quality": true, "scale": 100, "recentActions": ["private"], "libraryView":{"filters":"private"}}),
            &json!({"scale": 100}),
        );
        assert!(text.contains("# scale = 100"));
        assert!(!text.contains("private"));
        assert_eq!(parse(&text).unwrap().values.len(), 1);
    }

    #[test]
    fn rejects_unknown_names_wrong_types_ranges_and_duplicate_sections() {
        for text in [
            "appearance.motoin = 'off'",
            "appearance.scale = 900",
            "appearance.accent_color = 'red'",
            "sidebar.playlists = 1",
            "home.order = ['dial', 'dial']",
            "navigation.start = 'missing'",
            "home.hero_image = 'https://example.com/image'",
            "home.dial_rows = 0",
            "shortcuts.player.next = ['Ctrl+N']",
            "navigation.hidden = ['lyrics']",
            "[styles.material]\nname = 'Clash'",
            "[styles.kopuz]\nbase = 'material'",
            "[styles.studio]\nbase = 'unknown'",
            "[styles.studio]\nname = '   '",
            "[styles.studio.appearance]\nstyle = 'other'",
            "[styles.'bad id']\nname = 'Bad'",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn builtin_style_overrides_and_discrete_custom_styles_layer_across_dropins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qt.toml");
        let dropins = dir.path().join("qt.d");
        fs::create_dir(&dropins).unwrap();
        fs::write(
            &path,
            r##"
[defaults.appearance]
style = "studio"

[styles.normal.appearance]
corner_radius = 6

[styles.vaxry.player]
quality = true

[styles.material3.sidebar]
expanded = true

[styles.material.defaults.appearance]
ambient = "glow"

[styles.studio]
name = "Studio"
base = "material"

[styles.studio.sidebar]
width = 280
covers = true

[styles.studio.defaults.appearance]
accent_color = "#e68a5c"
"##,
        )
        .unwrap();
        let dropin = dropins.join("10-studio.toml");
        fs::write(
            &dropin,
            r#"
[styles.kopuz.appearance]
corner_radius = 8

[styles.studio.sidebar]
width = 304

[styles.minimal]
name = "Minimal"
base = "normal"

[styles.minimal.appearance]
corner_radius = 4
"#,
        )
        .unwrap();
        let mut files = Files::default();
        let loaded = snapshot(&mut files, &path);
        assert_eq!(loaded["error"], "");
        assert_eq!(loaded["defaults"]["customStyle"], "studio");
        assert_eq!(
            loaded["styleOverrides"]["kopuz"]["values"]["cornerRadius"],
            8
        );
        assert_eq!(
            loaded["styleOverrides"]["kopuz"]["locks"]["cornerRadius"],
            json!(dropin)
        );
        assert_eq!(loaded["styleOverrides"]["vaxry"]["values"]["quality"], true);
        assert_eq!(
            loaded["styleOverrides"]["material"]["values"]["railExpanded"],
            true
        );
        assert_eq!(
            loaded["styleOverrides"]["material"]["defaults"]["ambient"],
            "glow"
        );
        assert!(loaded["styles"].get("kopuz").is_none());
        assert!(loaded["styles"].get("material").is_none());
        assert_eq!(loaded["styles"]["studio"]["name"], "Studio");
        assert_eq!(loaded["styles"]["studio"]["base"], "material");
        assert_eq!(loaded["styles"]["studio"]["values"]["panelWidth"], 304);
        assert_eq!(loaded["styles"]["studio"]["values"]["playlistCovers"], true);
        assert_eq!(
            loaded["styles"]["studio"]["defaults"]["accentColor"],
            "#e68a5c"
        );
        assert_eq!(
            loaded["styles"]["studio"]["locks"]["panelWidth"],
            json!(dropin)
        );
        assert_eq!(
            loaded["styles"]["studio"]["locks"]["playlistCovers"],
            json!(path)
        );
        assert_eq!(loaded["styles"]["minimal"]["name"], "Minimal");
        assert_eq!(loaded["styles"]["minimal"]["base"], "kopuz");
        assert_eq!(loaded["styles"]["minimal"]["values"]["cornerRadius"], 4);
    }

    #[test]
    fn layered_files_reload_recover_and_release_independent_locks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quiet.toml");
        let dropins = dir.path().join("quiet.d");
        let mut files = Files::default();
        assert_eq!(snapshot(&mut files, &path)["values"], json!({}));
        fs::write(&path, "sidebar.width = 225\ndefaults.player.quality = true").unwrap();
        fs::create_dir(&dropins).unwrap();
        let first = dropins.join("10-base.toml");
        let second = dropins.join("50-extra.toml");
        fs::write(&second, "sidebar.width = 320").unwrap();
        fs::write(&first, "sidebar.width = 270\nsidebar.covers = true").unwrap();
        let loaded = snapshot(&mut files, &path);
        assert_eq!(loaded["defaults"], json!({"quality":true}));
        assert_eq!(
            loaded["values"],
            json!({"panelWidth":320, "playlistCovers":true})
        );
        assert_eq!(
            loaded["locks"],
            json!({"panelWidth":second,"playlistCovers":first})
        );
        assert!(files.refresh(&path).is_none());
        for malformed in ["sidebar.width = ", "sidebar.width = 12"] {
            fs::write(&second, malformed).unwrap();
            let bad = snapshot(&mut files, &path);
            assert!(bad["error"].as_str().unwrap().contains("50-extra.toml"));
            assert_eq!(bad["values"], loaded["values"]);
        }
        fs::write(&second, "sidebar.width = 365").unwrap();
        let repaired = snapshot(&mut files, &path);
        assert_eq!(repaired["values"]["panelWidth"], 365);
        assert_eq!(repaired["error"], "");
        fs::remove_file(second).unwrap();
        assert_eq!(
            snapshot(&mut files, &path)["locks"]["panelWidth"],
            json!(first)
        );
        fs::remove_file(first).unwrap();
        assert_eq!(
            snapshot(&mut files, &path)["values"],
            json!({"panelWidth":225})
        );
        fs::remove_file(&path).unwrap();
        assert_eq!(snapshot(&mut files, &path)["locks"], json!({}));
    }

    #[cfg(unix)]
    #[test]
    fn replacing_a_managed_link_reloads_without_modifying_either_target() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qt.toml");
        let mut files = Files::default();
        for width in [260, 310] {
            let target = dir.path().join(width.to_string());
            let text = format!("sidebar.width = {width}");
            fs::write(&target, &text).unwrap();
            let link = dir.path().join("new-link");
            symlink(&target, &link).unwrap();
            fs::rename(link, &path).unwrap();
            let current = snapshot(&mut files, &path);
            assert_eq!(current["values"]["panelWidth"], width);
            assert_eq!(current["locks"]["panelWidth"], json!(path));
            assert_eq!(fs::read_to_string(target).unwrap(), text);
        }
    }
}
