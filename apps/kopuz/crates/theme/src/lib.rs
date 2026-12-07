//! Kopuz themes over GPUI Component's: the 13 palette tokens a Kopuz theme defines, projected onto the component theme's roles.

mod accent;
mod contrast;
mod live;
mod m3;
pub mod mobile;
mod palettes;
mod system;

use std::collections::HashMap;
use std::rc::Rc;

use config::Ui;
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeConfig, ThemeMode};
use gpui_kit::{App, Window};

pub use accent::{
    ACCENT_TWEEN, CHROMA_FLOOR, Resolved, Surface, Worn, accent_for, accent_from, ambient, ground,
    resolve, rewear, settled_accent, swatches, wash_for, wear, worn,
};
pub use contrast::{AA, AA_LARGE, contrast, luminance, over, readable, readable_at, readable_on};
pub use live::{LIVE, live_colors};
pub use m3::{
    ANDROID_ROLE_COUNT, AndroidPalette, DISABLED_CONTAINER, DISABLED_CONTENT, M3Colors,
    STATE_DRAGGED, STATE_FOCUS, STATE_HOVER, STATE_PRESSED, android_palette, m3,
    set_android_palette, system_contrast, to_argb_u32,
};
pub use palettes::{BUILT_IN, palette};
pub use system::{SYSTEM, palette_from_seed, system_colors, system_colors_with_contrast};

/// The theme id for the default palette under a gradient cast by the playing cover.
pub const ALBUM_ART: &str = "album-art";

/// Whether `name` builds its palette dynamically from the playing cover art.
pub fn is_dynamic(name: &str) -> bool {
    name == SYSTEM || name == ALBUM_ART
}

/// A built-in Kopuz theme: the same thirteen colors the themes and the editor use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub name: &'static str,
    pub dark: bool,
    pub bg: &'static str,
    pub raised: &'static str,
    pub surface: &'static str,
    pub text: &'static str,
    pub text_muted: &'static str,
    pub accent: &'static str,
    pub accent_soft: &'static str,
    pub accent_alt: &'static str,
    pub accent_deep: &'static str,
    pub highlight: &'static str,
    pub highlight_dark: &'static str,
    pub progress: &'static str,
    pub danger: &'static str,
}

/// The same thirteen colors, owned, so a user's custom theme can carry them too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colors {
    pub dark: bool,
    pub bg: String,
    pub raised: String,
    pub surface: String,
    pub text: String,
    pub text_muted: String,
    pub accent: String,
    pub accent_soft: String,
    pub accent_alt: String,
    pub accent_deep: String,
    pub highlight: String,
    pub highlight_dark: String,
    pub progress: String,
    pub danger: String,
}

impl From<&Palette> for Colors {
    fn from(palette: &Palette) -> Self {
        Self {
            dark: palette.dark,
            bg: palette.bg.into(),
            raised: palette.raised.into(),
            surface: palette.surface.into(),
            text: palette.text.into(),
            text_muted: palette.text_muted.into(),
            accent: palette.accent.into(),
            accent_soft: palette.accent_soft.into(),
            accent_alt: palette.accent_alt.into(),
            accent_deep: palette.accent_deep.into(),
            highlight: palette.highlight.into(),
            highlight_dark: palette.highlight_dark.into(),
            progress: palette.progress.into(),
            danger: palette.danger.into(),
        }
    }
}

impl Colors {
    /// The editor's variable names, as `Ui::custom_themes` stores them.
    pub fn from_vars(vars: &HashMap<String, String>) -> Option<Self> {
        let get = |key: &str| vars.get(key).cloned();
        let bg = get("bg")?;
        Some(Self {
            dark: is_dark(&bg),
            bg,
            raised: get("raised")?,
            surface: get("surface")?,
            text: get("text")?,
            text_muted: get("text-muted")?,
            accent: get("accent")?,
            accent_soft: get("accent-soft")?,
            accent_alt: get("accent-alt")?,
            accent_deep: get("accent-deep")?,
            highlight: get("highlight")?,
            highlight_dark: get("highlight-dark")?,
            progress: get("progress")?,
            danger: get("danger")?,
        })
    }

