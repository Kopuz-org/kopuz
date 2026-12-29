//! The window's frame as `ui.titlebar_mode` asks: decorations, the app-drawn titlebar, and the edges that resize it.

use components::format::t;
use components::{icons, style};
use config::TitlebarMode;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::{
    AnyElement, App, Decorations, Div, ElementId, Global, Hsla, InteractiveElement as _,
    IntoElement, MAX_BUTTONS_PER_SIDE, MouseButton, ParentElement as _, Pixels, Point, ResizeEdge,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled, TitlebarOptions, Window,
    WindowButton, WindowButtonLayout, WindowControlArea, WindowControls, WindowDecorations,
    WindowOptions, div, point, px,
};
use store::ConfigModel;

/// `h-9`, the height the Dioxus app's titlebar strip was.
pub const TITLEBAR_HEIGHT: Pixels = px(36.);
/// `w-11`, one window button.
const BUTTON_WIDTH: Pixels = px(44.);
const BUTTON_GLYPH: Pixels = px(12.);
/// What macOS's three window buttons take from the bar's leading edge, margins included.
const TRAFFIC_LIGHTS: Pixels = px(80.);
const TRAFFIC_LIGHT_X: Pixels = px(14.);
/// The height of one traffic light, for centring the three in the bar.
const TRAFFIC_LIGHT_SIZE: Pixels = px(14.);
/// The resize edges: thin strips along the sides and larger squares at the corners.
const EDGE: Pixels = px(5.);
const CORNER: Pixels = px(12.);
// `bg-black/50` as the Dioxus app drew it; the title and glyphs are raised to stay readable on it.
const STRIP_SCRIM: f32 = 0.5;
const TITLE_INK: f32 = style::TEXT_MUTED;
const BUTTON_INK: f32 = style::TEXT_MUTED;
// `hover:bg-red-500/70` on the close button.
const CLOSE_HOVER: f32 = 0.7;

const DEFAULT_BUTTON_LAYOUT: WindowButtonLayout = WindowButtonLayout {
    left: [None; MAX_BUTTONS_PER_SIDE],
    right: [
        Some(WindowButton::Minimize),
        Some(WindowButton::Maximize),
        Some(WindowButton::Close),
    ],
};

/// The titlebar the settings ask for.
pub fn mode(cx: &App) -> TitlebarMode {
    ConfigModel::global(cx).read(cx).config().ui.titlebar_mode
}

/// Whether the platform's titlebar is hidden and the window's content runs up under it (macOS and Windows).
pub fn transparent_titlebar(mode: TitlebarMode) -> bool {
    cfg!(any(target_os = "macos", target_os = "windows")) && mode != TitlebarMode::System
}

/// Whether the app draws the window's frame itself instead of the compositor (Linux).
pub fn client_decorated(mode: TitlebarMode) -> bool {
    cfg!(target_os = "linux") && mode != TitlebarMode::System
}

/// Whether the app draws a titlebar strip with its own window buttons.
pub fn draws_titlebar(mode: TitlebarMode) -> bool {
    cfg!(any(target_os = "linux", target_os = "windows")) && mode == TitlebarMode::Custom
}

/// The decorations Linux should give the window for `mode`.
pub fn decorations(mode: TitlebarMode) -> WindowDecorations {
    match client_decorated(mode) {
        true => WindowDecorations::Client,
        false => WindowDecorations::Server,
    }
}

/// The frame part of a window's options for `mode`; `bar_height` centres macOS's buttons in the bar.
pub fn window_options(mode: TitlebarMode, bar_height: Pixels, options: &mut WindowOptions) {
    let transparent = transparent_titlebar(mode);
    let traffic_lights: Option<Point<Pixels>> = (cfg!(target_os = "macos") && transparent)
        .then(|| point(TRAFFIC_LIGHT_X, (bar_height - TRAFFIC_LIGHT_SIZE) / 2.));
    options.titlebar = Some(TitlebarOptions {
        title: Some(config::flavor::Flavor::current().display_name().into()),
        appears_transparent: transparent,
        traffic_light_position: traffic_lights,
    });
    // macOS would otherwise hold back every click near the top while it waits to see if it is a double click.
    options.app_owns_titlebar_drag = cfg!(target_os = "macos") && transparent;
    options.window_decorations = Some(decorations(mode));
}

/// The room macOS's window buttons need at the bar's leading edge, or `None` where they are not over the content.
pub fn traffic_lights(window: &Window, cx: &App) -> Option<Pixels> {
    (cfg!(target_os = "macos") && transparent_titlebar(mode(cx)) && !window.is_fullscreen())
        .then_some(TRAFFIC_LIGHTS)
}

