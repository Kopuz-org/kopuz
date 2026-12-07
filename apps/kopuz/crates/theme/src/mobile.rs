//! Phone layout: set only by the Android host, so desktop never takes these paths.

use std::rc::Rc;

use gpui_kit::{App, Global, Pixels, px};

/// Smallest touch target on a phone (Material's 48 dp; GPUI's logical pixels are dp on Android).
pub const TOUCH_TARGET: Pixels = px(48.);

/// The phone's bottom tab bar, not counting the gesture bar's inset under it (see [`bottom_chrome`]).
pub const TAB_BAR_HEIGHT: Pixels = px(64.);

/// Material 3 Expressive flexible short navigation bar height (64dp–72dp, here 72dp with pill indicator).
pub const M3_TAB_BAR_HEIGHT: Pixels = px(72.);

/// The phone's slim header over the page, not counting the status bar's inset above it.
pub const HEADER_HEIGHT: Pixels = px(52.);

/// Material 3 Expressive small top app bar height (64dp).
pub const M3_HEADER_HEIGHT: Pixels = px(64.);

/// The system's safe-area insets around the window, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Insets {
    pub top: Pixels,
    pub bottom: Pixels,
    pub left: Pixels,
    pub right: Pixels,
}

/// Android's `sw600dp` line: a window whose shorter side reaches this is a tablet's.
pub const TABLET_MIN_SIDE: Pixels = px(600.);

/// How much room the window gives the touch layout. Measured on the window, not the screen, so a
/// tablet in split screen that leaves the app a phone's width gets the phone's layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FormFactor {
    /// Bottom tab bar, one pane.
    #[default]
    Phone,
    /// A permanent navigation rail in place of the tab bar, and wider pages.
    Tablet,
    /// A tablet held sideways: the rail shows its labels, and the player puts its queue or
    /// lyrics beside the artwork.
    WideTablet,
}

impl FormFactor {
    /// The form factor of a window `width` by `height`, in logical pixels (dp on Android).
    pub fn of(width: Pixels, height: Pixels) -> Self {
        match (width.min(height) >= TABLET_MIN_SIDE, width > height) {
            (false, _) => Self::Phone,
            (true, false) => Self::Tablet,
            (true, true) => Self::WideTablet,
        }
    }
}

/// Present only when the app runs on a phone; the Android host installs it and keeps the insets current.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mobile {
    pub insets: Insets,
    /// The soft keyboard's height from the window's bottom edge; zero while it is hidden.
    pub keyboard: Pixels,
    pub form_factor: FormFactor,
    /// Android's system font scale (1.0 when unset or on desktop), read live from Configuration.
    pub font_scale: f32,
    /// Whether Android's system animator scale is 0 (reduce motion at the OS level).
    pub system_reduce_motion: bool,
}

impl Global for Mobile {}

/// Material 3 Expressive semantic haptic events forwarded to the Android host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    Click,
    ToggleOn,
    ToggleOff,
    SegmentTick,
    SliderTick,
    Confirm,
    LongPress,
    Reject,
}

/// Active navigation bar height on a phone: 72dp in Material 3 Expressive, 64dp otherwise.
pub fn tab_bar_height(cx: &App) -> Pixels {
    let material = store::ConfigModel::try_global(cx)
        .is_some_and(|cfg| cfg.read(cx).config().ui.ui_style == config::UiStyle::Material3);
    match material {
        true => M3_TAB_BAR_HEIGHT,
        false => TAB_BAR_HEIGHT,
    }
}

/// Active top app bar height on a phone: 64dp in Material 3 Expressive, 52dp otherwise.
pub fn header_height(cx: &App) -> Pixels {
    let material = store::ConfigModel::try_global(cx)
        .is_some_and(|cfg| cfg.read(cx).config().ui.ui_style == config::UiStyle::Material3);
    match material {
        true => M3_HEADER_HEIGHT,
        false => HEADER_HEIGHT,
    }
}

/// System font scale reported by Android (clamped to a safe readable range), 1.0 on desktop.
pub fn font_scale(cx: &App) -> f32 {
    cx.try_global::<Mobile>()
        .map(|mobile| mobile.font_scale)
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .map(|scale| scale.clamp(0.85, 1.4))
        .unwrap_or(1.0)
}

/// Whether the Android OS itself has animations turned off (`ANIMATOR_DURATION_SCALE == 0`).
pub fn system_reduce_motion(cx: &App) -> bool {
    cx.try_global::<Mobile>()
        .is_some_and(|mobile| mobile.system_reduce_motion)
}

/// Whether the touch layout applies, on a phone or a tablet: true only under the Android host.
/// [`is_tablet`] tells the two apart where their layouts differ.
pub fn is_compact(cx: &App) -> bool {
    cx.has_global::<Mobile>()
}

/// Whether the touch layout has a tablet's room: a navigation rail instead of the tab bar.
pub fn is_tablet(cx: &App) -> bool {
    cx.try_global::<Mobile>()
        .is_some_and(|mobile| mobile.form_factor != FormFactor::Phone)
}