    /// The thirteen editor keys matching `from_vars`.
    pub fn to_vars(&self) -> HashMap<String, String> {
        HashMap::from([
            ("bg".into(), self.bg.clone()),
            ("raised".into(), self.raised.clone()),
            ("surface".into(), self.surface.clone()),
            ("text".into(), self.text.clone()),
            ("text-muted".into(), self.text_muted.clone()),
            ("accent".into(), self.accent.clone()),
            ("accent-soft".into(), self.accent_soft.clone()),
            ("accent-alt".into(), self.accent_alt.clone()),
            ("accent-deep".into(), self.accent_deep.clone()),
            ("highlight".into(), self.highlight.clone()),
            ("highlight-dark".into(), self.highlight_dark.clone()),
            ("progress".into(), self.progress.clone()),
            ("danger".into(), self.danger.clone()),
        ])
    }
}

/// Set while the theme editor is previewing unsaved colours over the window.
#[derive(Default)]
struct PreviewOverride(bool);

impl gpui_kit::Global for PreviewOverride {}

pub fn is_previewing(cx: &App) -> bool {
    cx.try_global::<PreviewOverride>()
        .is_some_and(|flag| flag.0)
}

/// Preview editor variables live across the window without saving them to config.
pub fn begin_preview(vars: &HashMap<String, String>, window: Option<&mut Window>, cx: &mut App) {
    live::stop(cx);
    cx.default_global::<PreviewOverride>().0 = true;
    let colors = live_colors(vars);
    let has_window = window.is_some();
    apply("preview", &colors, window, cx);
    if !has_window {
        cx.refresh_windows();
    }
}

/// Drop any active editor preview and restore the configured theme.
pub fn end_preview(config: &Ui, window: Option<&mut Window>, cx: &mut App) {
    if !is_previewing(cx) {
        return;
    }
    cx.default_global::<PreviewOverride>().0 = false;
    let has_window = window.is_some();
    apply_config(config, window, cx);
    if !has_window {
        cx.refresh_windows();
    }
}

struct Active {
    colors: Colors,
    dim_text: gpui_kit::Hsla,
    muted_text: gpui_kit::Hsla,
    text: Option<gpui_kit::Hsla>,
    // The grounds every faded ink is clamped on: the page, a card's wash over it, and a raised panel.
    grounds: [gpui_kit::Hsla; 3],
    // Where an ease is headed; the showing colors once it lands.
    settled: Colors,
}

impl gpui_kit::Global for Active {}

/// The palette now showing, for the tokens the component theme has no role for.
pub fn colors(cx: &App) -> Colors {
    cx.try_global::<Active>()
        .map(|active| active.colors.clone())
        .unwrap_or_else(|| palette("default").expect("default theme").into())
}

/// The palette the theme is easing to, or the one showing when it is still.
pub fn settled(cx: &App) -> Colors {
    cx.try_global::<Active>()
        .map(|active| active.settled.clone())
        .unwrap_or_else(|| colors(cx))
}

/// `text-slate-500`, the dimmest body text: `surface` is a panel colour too, so as text it is clamped to AA.
pub fn dim_text(cx: &App) -> gpui_kit::Hsla {
    match cx.try_global::<Active>() {
        Some(active) => active.dim_text,
        None => dim_text_of(&colors(cx)),
    }
}

fn dim_text_of(colors: &Colors) -> gpui_kit::Hsla {
    let background = parse(&colors.bg).unwrap_or_else(|| gpui_kit::hsla(0., 0., 0., 1.));
    let raised = parse(&colors.raised).unwrap_or(background);
    let surface = parse(&colors.surface)
        .or_else(|| parse(&colors.text_muted))
        .unwrap_or(background);
    // A card is `raised`, the page is `bg`: clamping against each in turn clears whichever is harder.
    contrast::readable_on(contrast::readable_on(surface, background), raised)
}