/// An empty stretch that moves the window when pressed and dragged and zooms it when double-clicked, unless the platform's titlebar is there to.
pub fn drag_region(id: impl Into<ElementId>, window: &Window, cx: &App) -> Stateful<Div> {
    let region = div().id(id);
    if !app_drags(mode(cx), window.window_decorations()) {
        return region;
    }
    region
        // Windows answers its own hit test from this, which is what gives the strip snap and a double click.
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, cx| {
            if event.click_count >= 2 {
                double_click(window);
            } else {
                cx.default_global::<Grabs>().0 += 1;
                window.start_window_move();
            }
        })
}

/// How often a drag region has been grabbed, the one sign of a window move that Wayland gives.
#[derive(Default)]
struct Grabs(usize);

impl Global for Grabs {}

pub fn grabs(cx: &App) -> usize {
    cx.try_global::<Grabs>().map_or(0, |grabs| grabs.0)
}

/// Whether the app moves the window itself: asked to, or left without a server titlebar.
fn app_drags(mode: TitlebarMode, decorations: Decorations) -> bool {
    mode != TitlebarMode::System || client_side(decorations)
}

/// Whether the app draws the frame, either by asking or because the compositor offers no server decorations.
fn client_side(decorations: Decorations) -> bool {
    matches!(decorations, Decorations::Client { .. })
}

fn double_click(window: &Window) {
    #[cfg(target_os = "macos")]
    window.titlebar_double_click();
    #[cfg(not(target_os = "macos"))]
    window.zoom_window();
}

fn shows_titlebar(mode: TitlebarMode, decorations: Decorations, fullscreen: bool) -> bool {
    if draws_titlebar(mode) {
        return true;
    }
    !fullscreen
        && cfg!(target_os = "linux")
        && mode == TitlebarMode::System
        && client_side(decorations)
}

fn control_allowed(button: WindowButton, controls: WindowControls) -> bool {
    match button {
        WindowButton::Minimize => controls.minimize,
        WindowButton::Maximize => controls.maximize,
        WindowButton::Close => true,
    }
}

fn titlebar_buttons(
    layout: Option<WindowButtonLayout>,
    controls: WindowControls,
) -> (Vec<WindowButton>, Vec<WindowButton>) {
    let layout = layout.unwrap_or(DEFAULT_BUTTON_LAYOUT);
    let filter = |side: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE]| -> Vec<WindowButton> {
        side.into_iter()
            .flatten()
            .filter(|&button| control_allowed(button, controls))
            .collect()
    };
    (filter(layout.left), filter(layout.right))
}

