//! The mini player's own window: a layer-shell overlay where the compositor offers one, else a small window.

use std::time::Duration;

use components::{focus, style};
use gpui_kit::component::{ActiveTheme as _, Root, window_paddings};
#[cfg(target_os = "linux")]
use gpui_kit::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    PlatformDisplay, Point, Render, Size, Styled, Subscription, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowDecorations, WindowKind,
    WindowOptions, div, point, px, size,
};
use store::Chrome;

use crate::NowPlaying;

// The size the mini player is drawn for; expanded height leaves room for Lyrics or Queue tabs.
const WIDTH: Pixels = px(380.);
const HEIGHT: Pixels = px(148.);
const EXPANDED_HEIGHT: Pixels = px(380.);
const DRAG_STRIP: Pixels = px(10.);
const REACHABLE: Size<Pixels> = size(px(120.), px(40.));
const MOVE_SETTLES: Duration = Duration::from_millis(300);
// How far the overlay sits from the corner it is anchored to.
#[cfg(target_os = "linux")]
const MARGIN: Pixels = px(24.);

/// The handle to the second window, while there is one.
#[derive(Default)]
struct MiniHandle(Option<AnyWindowHandle>);

#[derive(Default)]
struct Minimized(Vec<AnyWindowHandle>);

impl Global for Minimized {}

impl Global for MiniHandle {}

/// The mini window's root: the shared player, drawn at its smallest.
pub struct MiniWindow {
    player: Entity<NowPlaying>,
    frameless: bool,
    focus: FocusHandle,
    moved: store::Debounce,
    _bounds: Subscription,
}

impl MiniWindow {
    fn new(frameless: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            player: cx.new(|cx| NowPlaying::mini(window, cx)),
            frameless,
            focus,
            moved: store::Debounce::default(),
            // Quitting from the tray closes no window, so where it sits is noted as it moves.
            _bounds: cx.observe_window_bounds(window, |this, window, cx| {
                let place = Place::of(window, cx);
                this.moved
                    .run(MOVE_SETTLES, cx, move |_, cx| place.remember(cx));
            }),
        }
    }
}

impl Render for MiniWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The app-wide shortcuts are bound in the main window's context; wearing it here lets them
        // reach their handlers from this window too.
        focus::watch(div())
            .id("mini-window")
            .track_focus(&self.focus)
            .key_context("Shell")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "space" && this.focus.is_focused(window) {
                    store::PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx));
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape" {
                    close_mini(cx);
                    cx.stop_propagation();
                }
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(style::radius_xl())
            .border_1()
            .border_color(style::white(style::BORDER, cx))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.player.clone())
            .children((self.frameless || cfg!(target_os = "linux")).then(drag_strip))
            .children(Root::render_dialog_layer(window, cx))
            .children(Root::render_notification_layer(window, cx))
    }
}

/// Where the mini player sits, and its display when the origin is counted from that.
struct Place {
    origin: Point<Pixels>,
    display: Option<[u8; 16]>,
}

impl Place {
    fn of(window: &Window, cx: &App) -> Self {
        Self {
            origin: window.bounds().origin,
            // Elsewhere the origin covers every display, or the compositor places the window.
            display: cfg!(target_os = "macos")
                .then(|| window.display(cx))
                .flatten()
                .and_then(|display| uuid(display.as_ref())),
        }
    }

    fn remember(self, cx: &mut App) {
        store::LayoutModel::edit(cx, move |layout| {
            layout.window.mini_x = Some(f32::from(self.origin.x));
            layout.window.mini_y = Some(f32::from(self.origin.y));
            layout.window.mini_display = self.display;
        });
    }
}

fn uuid(display: &dyn PlatformDisplay) -> Option<[u8; 16]> {
    display.uuid().ok().map(|uuid| uuid.into_bytes())
}

fn drag_strip() -> impl IntoElement {
    div()
        .id("mini-drag")
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(DRAG_STRIP)
        .occlude()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
}

fn dimensions() -> Size<Pixels> {
    size(WIDTH, HEIGHT)
}

pub(crate) fn resize_mini(window: &mut Window, expanded: bool, cx: &App) {
    // Only resize when running inside the dedicated mini-player window, never in main-window fallback.
    if mini_window(cx).is_none_or(|h| h.window_id() != window.window_handle().window_id()) {
        return;
    }
    let height = if expanded { EXPANDED_HEIGHT } else { HEIGHT };
    // The window is resized with its shadow, which the toolkit draws inside it on Linux.
    let shadow = window_paddings(window);
    window.resize(size(
        WIDTH + shadow.left + shadow.right,
        height + shadow.top + shadow.bottom,
    ));
}

fn options(kind: WindowKind, bounds: Bounds<Pixels>, frameless: bool) -> WindowOptions {
    let decorations = if frameless || cfg!(target_os = "linux") {
        WindowDecorations::Client
    } else {
        WindowDecorations::Server
    };
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_background: WindowBackgroundAppearance::Opaque,
        window_decorations: Some(decorations),
        window_min_size: Some(dimensions()),
        app_id: Some(config::flavor::Flavor::current().name().into()),
        titlebar: Some(TitlebarOptions {
            title: Some(config::flavor::Flavor::current().display_name().into()),
            appears_transparent: frameless,
            ..Default::default()
        }),
        is_resizable: true,
        kind,
        ..Default::default()
    }
}