/// `text-slate-400`: `text_muted` clamped to AA on the page and then on a raised panel.
pub fn muted_text(cx: &App) -> gpui_kit::Hsla {
    match cx.try_global::<Active>() {
        Some(active) => active.muted_text,
        None => muted_text_of(&colors(cx)),
    }
}

/// The text colour at `alpha`, flattened onto the page and clamped to AA on every ground it sits on.
pub fn faded_text(alpha: f32, cx: &App) -> gpui_kit::Hsla {
    let (text, grounds) = match cx.try_global::<Active>() {
        Some(active) => (active.text, active.grounds),
        None => {
            let colors = colors(cx);
            (parse(&colors.text), grounds_of(&colors))
        }
    };
    let text = text.unwrap_or_else(|| cx.theme().foreground);
    faded_over(text, alpha, &grounds)
}

fn faded_over(text: gpui_kit::Hsla, alpha: f32, grounds: &[gpui_kit::Hsla; 3]) -> gpui_kit::Hsla {
    let ink = contrast::over(text.opacity(alpha), grounds[0]);
    grounds
        .iter()
        .fold(ink, |ink, ground| contrast::readable_on(ink, *ground))
}

fn muted_text_of(colors: &Colors) -> gpui_kit::Hsla {
    let background = parse(&colors.bg).unwrap_or_else(|| gpui_kit::hsla(0., 0., 0., 1.));
    let raised = parse(&colors.raised).unwrap_or(background);
    let muted = parse(&colors.text_muted).unwrap_or(background);
    contrast::readable_on(contrast::readable_on(muted, background), raised)
}

/// How much of its text colour a card washes over the page; `primitives::style::RAISED`.
const CARD_WASH: f32 = 0.05;

fn grounds_of(colors: &Colors) -> [gpui_kit::Hsla; 3] {
    let background = parse(&colors.bg).unwrap_or_else(|| gpui_kit::hsla(0., 0., 0., 1.));
    let raised = parse(&colors.raised).unwrap_or(background);
    let card = parse(&colors.text)
        .map(|text| contrast::over(text.opacity(CARD_WASH), background))
        .unwrap_or(background);
    [background, card, raised]
}

fn parse(color: &str) -> Option<gpui_kit::Hsla> {
    gpui_kit::Rgba::try_from(color).ok().map(Into::into)
}

/// Make these colors the active theme, including the scrollbars the Base layer paints.
pub fn apply(name: &str, colors: &Colors, window: Option<&mut Window>, cx: &mut App) {
    apply_easing(name, colors, colors, window, cx);
}

/// One frame of an ease to `settled`: `colors` show, and what is keyed on the theme renders for where it lands.
pub fn apply_easing(
    name: &str,
    colors: &Colors,
    settled: &Colors,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    cx.set_global(Active {
        colors: colors.clone(),
        dim_text: dim_text_of(colors),
        muted_text: muted_text_of(colors),
        text: parse(&colors.text),
        grounds: grounds_of(colors),
        settled: settled.clone(),
    });
    let m3_colors = android_palette(colors.dark, cx)
        .filter(|android| {
            let projected = android.to_kopuz_colors();
            projected.bg == colors.bg && projected.accent == colors.accent
        })
        .unwrap_or_else(|| M3Colors::from_palette(colors));
    cx.set_global(m3_colors);
    let mode = if colors.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    let material = store::ConfigModel::try_global(cx)
        .is_some_and(|cfg| cfg.read(cx).config().ui.ui_style == config::UiStyle::Material3);
    let config: ThemeConfig = match serde_json::from_value(config_value(
        name,
        colors,
        mode,
        material.then_some(&m3_colors),
    )) {
        Ok(config) => config,
        Err(error) => {
            tracing::error!(%error, theme = name, "could not build the theme");
            return;
        }
    };
    let config = Rc::new(config);
    let theme = Theme::global_mut(cx);
    if colors.dark {
        theme.dark_theme = config;
    } else {
        theme.light_theme = config;
    }
    Theme::change(mode, window, cx);
    accent::rewear(cx);
    let active_m3 = m3(cx);
    mobile::sync_system_bars(
        active_m3.dark,
        active_m3.surface,
        active_m3.surface_container,
        cx,
    );
}