/// The app-drawn titlebar: a drag strip with the app's name over it and the window buttons at the end.
pub fn titlebar(window: &Window, cx: &App) -> Option<AnyElement> {
    if !shows_titlebar(
        mode(cx),
        window.window_decorations(),
        window.is_fullscreen(),
    ) {
        return None;
    }
    let use_traffic_lights =
        store::layout(cx).interface.traffic_lights == store::layout::TrafficLights::MacOs;
    let maximized = window.is_maximized();
    let (zoom_glyph, zoom_label) = match maximized {
        true => (icons::WINDOW_RESTORE, t("restore_window")),
        false => (icons::WINDOW_MAXIMIZE, t("maximize")),
    };
    let traffic_dots = use_traffic_lights.then(|| {
        let dot = |id: &'static str, bg: gpui_kit::Rgba, label: SharedString| {
            div()
                .id(id)
                .size(px(12.))
                .rounded_full()
                .bg(bg)
                .cursor_pointer()
                .hover(|d| d.opacity(0.8))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
        };
        h_flex()
            .h_full()
            .items_center()
            .gap_2()
            .pl_3()
            .pr_2()
            .child(
                dot("traffic-close", gpui_kit::rgb(0xFF5F56), t("close"))
                    .window_control_area(WindowControlArea::Close)
                    .on_click(|_, window, cx| {
                        cx.stop_propagation();
                        window.remove_window();
                    }),
            )
            .child(
                dot("traffic-minimize", gpui_kit::rgb(0xFFBD2E), t("minimize"))
                    .window_control_area(WindowControlArea::Min)
                    .on_click(|_, window, cx| {
                        cx.stop_propagation();
                        window.minimize_window();
                    }),
            )
            .child(
                dot("traffic-zoom", gpui_kit::rgb(0x27C93F), zoom_label.clone())
                    .window_control_area(WindowControlArea::Max)
                    .on_click(|_, window, cx| {
                        cx.stop_propagation();
                        window.zoom_window();
                    }),
            )
    });
    let (left, right) = match use_traffic_lights {
        true => (Vec::new(), Vec::new()),
        false => titlebar_buttons(cx.button_layout(), window.window_controls()),
    };
    let render_button = |button: WindowButton| match button {
        WindowButton::Minimize => window_button(
            "titlebar-minimize",
            icons::WINDOW_MINIMIZE,
            t("minimize"),
            style::white(style::RAISED, cx),
            cx,
        )
        .window_control_area(WindowControlArea::Min)
        .on_click(|_, window, _| window.minimize_window()),
        WindowButton::Maximize => window_button(
            "titlebar-zoom",
            zoom_glyph,
            zoom_label.clone(),
            style::white(style::RAISED, cx),
            cx,
        )
        .window_control_area(WindowControlArea::Max)
        .on_click(|_, window, _| window.zoom_window()),
        WindowButton::Close => window_button(
            "titlebar-close",
            icons::CLOSE,
            t("close"),
            cx.theme().danger.opacity(CLOSE_HOVER),
            cx,
        )
        .window_control_area(WindowControlArea::Close)
        .on_click(|_, window, _| window.remove_window()),
    };
    let left_side = (!left.is_empty()).then(|| {
        h_flex()
            .h_full()
            .children(left.into_iter().map(&render_button))
    });
    let right_side = (!right.is_empty()).then(|| {
        h_flex()
            .h_full()
            .children(right.into_iter().map(&render_button))
    });
    Some(
        h_flex()
            .relative()
            .w_full()
            .h(TITLEBAR_HEIGHT)
            .flex_shrink_0()
            .bg(style::black(STRIP_SCRIM, cx))
            .border_b_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .children(traffic_dots)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(style::white(TITLE_INK, cx))
                    .child(config::flavor::Flavor::current().display_name()),
            )
            .children(left_side)
            .child(drag_region("titlebar-drag", window, cx).h_full().flex_1())
            .children(right_side)
            .into_any_element(),
    )
}

fn window_button(
    id: &'static str,
    glyph: &'static str,
    label: SharedString,
    hover_bg: Hsla,
    cx: &App,
) -> Stateful<Div> {
    div()
        .id(id)
        .h_full()
        .w(BUTTON_WIDTH)
        .flex()
        .items_center()
        .justify_center()
        .text_color(style::white(BUTTON_INK, cx))
        .hover(|button| {
            button
                .text_color(style::white(style::TEXT_STRONG, cx))
                .bg(hover_bg)
        })
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
        .child(icons::icon(glyph).size(BUTTON_GLYPH))
}

/// Invisible strips on the window's edges and corners that resize it, while the app draws the frame (Linux).
pub fn resize_handles(window: &Window) -> Option<AnyElement> {
    if !client_side(window.window_decorations()) || window.is_maximized() || window.is_fullscreen()
    {
        return None;
    }
    let handles = [
        (ResizeEdge::Top, "resize-top"),
        (ResizeEdge::Bottom, "resize-bottom"),
        (ResizeEdge::Left, "resize-left"),
        (ResizeEdge::Right, "resize-right"),
        (ResizeEdge::TopLeft, "resize-top-left"),
        (ResizeEdge::TopRight, "resize-top-right"),
        (ResizeEdge::BottomLeft, "resize-bottom-left"),
        (ResizeEdge::BottomRight, "resize-bottom-right"),
    ];
    Some(
        div()
            .absolute()
            .inset_0()
            .children(handles.into_iter().map(|(edge, id)| handle(edge, id)))
            .into_any_element(),
    )
}