/// Anchored to the top-right of the display, on the layer every compositor paints above windows.
fn overlay() -> WindowKind {
    #[cfg(target_os = "linux")]
    {
        WindowKind::LayerShell(LayerShellOptions {
            namespace: "kopuz-mini".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::RIGHT,
            margin: Some((MARGIN, MARGIN, MARGIN, MARGIN)),
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            ..Default::default()
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        WindowKind::Floating
    }
}

/// Whether enough of the window is on the display to see it and drag it back.
fn reachable(window: &Bounds<Pixels>, display: &Bounds<Pixels>) -> bool {
    let shown = window.intersect(display).size;
    shown.width >= REACHABLE.width && shown.height >= REACHABLE.height
}

fn open_window(kind: WindowKind, frameless: bool, cx: &mut App) -> Option<AnyWindowHandle> {
    let saved = store::layout(cx).window;
    let mini_size = dimensions();
    let displays = cx.displays();
    let home = saved.mini_display.and_then(|id| {
        let mut displays = displays.iter();
        displays.find(|display| uuid(display.as_ref()) == Some(id))
    });
    let saved_place = saved
        .mini_x
        .zip(saved.mini_y)
        .map(|(x, y)| Bounds::new(point(px(x), px(y)), mini_size))
        .filter(|place| match saved.mini_display {
            Some(_) => home.is_some_and(|home| reachable(place, &home.bounds())),
            None => {
                displays.is_empty()
                    || displays
                        .iter()
                        .any(|display| reachable(place, &display.bounds()))
            }
        });
    let display_id = home.map(|home| home.id());
    let bounds = saved_place.unwrap_or_else(|| Bounds::centered(display_id, mini_size, cx));
    let options = WindowOptions {
        display_id,
        ..options(kind, bounds, frameless)
    };
    cx.open_window(options, |window, cx| {
        window.on_window_should_close(cx, |window, cx| {
            Place::of(window, cx).remember(cx);
            cx.defer(restore_main);
            true
        });
        let mini = cx.new(|cx| MiniWindow::new(frameless, window, cx));
        cx.new(|cx| Root::new(mini, window, cx))
    })
    .map(|handle| handle.into())
    .ok()
}

/// Whether a mini player is up, in either of its forms.
pub fn is_open(cx: &App) -> bool {
    mini_window(cx).is_some() || Chrome::global(cx).read(cx).is_mini()
}

fn mini_window(cx: &App) -> Option<AnyWindowHandle> {
    let handle = cx.try_global::<MiniHandle>()?.0?;
    cx.windows()
        .iter()
        .any(|open| open.window_id() == handle.window_id())
        .then_some(handle)
}

/// Shrink to the mini player: a window of its own where the compositor allows it, else in place.
pub fn open_mini(cx: &mut App) {
    if is_open(cx) {
        return;
    }
    // An always-on-top surface is a layer-shell one; a plain second window cannot ask to stay above.
    let prefs = store::layout(cx).player.clone();
    let frameless = prefs.mini_frameless;
    let handle = open_window(overlay(), frameless, cx).or_else(|| {
        tracing::info!("no layer shell for the mini player; opening a plain window instead");
        open_window(WindowKind::Normal, frameless, cx)
    });
    match handle {
        Some(handle) => {
            cx.set_global(MiniHandle(Some(handle)));
            if prefs.mini_hides_main {
                cx.defer(move |cx| minimize_main(handle, cx));
            }
        }
        None => {
            tracing::warn!("no second window for the mini player; shrinking the main one");
            Chrome::global(cx).update(cx, |chrome, cx| chrome.set_mini(true, cx));
        }
    }
}

/// Put the full player back, whichever way the mini one was showing.
pub fn close_mini(cx: &mut App) {
    let open = mini_window(cx);
    cx.set_global(MiniHandle(None));
    if let Some(handle) = open {
        // The restore button runs inside the mini window's own update, where GPUI cannot reach that window.
        cx.defer(move |cx| {
            if let Err(error) = handle.update(cx, |_, window, cx| {
                Place::of(window, cx).remember(cx);
                window.remove_window();
            }) {
                tracing::warn!(%error, "could not close the mini player window");
            }
        });
    }
    cx.defer(restore_main);
    Chrome::global(cx).update(cx, |chrome, cx| chrome.set_mini(false, cx));
}

fn minimize_main(mini: AnyWindowHandle, cx: &mut App) {
    let others: Vec<AnyWindowHandle> = cx
        .windows()
        .into_iter()
        .filter(|window| window.window_id() != mini.window_id())
        .collect();
    for window in &others {
        if let Err(error) = window.update(cx, |_, window, _| window.minimize_window()) {
            tracing::warn!(%error, "could not minimise the main window");
        }
    }
    cx.set_global(Minimized(others));
}

fn restore_main(cx: &mut App) {
    let windows = cx
        .try_global::<Minimized>()
        .map(|held| held.0.clone())
        .unwrap_or_default();
    cx.set_global(Minimized::default());
    for window in windows {
        if let Err(error) = window.update(cx, |_, window, _| window.activate_window()) {
            tracing::warn!(%error, "could not bring back the main window");
        }
    }
}

pub fn toggle_mini(cx: &mut App) {
    if is_open(cx) {
        close_mini(cx);
    } else {
        open_mini(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_place_counts_only_when_enough_of_the_window_shows() {
        let display = Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(1000.)));
        let at = |x: f32, y: f32| {
            let window = Bounds::new(point(px(x), px(y)), dimensions());
            reachable(&window, &display)
        };
        assert!(at(700., 320.));
        assert!(at(1480., 960.));
        assert!(!at(1590., 990.));
        assert!(!at(-300., 100.));
        assert!(!at(5000., 5000.));
    }
}