/// Lay the showing colours over the theme again, which drops whatever accent was worn on top of them.
pub fn restore(window: &mut Window, cx: &mut App) {
    let name = Theme::global(cx).theme_name().to_string();
    apply_easing(&name, &colors(cx), &settled(cx), Some(window), cx);
}

/// Upstream toasts rise from `anchor`'s edge, `offset` in from it, clear of whatever the window keeps there.
pub fn place_toasts(anchor: gpui_kit::Anchor, offset: gpui_kit::Pixels, cx: &mut App) {
    let notification = &mut Theme::global_mut(cx).notification;
    notification.placement = anchor;
    match anchor {
        gpui_kit::Anchor::TopLeft | gpui_kit::Anchor::TopCenter | gpui_kit::Anchor::TopRight => {
            notification.margins.top = offset
        }
        _ => notification.margins.bottom = offset,
    }
}

/// Apply a built-in theme by name, falling back to the default.
pub fn apply_named(name: &str, window: Option<&mut Window>, cx: &mut App) {
    let palette = palette(name).unwrap_or_else(|| palette("default").expect("default theme"));
    apply(palette.name, &palette.into(), window, cx);
}

/// Apply whatever `Ui::theme` names: a built-in, one of `custom_themes`, or a palette drawn from elsewhere.
pub fn apply_config(config: &Ui, window: Option<&mut Window>, cx: &mut App) {
    if is_previewing(cx) {
        return;
    }
    let name = config.theme.as_str();
    if name == LIVE {
        // Already following means its colours are up; otherwise the default shows until the file is read.
        if !live::following(cx) {
            apply_named("default", window, cx);
            live::follow(cx);
        }
        return;
    }
    live::stop(cx);
    if let Some(palette) = palette(name) {
        apply(palette.name, &palette.into(), window, cx);
        return;
    }
    if let Some(colors) = config
        .custom_themes
        .get(name)
        .and_then(|custom| Colors::from_vars(&custom.vars))
    {
        apply(name, &colors, window, cx);
        return;
    }
    // Built from the playing cover, which is only readable mid-render: the shell's frame asks `system_target` and eases to it.
    if is_dynamic(name) {
        reset_system(cx);
        if let Some(window) = window {
            window.refresh();
        }
        return;
    }
    apply_named("default", window, cx);
}

/// Inputs a System palette was derived from.
#[derive(PartialEq)]
struct SystemSeedKey {
    swatches: Option<store::Swatches>,
    dark: bool,
    android_primary: Option<u32>,
    contrast_pct: i32,
    expressive: bool,
}

/// What System colors was last built from.
#[derive(Default)]
struct SystemSeed(Option<SystemSeedKey>);

impl gpui_kit::Global for SystemSeed {}