/// Whether that tablet is held sideways, with room for two panes side by side.
pub fn is_wide(cx: &App) -> bool {
    cx.try_global::<Mobile>()
        .is_some_and(|mobile| mobile.form_factor == FormFactor::WideTablet)
}

/// Whether input is touch, so keyboard-shortcut hints and hover-only affordances hide.
pub fn is_touch(cx: &App) -> bool {
    cx.has_global::<Mobile>()
}

/// The safe-area insets to keep chrome out of the status bar, cutout and gesture bar; zero on desktop.
pub fn safe_insets(cx: &App) -> Insets {
    cx.try_global::<Mobile>()
        .map(|mobile| mobile.insets)
        .unwrap_or_default()
}

/// The soft keyboard's height from the window's bottom edge; zero while hidden, and on desktop.
/// A floating keyboard reports only the gesture bar under it, which covers nothing, so it reads zero.
pub fn keyboard(cx: &App) -> Pixels {
    cx.try_global::<Mobile>()
        .map(|mobile| mobile.keyboard)
        .filter(|keyboard| *keyboard > safe_insets(cx).bottom)
        .unwrap_or_default()
}

/// What the tab bar takes from the window's bottom edge on a phone, the gesture bar's inset included;
/// on a tablet, which has a rail instead, the gesture bar's inset alone; zero on desktop. Whatever sits
/// above the tab bar, or rises from the bottom, clears this much.
pub fn bottom_chrome(cx: &App) -> Pixels {
    match (is_compact(cx), is_tablet(cx)) {
        (true, false) => tab_bar_height(cx) + safe_insets(cx).bottom,
        (true, true) => safe_insets(cx).bottom,
        (false, _) => px(0.),
    }
}

/// What a panel rising from the bottom keeps clear of: the tab bar, or the soft keyboard while it covers more.
pub fn bottom_clearance(cx: &App) -> Pixels {
    bottom_chrome(cx).max(keyboard(cx))
}

/// Installs or updates the phone layout global; called by the Android host only.
pub fn set_mobile(mobile: Mobile, cx: &mut App) {
    cx.set_global(mobile);
}

/// What only the host can do for the app: backgrounding, native haptics, and edge-to-edge bar appearance.
#[derive(Clone)]
pub struct Host {
    pub minimize: Rc<dyn Fn()>,
    pub haptic: Rc<dyn Fn(Haptic)>,
    pub system_bars: Rc<dyn Fn(bool, u32, u32)>,
}

impl Host {
    /// A host that only knows how to minimize; haptics and bar sync are no-ops.
    pub fn with_minimize(minimize: Rc<dyn Fn()>) -> Self {
        Self {
            minimize,
            haptic: Rc::new(|_| {}),
            system_bars: Rc::new(|_, _, _| {}),
        }
    }
}

impl Global for Host {}

/// Installs the host's services; called by the Android host only.
pub fn set_host(host: Host, cx: &mut App) {
    cx.set_global(host);
}

/// Send the app to the background; nothing happens without a host.
pub fn minimize(cx: &App) {
    if let Some(host) = cx.try_global::<Host>() {
        (host.minimize)();
    }
}

/// Trigger a Material 3 Expressive haptic pulse on Android; no-op on desktop.
pub fn haptic(kind: Haptic, cx: &App) {
    if let Some(host) = cx.try_global::<Host>() {
        (host.haptic)(kind);
    }
}

/// Sync Android edge-to-edge status and navigation bar icon contrast and scrim colors.
pub fn sync_system_bars(dark: bool, surface: gpui_kit::Hsla, nav: gpui_kit::Hsla, cx: &App) {
    if let Some(host) = cx.try_global::<Host>() {
        (host.system_bars)(
            dark,
            crate::m3::to_argb_u32(surface),
            crate::m3::to_argb_u32(nav),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{FormFactor, px};

    #[test]
    fn a_window_is_a_tablet_from_the_sw600dp_line() {
        // Phones, either way up.
        assert_eq!(FormFactor::of(px(412.), px(915.)), FormFactor::Phone);
        assert_eq!(FormFactor::of(px(915.), px(412.)), FormFactor::Phone);
        // A tablet upright, and sideways.
        assert_eq!(FormFactor::of(px(800.), px(1280.)), FormFactor::Tablet);
        assert_eq!(FormFactor::of(px(1280.), px(800.)), FormFactor::WideTablet);
        // Exactly on the line counts, as `sw600dp` does.
        assert_eq!(FormFactor::of(px(600.), px(960.)), FormFactor::Tablet);
        // A tablet split down the middle leaves each app a phone's width.
        assert_eq!(FormFactor::of(px(400.), px(800.)), FormFactor::Phone);
        // An unfolded foldable is about square: a tablet, upright.
        assert_eq!(FormFactor::of(px(673.), px(841.)), FormFactor::Tablet);
    }
}