fn handle(edge: ResizeEdge, id: &'static str) -> impl IntoElement {
    let strip = div().id(id).absolute().occlude();
    let strip = match edge {
        ResizeEdge::Top => strip.top_0().left_0().right_0().h(EDGE).cursor_ns_resize(),
        ResizeEdge::Bottom => strip
            .bottom_0()
            .left_0()
            .right_0()
            .h(EDGE)
            .cursor_ns_resize(),
        ResizeEdge::Left => strip.top_0().bottom_0().left_0().w(EDGE).cursor_ew_resize(),
        ResizeEdge::Right => strip
            .top_0()
            .bottom_0()
            .right_0()
            .w(EDGE)
            .cursor_ew_resize(),
        ResizeEdge::TopLeft => strip.top_0().left_0().size(CORNER).cursor_nwse_resize(),
        ResizeEdge::TopRight => strip.top_0().right_0().size(CORNER).cursor_nesw_resize(),
        ResizeEdge::BottomLeft => strip.bottom_0().left_0().size(CORNER).cursor_nesw_resize(),
        ResizeEdge::BottomRight => strip.bottom_0().right_0().size(CORNER).cursor_nwse_resize(),
    };
    strip.on_mouse_down(MouseButton::Left, move |_, window, cx| {
        cx.stop_propagation();
        window.start_window_resize(edge);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_decorations_leave_the_frame_to_the_platform() {
        assert!(!transparent_titlebar(TitlebarMode::System));
        assert!(!client_decorated(TitlebarMode::System));
        assert!(!draws_titlebar(TitlebarMode::System));
        assert_eq!(decorations(TitlebarMode::System), WindowDecorations::Server);
    }

    #[test]
    fn a_client_side_fallback_keeps_drag_and_resize() {
        let client = Decorations::Client {
            tiling: Default::default(),
        };
        assert!(app_drags(TitlebarMode::System, client));
        assert!(client_side(client));
        assert!(!app_drags(TitlebarMode::System, Decorations::Server));
        assert!(!client_side(Decorations::Server));
        assert!(app_drags(TitlebarMode::Custom, Decorations::Server));
    }

    #[test]
    fn only_custom_draws_a_strip() {
        assert!(!draws_titlebar(TitlebarMode::Off));
        assert_eq!(
            draws_titlebar(TitlebarMode::Custom),
            cfg!(any(target_os = "linux", target_os = "windows"))
        );
    }

    #[test]
    fn system_mode_draws_fallback_strip_on_linux_client_decorations() {
        let client = Decorations::Client {
            tiling: Default::default(),
        };
        assert_eq!(
            shows_titlebar(TitlebarMode::System, client, false),
            cfg!(target_os = "linux")
        );
        assert!(!shows_titlebar(TitlebarMode::System, client, true));
        assert!(!shows_titlebar(
            TitlebarMode::System,
            Decorations::Server,
            false
        ));
        assert!(!shows_titlebar(TitlebarMode::Off, client, false));
        assert_eq!(
            shows_titlebar(TitlebarMode::Custom, Decorations::Server, false),
            cfg!(any(target_os = "linux", target_os = "windows"))
        );
    }

    #[test]
    fn titlebar_buttons_follow_button_layout_and_window_controls() {
        let gnome_close_only = WindowButtonLayout {
            left: [None; MAX_BUTTONS_PER_SIDE],
            right: [Some(WindowButton::Close), None, None],
        };
        assert_eq!(
            titlebar_buttons(Some(gnome_close_only), WindowControls::default()),
            (vec![], vec![WindowButton::Close])
        );

        let left_buttons = WindowButtonLayout {
            left: [
                Some(WindowButton::Close),
                Some(WindowButton::Minimize),
                Some(WindowButton::Maximize),
            ],
            right: [None; MAX_BUTTONS_PER_SIDE],
        };
        assert_eq!(
            titlebar_buttons(Some(left_buttons), WindowControls::default()),
            (
                vec![
                    WindowButton::Close,
                    WindowButton::Minimize,
                    WindowButton::Maximize,
                ],
                vec![],
            )
        );

        let restricted = WindowControls {
            minimize: false,
            maximize: false,
            ..WindowControls::default()
        };
        assert_eq!(
            titlebar_buttons(Some(left_buttons), restricted),
            (vec![WindowButton::Close], vec![])
        );
        assert_eq!(
            titlebar_buttons(None, restricted),
            (vec![], vec![WindowButton::Close])
        );
        assert_eq!(
            titlebar_buttons(None, WindowControls::default()),
            (
                vec![],
                vec![
                    WindowButton::Minimize,
                    WindowButton::Maximize,
                    WindowButton::Close,
                ],
            )
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_hides_its_titlebar_unless_asked_for_the_system_one() {
        let mut options = WindowOptions::default();
        window_options(TitlebarMode::Custom, px(44.), &mut options);
        let titlebar = options.titlebar.expect("titlebar options");
        assert!(titlebar.appears_transparent);
        assert_eq!(
            titlebar.traffic_light_position,
            Some(point(px(14.), px(15.)))
        );
        assert!(options.app_owns_titlebar_drag);

        let mut options = WindowOptions::default();
        window_options(TitlebarMode::System, px(44.), &mut options);
        assert!(
            !options
                .titlebar
                .expect("titlebar options")
                .appears_transparent
        );
        assert!(!options.app_owns_titlebar_drag);
    }
}