/// System colors' new scheme when the playing cover's colours or the window's appearance changed, else `None`; call it from a render.
pub fn system_target(window: &mut Window, cx: &mut App) -> Option<Colors> {
    if is_previewing(cx) {
        return None;
    }
    let artwork = store::PlayerModel::global(cx)
        .read(cx)
        .track()
        .and_then(|track| track.artwork.clone());
    // A cover still being read keeps the scheme it has rather than flashing the default.
    let swatches = match &artwork {
        Some(artwork) => match store::palette::of(artwork, window, cx) {
            Some(swatches) => Some(swatches),
            None if cx
                .try_global::<SystemSeed>()
                .is_some_and(|seed| seed.0.is_some()) =>
            {
                return None;
            }
            None => None,
        },
        None => None,
    };
    let dark = matches!(
        window.appearance(),
        gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark
    );
    let android_seed = android_palette(dark, cx);
    let contrast = system_contrast(cx);
    let expressive =
        store::ConfigModel::global(cx).read(cx).config().ui.ui_style == config::UiStyle::Material3;
    let seed = Some(SystemSeedKey {
        swatches,
        dark,
        android_primary: android_seed.map(|p| to_argb_u32(p.primary)),
        contrast_pct: (contrast * 100.0).round() as i32,
        expressive,
    });
    if cx.default_global::<SystemSeed>().0 == seed {
        return None;
    }
    cx.global_mut::<SystemSeed>().0 = seed;
    if swatches.is_none()
        && let Some(android) = android_seed
    {
        return Some(android.to_kopuz_colors());
    }
    Some(system_colors_with_contrast(swatches, dark, contrast, expressive).0)
}

/// `from` `amount` of the way to `to`, channel by channel; the appearance is `to`'s, as a flip is never eased.
pub fn mix(from: &Colors, to: &Colors, amount: f32) -> Colors {
    let at = |from: &str, to: &str| mix_hex(from, to, amount);
    Colors {
        dark: to.dark,
        bg: at(&from.bg, &to.bg),
        raised: at(&from.raised, &to.raised),
        surface: at(&from.surface, &to.surface),
        text: at(&from.text, &to.text),
        text_muted: at(&from.text_muted, &to.text_muted),
        accent: at(&from.accent, &to.accent),
        accent_soft: at(&from.accent_soft, &to.accent_soft),
        accent_alt: at(&from.accent_alt, &to.accent_alt),
        accent_deep: at(&from.accent_deep, &to.accent_deep),
        highlight: at(&from.highlight, &to.highlight),
        highlight_dark: at(&from.highlight_dark, &to.highlight_dark),
        progress: at(&from.progress, &to.progress),
        danger: at(&from.danger, &to.danger),
    }
}

fn mix_hex(from: &str, to: &str, amount: f32) -> String {
    let (Ok(a), Ok(b)) = (gpui_kit::Rgba::try_from(from), gpui_kit::Rgba::try_from(to)) else {
        return to.to_string();
    };
    let amount = amount.clamp(0., 1.);
    let channel = |a: f32, b: f32| ((a + (b - a) * amount).clamp(0., 1.) * 255.).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(a.r, b.r),
        channel(a.g, b.g),
        channel(a.b, b.b)
    )
}

/// Forget what System colors was built from, so the next follow rebuilds it.
pub fn reset_system(cx: &mut App) {
    cx.default_global::<SystemSeed>().0 = None;
}

/// `#rrggbb` at `a`, which the component theme parses as 8-digit hex.
fn alpha(color: &str, a: f32) -> String {
    let hex = color.trim_start_matches('#');
    let hex = if hex.len() >= 6 { &hex[..6] } else { "000000" };
    format!("#{hex}{:02x}", (a.clamp(0., 1.) * 255.) as u8)
}

/// A theme is dark when its background is; the editor never asks which it is.
fn is_dark(background: &str) -> bool {
    let hex = background.trim_start_matches('#');
    if hex.len() < 6 {
        return true;
    }
    let channel =
        |at: usize| u8::from_str_radix(hex.get(at..at + 2).unwrap_or("00"), 16).unwrap_or(0) as f32;
    (0.299 * channel(0) + 0.587 * channel(2) + 0.114 * channel(4)) < 128.
}

fn config_value(
    name: &str,
    colors: &Colors,
    mode: ThemeMode,
    m3: Option<&M3Colors>,
) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    let mut set = |key: &str, value: &str| {
        map.insert(
            key.to_string(),
            serde_json::Value::String(value.to_string()),
        );
    };
    if let Some(m3) = m3 {
        let hex = |c: gpui_kit::Hsla| format!("#{:06x}", crate::m3::to_argb_u32(c) & 0x00ff_ffff);
        let surface = hex(m3.surface);
        let sc_low = hex(m3.surface_container_low);
        let sc = hex(m3.surface_container);
        let sc_high = hex(m3.surface_container_high);
        let sc_high_hover = hex(m3.hover(m3.surface_container_high, m3.on_surface));
        let sc_high_press = hex(m3.pressed(m3.surface_container_high, m3.on_surface));
        let on_surface = hex(m3.on_surface);
        let on_surface_variant = hex(m3.on_surface_variant);
        let outline_variant = hex(m3.outline_variant);
        let primary = hex(m3.primary);
        let on_primary = hex(m3.on_primary);
        let primary_hover = hex(m3.hover(m3.primary, m3.on_primary));
        let primary_press = hex(m3.pressed(m3.primary, m3.on_primary));
        let primary_container = hex(m3.primary_container);
        let secondary_container = hex(m3.secondary_container);
        let on_secondary_container = hex(m3.on_secondary_container);
        let tertiary = hex(m3.tertiary);
        let on_tertiary = hex(m3.on_tertiary);
        let error = hex(m3.error);
        let on_error = hex(m3.on_error);
        let state_hover = alpha(&on_surface, crate::STATE_HOVER);

        set("background", &surface);
        set("foreground", &on_surface);
        set("border", &outline_variant);
        set("muted.background", &sc);
        set("muted.foreground", &on_surface_variant);
        set("secondary.background", &sc_high);
        set("secondary.foreground", &on_surface);
        set("secondary.hover.background", &sc_high_hover);
        set("secondary.active.background", &sc_high_press);
        set("popover.background", &sc_high);
        set("popover.foreground", &on_surface);
        set("accent.background", &secondary_container);
        set("accent.foreground", &on_secondary_container);
        set("primary.background", &primary);
        set("primary.foreground", &on_primary);
        set("primary.hover.background", &primary_hover);
        set("primary.active.background", &primary_press);
        set("ring", &primary);
        set("link", &primary);
        set("link.hover", &primary_hover);
        set("link.active", &primary_press);
        set("progress.bar.background", &primary);
        set("slider.background", &primary);
        set("slider.thumb.background", &primary);
        set("switch.background", &sc_high);
        set("switch.thumb.background", &on_primary);
        set("selection.background", &primary_container);
        set("danger.background", &error);
        set("danger.foreground", &on_error);
        set("sidebar.background", &sc_low);
        set("sidebar.foreground", &on_surface);
        set("sidebar.border", &outline_variant);
        set("sidebar.accent.background", &secondary_container);
        set("sidebar.accent.foreground", &on_secondary_container);
        set("sidebar.primary.background", &primary);
        set("sidebar.primary.foreground", &on_primary);
        set("title_bar.background", &surface);
        set("title_bar.border", &outline_variant);
        set("status_bar.background", &sc);
        set("status_bar.border", &outline_variant);
        set("list.background", &surface);
        set("list.hover.background", &state_hover);
        set("list.active.background", &secondary_container);
        set("list.active.border", &primary);
        set("table.background", &surface);
        set("table.hover.background", &state_hover);
        set("table.active.background", &secondary_container);
        set("input.border", &outline_variant);
        set("tab.background", &sc);
        set("tab.foreground", &on_surface_variant);
        set("tab.active.background", &secondary_container);
        set("tab.active.foreground", &on_secondary_container);
        set("tab_bar.background", &sc_low);
        set("scrollbar.background", &surface);
        set("scrollbar.thumb.background", &outline_variant);
        set("scrollbar.thumb.hover.background", &on_surface_variant);
        set("skeleton.background", &sc_high);
        set("drag.border", &primary);
        set("drop_target.background", &primary_container);
        set("caret", &primary);
        set("overlay", &alpha(&surface, 0.));
        set("button.background", &sc_high);
        set("button.foreground", &on_surface);
        set("button.hover.background", &sc_high_hover);
        set("button.active.background", &sc_high_press);
        set("button.primary.background", &primary);
        set("button.primary.foreground", &on_primary);
        set("button.primary.hover.background", &primary_hover);
        set("button.primary.active.background", &primary_press);
        set("button.danger.background", &error);
        set("button.danger.foreground", &on_error);
        set("info.background", &tertiary);
        set("info.foreground", &on_tertiary);
        set("success.background", &primary);
        set("success.foreground", &on_primary);

        let mut root = serde_json::Map::new();
        root.insert("name".into(), serde_json::Value::String(name.to_string()));
        let mode = if mode.is_dark() { "dark" } else { "light" };
        root.insert("mode".into(), serde_json::Value::String(mode.to_string()));
        root.insert("colors".into(), serde_json::Value::Object(map));
        return serde_json::Value::Object(root);
    }
    // Kopuz's surfaces are its text color at low alpha (Tailwind `bg-white/N`),
    // so the component library's own components are given the same.
    let raised = alpha(&colors.text, 0.05);
    let hover = alpha(&colors.text, 0.10);
    let active = alpha(&colors.text, 0.20);
    set("background", &colors.bg);
    set("foreground", &colors.text);
    set("border", &hover);
    set("muted.background", &raised);
    set("muted.foreground", &colors.text_muted);
    set("secondary.background", &raised);
    set("secondary.foreground", &colors.text);
    set("secondary.hover.background", &hover);
    set("secondary.active.background", &active);
    set("popover.background", &colors.raised);
    set("popover.foreground", &colors.text);
    set("accent.background", &hover);
    set("accent.foreground", &colors.text);
    set("primary.background", &colors.accent);
    set("primary.foreground", &colors.bg);
    set("primary.hover.background", &colors.accent_soft);
    set("primary.active.background", &colors.accent_alt);
    set("ring", &colors.accent);
    set("link", &colors.accent);
    set("link.hover", &colors.accent_soft);
    set("link.active", &colors.accent_alt);
    set("progress.bar.background", &colors.progress);
    // A slider's empty track is this colour at 20%, so the progress green here
    // made every idle slider read as full; Kopuz's sliders are white/90.
    set("slider.background", &alpha(&colors.text, 0.90));
    set("slider.thumb.background", &colors.text);
    set("switch.background", &colors.surface);
    set("switch.thumb.background", &colors.text);
    set("selection.background", &colors.accent_deep);
    set("danger.background", &colors.danger);
    set("danger.foreground", &colors.text);
    set("sidebar.background", &alpha(&colors.bg, 0.40));
    set("sidebar.foreground", &colors.text);
    set("sidebar.border", &alpha(&colors.text, 0.05));
    set("sidebar.accent.background", &hover);
    set("sidebar.accent.foreground", &colors.text);
    set("sidebar.primary.background", &colors.accent);
    set("sidebar.primary.foreground", &colors.bg);
    set("title_bar.background", &colors.bg);
    set("title_bar.border", &colors.surface);
    set("status_bar.background", &colors.raised);
    set("status_bar.border", &colors.surface);
    set("list.background", &colors.bg);
    set("list.hover.background", &hover);
    set("list.active.background", &active);
    set("list.active.border", &colors.accent);
    set("table.background", &colors.bg);
    set("table.hover.background", &hover);
    set("table.active.background", &active);
    set("input.border", &hover);
    set("tab.background", &colors.raised);
    set("tab.foreground", &colors.text_muted);
    set("tab.active.background", &colors.surface);
    set("tab.active.foreground", &colors.text);
    set("tab_bar.background", &colors.raised);
    set("scrollbar.background", &colors.bg);
    set("scrollbar.thumb.background", &colors.surface);
    set("scrollbar.thumb.hover.background", &colors.text_muted);
    set("skeleton.background", &raised);
    set("drag.border", &colors.accent);
    set("drop_target.background", &colors.accent_deep);
    set("caret", &colors.accent);
    // The shell paints the modal scrim itself so it can fade; the library's own would cut in.
    set("overlay", &alpha(&colors.bg, 0.));
    set("button.background", &raised);
    set("button.foreground", &colors.text);
    set("button.hover.background", &hover);
    set("button.active.background", &active);
    set("button.primary.background", &colors.accent);
    set("button.primary.foreground", &colors.bg);
    set("button.primary.hover.background", &colors.accent_soft);
    set("button.primary.active.background", &colors.accent_alt);
    set("button.danger.background", &colors.danger);
    set("button.danger.foreground", &colors.text);
    set("info.background", &colors.highlight);
    set("info.foreground", &colors.text);
    set("success.background", &colors.progress);
    set("success.foreground", &colors.bg);

    let mut root = serde_json::Map::new();
    root.insert("name".into(), serde_json::Value::String(name.to_string()));
    let mode = if mode.is_dark() { "dark" } else { "light" };
    root.insert("mode".into(), serde_json::Value::String(mode.to_string()));
    root.insert("colors".into(), serde_json::Value::Object(map));
    serde_json::Value::Object(root)
}

/// The default theme's colours, for a screen drawn before the user's own theme is known.
#[derive(Debug, Clone, Copy)]
pub struct Startup {
    pub background: gpui_kit::Hsla,
    pub text: gpui_kit::Hsla,
    pub muted: gpui_kit::Hsla,
    pub accent: gpui_kit::Hsla,
}

pub fn startup() -> Startup {
    let fallback = gpui_kit::Hsla::default();
    let default = palette("default");
    let pick = |color: Option<&str>| color.and_then(parse).unwrap_or(fallback);
    Startup {
        background: pick(default.map(|palette| palette.bg)),
        text: pick(default.map(|palette| palette.text)),
        muted: pick(default.map(|palette| palette.text_muted)),
        accent: pick(default.map(|palette| palette.accent)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratio(a: gpui_kit::Hsla, b: &str) -> f32 {
        contrast::contrast(a, parse(b).expect("a test colour parses"))
    }

    #[test]
    fn muted_text_reaches_aa_on_the_page_and_a_raised_panel_in_every_palette() {
        for palette in BUILT_IN {
            let colors = Colors::from(palette);
            let muted = muted_text_of(&colors);
            let name = palette.name;
            assert!(ratio(muted, &colors.bg) >= AA - 0.01, "{name} on bg");
            assert!(
                ratio(muted, &colors.raised) >= AA - 0.01,
                "{name} on raised"
            );
        }
    }

    #[test]
    fn muted_text_lifts_a_custom_theme_whose_muted_colour_fails() {
        let mut colors = Colors::from(palette("default").expect("default theme"));
        colors.dark = false;
        colors.bg = "#ffffff".into();
        colors.raised = "#ffffff".into();
        colors.text_muted = "#cccccc".into();
        let muted = muted_text_of(&colors);
        assert!(ratio(muted, "#ffffff") >= AA - 0.01);
    }

    #[test]
    fn faded_text_at_a_translucent_alpha_reaches_aa_in_every_light_palette() {
        for palette in BUILT_IN.iter().filter(|palette| !palette.dark) {
            let colors = Colors::from(palette);
            let text = parse(&colors.text).expect("a palette text parses");
            let ink = faded_over(text, 0.45, &grounds_of(&colors));
            assert!(ratio(ink, &colors.bg) >= AA - 0.01, "{}", palette.name);
        }
    }

    #[test]
    fn to_vars_roundtrips_every_builtin_palette() {
        for palette in BUILT_IN {
            let colors = Colors::from(palette);
            let roundtripped = Colors::from_vars(&colors.to_vars()).expect("all 13 vars present");
            assert_eq!(roundtripped.bg, colors.bg);
            assert_eq!(roundtripped.accent, colors.accent);
            assert_eq!(roundtripped.danger, colors.danger);
            assert_eq!(roundtripped.highlight_dark, colors.highlight_dark);
        }
    }
}
