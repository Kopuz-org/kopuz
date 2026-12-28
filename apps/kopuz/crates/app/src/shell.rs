//! The window: the top bar, the routed page, the panels, the player bar, and everything over them.

use components::focus::Escape;
use components::motion;
use gpui_kit::component::{ActiveTheme as _, Root, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Render, Styled,
    Subscription, Task, Window, div, px,
};
use gpui_kit::{FocusHandle, InteractiveElement as _, actions};
use link::Connection;
use store::layout::Side;
use store::{Chrome, ConfigModel, Navigator, PlayerModel, SourcesModel};

use crate::router::Router;

/// The gap a toast keeps above whatever runs along the window's bottom edge.
const TOAST_GAP: gpui_kit::Pixels = gpui_kit::px(16.);
/// Material's surface-container-low: the text colour at 4% over the window.
const PANE_TINT: f32 = 0.04;

/// The narrowest the page is squeezed to before the playlists column steps aside for it.
const PAGE_FLOOR: gpui_kit::Pixels = gpui_kit::px(400.);

/// Whether the open playlists column fits beside the page in `width`, with the queue column
/// taking `queue` of it. The queue is what plays and was opened on purpose, so it always keeps
/// its room and the playlists step aside instead. They stay open and come back once the window
/// is wide enough again.
fn playlists_fit(
    width: gpui_kit::Pixels,
    playlists: gpui_kit::Pixels,
    queue: Option<gpui_kit::Pixels>,
) -> bool {
    width - queue.unwrap_or_default() - playlists >= PAGE_FLOOR
}

/// What a paned body loses to its gaps: one between each pair of columns, and the padding at its edges.
fn pane_gaps(gap: Pixels, columns: usize, nav_left: bool) -> Pixels {
    let edges = match nav_left {
        true => 1.5,
        false => 3.,
    };
    gap * (columns.saturating_sub(1) as f32 + edges)
}

/// How dark the scrim under a dialog gets.
const MODAL_SCRIM: f32 = 0.8;

/// Where toasts rise from: above the bottom bar, or from the top while the sheet holds its transport low.
fn toast_spot(
    sheet: bool,
    bar_on_top: bool,
    sheet_bar: bool,
    bar: Pixels,
    pane_gap: Pixels,
) -> (gpui_kit::Anchor, Pixels) {
    let clear_bar = bar + pane_gap * 2. + TOAST_GAP;
    match (sheet, bar_on_top) {
        (true, true) if sheet_bar => (gpui_kit::Anchor::TopCenter, clear_bar),
        (true, _) => (gpui_kit::Anchor::TopCenter, TOAST_GAP),
        (false, true) => (gpui_kit::Anchor::BottomCenter, TOAST_GAP),
        (false, false) => (gpui_kit::Anchor::BottomCenter, clear_bar),
    }
}

/// Toasts rise from the bottom edge, or the top while the desktop sheet is open.
fn place_toasts(cx: &mut gpui_kit::App) {
    if theme::mobile::is_compact(cx) {
        let player = match now_playing::has_content(cx) {
            true => now_playing::bar_height(cx),
            false => px(0.),
        };
        let keyboard = theme::mobile::keyboard(cx);
        let clearance = match keyboard > px(0.) {
            true => keyboard + TOAST_GAP,
            false => player + theme::mobile::bottom_chrome(cx) + TOAST_GAP,
        };
        theme::place_toasts(gpui_kit::Anchor::BottomCenter, clearance, cx);
        return;
    }
    let (bar_on_top, sheet_bar) = {
        let ui = &ConfigModel::global(cx).read(cx).config().ui;
        (
            ui.player_bar_position == config::PlayerBarPosition::Top,
            ui.fullscreen_use_player_bar,
        )
    };
    let sheet = Chrome::global(cx).read(cx).is_sheet_open();
    let (anchor, offset) = toast_spot(
        sheet,
        bar_on_top,
        sheet_bar,
        now_playing::bar_height(cx),
        components::style::chrome().pane_gap,
    );
    theme::place_toasts(anchor, offset, cx);
}

type AppliedTheme = (String, Option<config::CustomTheme>);

/// Render what the daemon's settings say, whichever layer set them; `applied` keeps a repaint from reapplying the theme.
fn follow_config(applied: &mut AppliedTheme, window: &mut Window, cx: &mut gpui_kit::App) {
    let settings = ConfigModel::global(cx).read(cx).config().clone();
    // Every transition in the app asks GPUI whether motion is reduced.
    let reduced = settings.ui.reduce_animations;
    if reduced != cx.reduce_motion() {
        cx.set_reduce_motion(reduced);
    }
    // Re-editing a custom theme keeps its name, so the colors are the key.
    let wanted = (
        settings.ui.theme.clone(),
        settings.ui.custom_themes.get(&settings.ui.theme).cloned(),
    );
    if wanted != *applied {
        *applied = wanted;
        theme::apply_config(&settings.ui, Some(window), cx);
    }
    place_toasts(cx);
}

/// What a page's contents depend on in the source list; a probe's answer changes none of it.
#[derive(Debug, Clone, PartialEq, Default)]
struct SourceIdentity {
    active: Option<String>,
    capabilities: api::SourceCapabilities,
    offline_reads: bool,
}

impl SourceIdentity {
    fn of(sources: &SourcesModel) -> Self {
        Self {
            active: sources.active().map(|source| source.id.clone()),
            capabilities: sources.capabilities(),
            offline_reads: sources.offline_reads(),
        }
    }
}

actions!(
    kopuz,
    [
        TogglePlayback,
        QuickSearch,
        Back,
        Forward,
        TogglePlaylistsPanel
    ]
);

/// Horizontal two-finger trackpad swipe detector for Back/Forward navigation.
#[derive(Default)]
struct SwipeNavigator {
    accum_x: f32,
    accum_y: f32,
    triggered: bool,
    last_event: Option<std::time::Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwipeNav {
    Back,
    Forward,
}

impl SwipeNavigator {
    const THRESHOLD: f32 = 64.0;
    const HORIZONTAL_RATIO: f32 = 1.6;
    const IDLE_RESET: std::time::Duration = std::time::Duration::from_millis(250);

    fn feed(&mut self, event: &gpui_kit::ScrollWheelEvent) -> Option<SwipeNav> {
        self.feed_at(event, std::time::Instant::now())
    }

    fn feed_at(
        &mut self,
        event: &gpui_kit::ScrollWheelEvent,
        now: std::time::Instant,
    ) -> Option<SwipeNav> {
        let gpui_kit::ScrollDelta::Pixels(delta) = event.delta else {
            return None;
        };
        let dx = f32::from(delta.x);
        let dy = f32::from(delta.y);
        match event.touch_phase {
            gpui_kit::TouchPhase::Started => {
                self.accum_x = 0.0;
                self.accum_y = 0.0;
                self.triggered = false;
                self.last_event = Some(now);
                None
            }
            gpui_kit::TouchPhase::Moved => {
                if self
                    .last_event
                    .is_some_and(|prev| now.saturating_duration_since(prev) > Self::IDLE_RESET)
                {
                    self.accum_x = 0.0;
                    self.accum_y = 0.0;
                    self.triggered = false;
                }
                self.last_event = Some(now);
                if self.triggered {
                    return None;
                }
                self.accum_x += dx;
                self.accum_y += dy;
                if self.accum_x.abs() >= Self::THRESHOLD
                    && self.accum_x.abs() > self.accum_y.abs() * Self::HORIZONTAL_RATIO
                {
                    self.triggered = true;
                    return Some(if self.accum_x > 0.0 {
                        SwipeNav::Back
                    } else {
                        SwipeNav::Forward
                    });
                }
                None
            }
            gpui_kit::TouchPhase::Ended | gpui_kit::TouchPhase::Cancelled => {
                self.accum_x = 0.0;
                self.accum_y = 0.0;
                self.triggered = true;
                self.last_event = Some(now);
                None
            }
        }
    }
}

pub struct Shell {
    router: Router,
    focus: FocusHandle,
    connection: Entity<Connection>,
    topbar: Entity<topbar::TopBar>,
    control_bar: Entity<topbar::ControlBar>,
    playlists_panel: Entity<playlists_panel::PlaylistsPanel>,
    player_bar: Entity<now_playing::NowPlaying>,
    side_panel: Entity<now_playing::NowPlaying>,
    playlists_slot: (Pixels, bool),
    side_panel_width: Pixels,
    fullscreen: Entity<now_playing::NowPlaying>,
    quick_search: Entity<palette::Palette>,
    mini_player: Entity<now_playing::NowPlaying>,
    overlays: Entity<overlays::Overlays>,
    first_run: Entity<onboarding::FirstRun>,
    // Up until the daemon first answers and setup's state is read; never again after.
    loader: Option<Entity<status::Loader>>,
    debug_overlay: Entity<debug_overlay::DebugOverlay>,
    snowfall: Option<Entity<crate::snow::Snowfall>>,
    // The theme these were applied for, so config edits reapply only on a change.
    applied_theme: AppliedTheme,
    // The titlebar the window was opened with; macOS and Windows can only change it by reopening.
    frame_mode: config::TitlebarMode,
    shown_artwork: Option<api::ArtworkRef>,
    was_playing: bool,
    system_ease: crate::system_ease::SystemEase,
    accent_ease: crate::accent_ease::AccentEase,
    // The route last drawn and the incoming page's fade, kept here so a cached page fades like a new one.
    page_key: String,
    page_fade: motion::Fade,
    page_leaving: Option<gpui_kit::AnyView>,
    dock_fade: motion::Fade,
    // The modal scrim, fading in under a dialog and out after it closes.
    scrim_fade: motion::Fade,
    // What the active source answers to, so only a real change throws the pages away.
    source: SourceIdentity,
    // The page drawn last, and the one a source switch is handing over from.
    shown: Option<gpui_kit::AnyView>,
    handover: Option<crate::handover::Handover>,
    phone_bar: bool,
    // The bar height and sheet state the toasts were last placed for.
    toasts_at: (Pixels, bool),
    // Painted bounds of `content_frame` so wheel events in its side margins forward into the page.
    page_frame_bounds: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>>,
    log_consent_open: bool,
    log_consent_saving: std::rc::Rc<std::cell::Cell<bool>>,
    swipe: SwipeNavigator,
    _heartbeat: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    /// Reports the heap and releases the covers no longer drawn, whether or not anything repainted.
    fn heartbeat(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let mut heartbeat = profile::Heartbeat::new();
            loop {
                cx.background_executor().timer(profile::HEARTBEAT).await;
                let swept = this.update_in(cx, |_, window, cx| {
                    heartbeat.report();
                    store::Residents::sweep(window, cx)
                });
                if swept.is_err() {
                    return;
                }
            }
        })
    }

    pub fn new(
        started: std::time::Instant,
        frame_mode: config::TitlebarMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connection = link::Link::connection(cx);
        let navigator = Navigator::global(cx);
        let chrome = Chrome::global(cx);
        let config = ConfigModel::global(cx);
        let sources = SourcesModel::global(cx);
        let first_run = cx.new(|cx| onboarding::FirstRun::new(window, cx));
        let playlists_panel = cx.new(|cx| playlists_panel::PlaylistsPanel::new(window, cx));
        let side_panel = cx.new(|cx| now_playing::NowPlaying::panel(window, cx));
        let playlists_slot = {
            let panel = playlists_panel.read(cx);
            (panel.width(), panel.is_open(cx))
        };
        let side_panel_width = side_panel.read(cx).panel_width();
        let booted = connection.read(cx).is_connected()
            && store::SetupModel::global(cx).read(cx).is_decided();

        let overlays = cx.new(|cx| overlays::Overlays::new(window, cx));
        window.set_background_appearance(store::layout(cx).interface.window_backdrop.appearance());
        let subscriptions = vec![
            // The banners are drawn in the shell's flow, so a change in them has to redraw it.
            cx.observe(&overlays, |_, _, cx| cx.notify()),
            // The panels size their own slots, so a drag or a toggle has to redraw the shell around them.
            cx.observe(&playlists_panel, |this, panel, cx| {
                let slot = {
                    let panel = panel.read(cx);
                    (panel.width(), panel.is_open(cx))
                };
                if this.playlists_slot != slot {
                    this.playlists_slot = slot;
                    cx.notify();
                }
            }),
            // The column notifies on every playhead tick; only its width matters here.
            cx.observe(&side_panel, |this, panel, cx| {
                let width = panel.read(cx).panel_width();
                if this.side_panel_width != width {
                    this.side_panel_width = width;
                    cx.notify();
                }
            }),
            // Unmounted, the guide's own notify has no ancestor to dirty, so it would never appear.
            cx.observe(&first_run, |_, _, cx| cx.notify()),
            cx.observe(&store::SetupModel::global(cx), |this, _, cx| this.boot(cx)),
            cx.observe(&connection, |this, _, cx| this.boot(cx)),
            cx.observe_in(&navigator, window, |this, _, window, cx| {
                if theme::mobile::is_touch(cx) {
                    window.focus(&this.focus, cx);
                }
                cx.notify();
            }),
            cx.observe(&chrome, |_, _, cx| cx.notify()),
            #[cfg(not(target_os = "android"))]
            cx.observe_in(&chrome, window, |_, _, window, cx| {
                crate::inhibit::sync_window(window, cx)
            }),
            #[cfg(not(target_os = "android"))]
            cx.observe_window_bounds(window, |_, window, cx| {
                crate::inhibit::sync_window(window, cx)
            }),
            #[cfg(not(target_os = "android"))]
            cx.observe_window_activation(window, |_, window, cx| {
                crate::inhibit::sync_window(window, cx);
                if store::layout(cx).interface.battery_saver {
                    cx.notify();
                }
            }),
            cx.observe(&PlayerModel::global(cx), |this, player, cx| {
                this.follow_phone_bar(cx);
                let state = player.read(cx);
                let playing = state.is_playing();
                let artwork = state.track().and_then(|track| track.artwork.clone());
                let playing_changed = playing != this.was_playing;
                this.was_playing = playing;
                if artwork != this.shown_artwork
                    || (playing_changed && store::layout(cx).interface.battery_saver)
                {
                    this.shown_artwork = artwork;
                    cx.notify();
                }
            }),
            // Pulled before the skip, so the cover's colours are in hand on the frame its track starts.
            cx.observe(&store::QueueModel::global(cx), |this, queue, cx| {
                this.follow_phone_bar(cx);
                let neighbours: Vec<api::ArtworkRef> = {
                    let queue = queue.read(cx);
                    let Some(at) = queue.position().map(|at| at as usize) else {
                        return;
                    };
                    [at.checked_sub(1), Some(at), at.checked_add(1)]
                        .into_iter()
                        .flatten()
                        .filter_map(|index| queue.items().get(index)?.artwork.clone())
                        .collect()
                };
                for artwork in &neighbours {
                    store::palette::warm(artwork, cx);
                }
            }),
            cx.observe_in(&config, window, |this, _, window, cx| {
                follow_config(&mut this.applied_theme, window, cx);
                this.follow_frame(window, cx);
                cx.notify();
            }),
            // The skin sizes the player bar, which the toasts have to clear; the rest moves the panes.
            cx.observe_in(
                &store::LayoutModel::global(cx),
                window,
                |_, _, window, cx| {
                    window.set_background_appearance(
                        store::layout(cx).interface.window_backdrop.appearance(),
                    );
                    place_toasts(cx);
                    cx.notify();
                },
            ),
            cx.observe_global::<theme::mobile::Mobile>(|_, cx| {
                place_toasts(cx);
                cx.notify();
            }),
            // Held from the ask, not the answer: the queue and the mix change before the source list does.
            cx.subscribe(&sources, |this, _, _: &store::SwitchStarted, cx| {
                this.hand_over(true, cx);
                cx.notify();
            }),
            // A source switch makes every page's contents wrong, so none are kept; the shown one is held.
            cx.observe(&sources, |this, sources, cx| {
                let now = SourceIdentity::of(sources.read(cx));
                if now != this.source {
                    this.source = now;
                    // A second change mid-handover would hand over from the half-loaded page, so the first one is kept.
                    match this.handover.as_mut() {
                        Some(handover) => {
                            handover.restart();
                            this.router.clear();
                        }
                        None => this.hand_over(false, cx),
                    }
                }
                cx.notify();
            }),
        ];

        // The window opens after the config has usually loaded, so the observer above may never fire for it.
        let mut applied_theme = AppliedTheme::default();
        follow_config(&mut applied_theme, window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Overlays owns the notices channel now, so the bar only has to hold the cluster.
        let topbar = cx.new(|cx| topbar::TopBar::new(window, cx));
        let cluster = cx.new(|cx| status::StatusCluster::new(window, cx));
        topbar.update(cx, |bar, cx| {
            bar.set_activity(Some(cluster.clone().into()), cx)
        });
        if theme::mobile::is_compact(cx) {
            let entries: topbar::phone::MenuEntries = std::rc::Rc::new(
                move |menu: gpui_kit::component::menu::PopupMenu, cx: &gpui_kit::App| {
                    status::StatusCluster::phone_entries(&cluster, menu, cx)
                },
            );
            topbar.update(cx, |bar, cx| bar.set_phone_entries(Some(entries), cx));
        }
        let control_bar = cx.new(|cx| topbar::ControlBar::new(topbar.clone(), cx));
        Self {
            router: Router::default(),
            focus,
            connection,
            topbar,
            control_bar,
            playlists_panel,
            player_bar: cx.new(|cx| now_playing::NowPlaying::bar(window, cx)),
            side_panel,
            playlists_slot,
            side_panel_width,
            fullscreen: cx.new(|cx| now_playing::NowPlaying::sheet(window, cx)),
            quick_search: cx.new(|cx| palette::Palette::new(window, cx)),
            mini_player: cx.new(|cx| now_playing::NowPlaying::mini(window, cx)),
            overlays,
            first_run,
            // The window often opens after both answers are in, when no observer would fire again.
            loader: (!booted).then(|| cx.new(|cx| status::Loader::new(started, cx))),
            debug_overlay: cx.new(|cx| debug_overlay::DebugOverlay::new(window, cx)),
            snowfall: None,
            applied_theme,
            frame_mode,
            shown_artwork: None,
            was_playing: PlayerModel::global(cx).read(cx).is_playing(),
            system_ease: Default::default(),
            accent_ease: Default::default(),
            page_key: String::new(),
            page_fade: motion::Fade::hidden(),
            page_leaving: None,
            dock_fade: motion::Fade::hidden(),
            scrim_fade: motion::Fade::hidden(),
            source: SourceIdentity::of(sources.read(cx)),
            shown: None,
            handover: None,
            phone_bar: now_playing::has_content(cx),
            toasts_at: (px(0.), false),
            page_frame_bounds: std::rc::Rc::new(std::cell::Cell::new(gpui_kit::Bounds::default())),
            log_consent_open: false,
            log_consent_saving: std::rc::Rc::default(),
            swipe: SwipeNavigator::default(),
            _heartbeat: Self::heartbeat(window, cx),
            _subscriptions: subscriptions,
        }
    }

    /// A phone draws the player bar only with a track loaded or queued: when that flips, the body
    /// gains or loses the bar's row and the toasts move with it. Desktop always has the bar.
    fn follow_phone_bar(&mut self, cx: &mut Context<Self>) {
        if !theme::mobile::is_compact(cx) {
            return;
        }
        let shown = now_playing::has_content(cx);
        if shown != self.phone_bar {
            self.phone_bar = shown;
            place_toasts(cx);
            cx.notify();
        }
    }

    /// Put up the launch's snow when it is due, and take it down once the last flake has landed.
    fn follow_snow(&mut self, cx: &mut Context<Self>) {
        match &self.snowfall {
            Some(snowfall) if snowfall.read(cx).is_over() => self.snowfall = None,
            None if crate::snow::due(cx) => {
                self.snowfall = Some(cx.new(|cx| crate::snow::Snowfall::new(cx)));
            }
            _ => {}
        }
    }

    /// Give the window the titlebar the settings now ask for: Linux redecorates in place, the others reopen it.
    fn follow_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = topbar::frame::mode(cx);
        if mode == self.frame_mode {
            return;
        }
        let reopen = topbar::frame::transparent_titlebar(mode)
            != topbar::frame::transparent_titlebar(self.frame_mode);
        tracing::info!(?mode, reopen, "the titlebar setting changed");
        self.frame_mode = mode;
        // Android has one full-screen window and no titlebar to redecorate or reopen.
        if cfg!(target_os = "android") {
            return;
        }
        if cfg!(target_os = "linux") {
            window.request_decorations(topbar::frame::decorations(mode));
            return;
        }
        if !reopen {
            return;
        }
        let bounds = window.window_bounds();
        let leaving = window.window_handle();
        // The new window opens before the old one closes, so the app never sees its last window go.
        cx.defer(move |cx| {
            crate::open_main_window(std::time::Instant::now(), Some(bounds), cx);
            if let Err(error) = leaving.update(cx, |_, window, _| window.remove_window()) {
                tracing::warn!(%error, "could not close the window being replaced");
            }
        });
    }

    /// The first answer is in: the loader goes for good, and a later disconnect is the banner's.
    fn boot(&mut self, cx: &mut Context<Self>) {
        let connected = self.connection.read(cx).is_connected();
        let decided = store::SetupModel::global(cx).read(cx).is_decided();
        if self.loader.is_some() && connected && decided {
            self.loader = None;
            status::release_logo(cx);
        }
        cx.notify();
    }

    pub fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx));
    }

    pub fn toggle_quick_search(&mut self, cx: &mut Context<Self>) {
        Chrome::global(cx).update(cx, |chrome, cx| {
            let open = chrome.is_quick_search_open();
            chrome.set_quick_search(!open, cx);
        });
    }

    /// The tail of one Escape chain: close the innermost layer, else hand focus back to the Shell, and on a phone walk back.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The mini window is the innermost thing the Shell can see, and it is a window, not a flag.
        if now_playing::mini_is_open(cx) {
            now_playing::close_mini(cx);
            return;
        }
        let closed = Chrome::global(cx).update(cx, |chrome, cx| {
            if chrome.is_quick_search_open() {
                chrome.set_quick_search(false, cx);
            } else if chrome.is_mini() {
                chrome.set_mini(false, cx);
            } else if chrome.is_sheet_open() {
                chrome.set_sheet(false, cx);
            } else if chrome.panel().is_some() {
                chrome.set_panel(None, cx);
            } else {
                return false;
            }
            true
        });
        if closed {
            return;
        }
        window.focus(&self.focus, cx);
        if !theme::mobile::is_touch(cx) {
            return;
        }
        if Navigator::global(cx).read(cx).can_go_back() {
            self.go_back(cx);
        } else {
            theme::mobile::minimize(cx);
        }
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        Navigator::global(cx).update(cx, |navigator, cx| navigator.go_back(cx));
    }

    /// Freeze the page on screen and hold it over a fresh one; `awaiting` while the switch is still in flight.
    fn hand_over(&mut self, awaiting: bool, cx: &mut Context<Self>) {
        if self.handover.is_some() {
            return;
        }
        // A kept page is its own replacement: held over itself it would draw twice, every id in it doubled.
        let shown = self
            .shown
            .clone()
            .filter(|shown| !self.router.survives_switch(shown));
        if let Some(shown) = shown {
            self.router.freeze(&shown, cx);
            self.handover = Some(crate::handover::Handover::new(shown, awaiting));
        }
        self.router.clear();
    }

    /// Across a source switch, the old page over the new one until the new one has something to show.
    fn handover_layer(
        &mut self,
        page: gpui_kit::AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some(handover) = self.handover.as_mut() else {
            return page;
        };
        let Some(frame) = handover.frame(window, cx) else {
            self.handover = None;
            return page;
        };
        div()
            .size_full()
            .relative()
            .child(div().size_full().opacity(frame.arriving).child(page))
            .children(frame.leaving.map(|leaving| {
                div()
                    .absolute()
                    .inset_0()
                    .opacity(1. - frame.arriving)
                    .child(leaving)
            }))
            // The held page answers for the old source, and the new one is not up yet, so neither takes a click.
            .child(div().absolute().inset_0().occlude())
            .into_any_element()
    }

    /// The routed page, fading and rising into place over the one it replaces, which fades out under it.
    fn page_layer(
        &mut self,
        key: String,
        page: gpui_kit::AnyView,
        previous: Option<gpui_kit::AnyView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        if key != self.page_key {
            self.page_key = key;
            self.page_fade = motion::Fade::hidden();
            self.page_leaving =
                previous.filter(|previous| previous.entity_id() != page.entity_id());
        }
        let shown = self.page_fade.sample(true, motion::FAST, window, cx);
        if shown >= 1. {
            self.page_leaving = None;
            return page
                .cached(gpui_kit::StyleRefinement::default().size_full())
                .into_any_element();
        }
        div()
            .size_full()
            .relative()
            // Without the old page under it, the first frame of the fade would be an empty window.
            .children(self.page_leaving.clone().map(|leaving| {
                div()
                    .absolute()
                    .inset_0()
                    .opacity(1. - shown)
                    .child(leaving)
            }))
            .child(
                div()
                    .size_full()
                    .relative()
                    .top(motion::RISE * (1. - shown))
                    .opacity(shown)
                    .child(page),
            )
            .into_any_element()
    }

    /// `bg-black/80` under the dialogs, black being the theme's background, fading rather than cutting in and out.
    fn dialog_scrim(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        use gpui_kit::component::WindowExt as _;
        let open = window.has_active_dialog(cx);
        let shown = self.scrim_fade.sample(open, motion::FAST, window, cx);
        (shown > 0.).then(|| {
            div()
                .absolute()
                .inset_0()
                .bg(cx.theme().background.opacity(MODAL_SCRIM * shown))
                .into_any_element()
        })
    }

    /// A phone's body, top to bottom: the slim header, the page, the player bar and the tab bar.
    /// The header and the tab bar reach into the safe areas above and below; the rest keeps clear of the sides.
    /// While the soft keyboard is up the two bars give way to it, so what is typed into stays in view.
    /// A tablet has no tab bar: its rail runs down the left edge beside all of it.
    fn phone_body(
        &mut self,
        page: gpui_kit::AnyElement,
        banners: gpui_kit::AnyElement,
        show_player_bar: bool,
        panel_open: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let insets = theme::mobile::safe_insets(cx);
        let tablet = theme::mobile::is_tablet(cx);
        // The rail keeps clear of the left edge on a tablet, so what sits beside it need not.
        let lead = match tablet {
            true => px(0.),
            false => insets.left,
        };
        let player_height = now_playing::bar_height(cx);
        let keyboard = theme::mobile::keyboard(cx);
        let typing = keyboard > px(0.);
        let show_player_bar = show_player_bar && now_playing::has_content(cx) && !typing;
        let column = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.topbar.clone())
            .child(banners)
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .pl(lead)
                    .pr(insets.right)
                    .child(topbar::content_frame(cx).h_full().child(page))
                    .when(panel_open, |area| {
                        area.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(window_backdrop_color(cx))
                                .child(self.side_panel.clone()),
                        )
                    })
                    .child(self.overlays.clone())
                    .child(self.debug_overlay.clone()),
            )
            .when(show_player_bar, |body| {
                body.child(
                    div()
                        .w_full()
                        .h(player_height)
                        .flex_shrink_0()
                        .pl(lead)
                        .pr(insets.right)
                        .child(self.player_bar.clone()),
                )
            })
            .map(|body| match (typing, tablet) {
                (true, _) => body.child(div().w_full().h(keyboard).flex_shrink_0()),
                (false, false) => body.child(topbar::phone::tab_bar(cx)),
                // No tab bar to sit on the gesture bar, so the column keeps clear of it itself.
                (false, true) => body.child(div().w_full().h(insets.bottom).flex_shrink_0()),
            });
        match tablet {
            true => h_flex()
                .size_full()
                .child(topbar::phone::side_rail(cx))
                .child(column)
                .into_any_element(),
            false => column.size_full().into_any_element(),
        }
    }

    /// The guide alone: no bars, panels or player, and no "Shell" context, so no shortcut navigates away.
    fn render_first_run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let banners = self
            .overlays
            .update(cx, |overlays, cx| overlays.banners(window, cx));
        components::focus::watch(div())
            .size_full()
            .track_focus(&self.focus)
            .key_context("FirstRun")
            .on_scroll_wheel(|event, _, _| components::scroll::saw_wheel(event))
            .bg(shell_background(cx))
            .text_color(cx.theme().foreground)
            .when(theme::mobile::is_touch(cx), |shell| {
                shell.child(components::phone::touch_gestures())
            })
            .child(
                safe_area(v_flex(), cx)
                    .size_full()
                    .relative()
                    .child(banners)
                    .child(
                        div()
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.first_run.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .h((theme::mobile::keyboard(cx)
                                - theme::mobile::safe_insets(cx).bottom)
                                .max(px(0.))),
                    )
                    .child(self.overlays.clone()),
            )
            .children(self.dialog_scrim(window, cx))
            .children(Root::render_dialog_layer(window, cx))
            .children(Root::render_sheet_layer(window, cx))
            .children(Root::render_notification_layer(window, cx))
            .into_any_element()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _rebuild = profile::Rebuild::new();
        let spot = (
            now_playing::bar_height(cx),
            Chrome::global(cx).read(cx).is_sheet_open() && !theme::mobile::is_compact(cx),
        );
        if spot != self.toasts_at {
            self.toasts_at = spot;
            place_toasts(cx);
        }
        // Cover-derived themes follow the playing cover, which changes without the config changing.
        if theme::is_dynamic(&self.applied_theme.0) {
            self.system_ease.follow(&self.applied_theme.0, window, cx);
        } else {
            // Picking a cover-derived theme again snaps to its scheme, as picking any theme does.
            self.system_ease = Default::default();
        }
        self.accent_ease.follow(window, cx);
        if let Some(loader) = self.loader.clone() {
            let loader = safe_area(div(), cx)
                .size_full()
                .child(loader)
                .children(Root::render_notification_layer(window, cx))
                .into_any_element();
            return framed(loader, true, false, window, cx);
        }
        if store::SetupModel::global(cx).read(cx).showing() {
            let first_run = self.render_first_run(window, cx);
            return framed(first_run, true, false, window, cx);
        }
        self.maybe_prompt_log_consent(window, cx);
        self.follow_snow(cx);
        // The guide's focused button leaves with it, and with nothing focused no shortcut fires.
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let connected = self.connection.read(cx).is_connected();
        let nav_left = components::skin::nav_position(store::layout(cx).nav.position)
            == store::layout::NavPosition::Left;
        let playlists = self.playlists_panel.read(cx);
        let playlists_open = playlists.is_open(cx) && connected;
        let playlists_width = playlists.width();
        let in_rail = nav_left && playlists_open;
        self.playlists_panel
            .update(cx, |panel, cx| panel.set_merged(nav_left, cx));
        let rail = in_rail.then(|| gpui_kit::AnyView::from(self.playlists_panel.clone()));
        self.topbar.update(cx, |bar, cx| bar.set_rail(rail, cx));
        let chrome = Chrome::global(cx).read(cx);
        // The sheet is a full-window overlay, not a body state: its hero cover flies out of the
        // bar's own cover slot, so the bar has to still be there underneath it.
        let sheet_open = chrome.is_sheet_open() || self.fullscreen.read(cx).sheet_visible();
        // A disconnect outranks compact: a mini player with nothing behind it would keep showing
        // the last track it saw, with no way to learn the daemon had gone.
        let compact = chrome.is_compact() && connected;
        let rtl = i18n::is_rtl();
        let chrome_metrics = components::style::chrome();
        let controls_on_top = self.topbar.read(cx).controls_on_top();
        let rail_hidden = controls_on_top && store::layout(cx).nav.rail_hidden;
        let rail_bar = (nav_left && !rail_hidden).then(|| {
            gpui_kit::AnyView::from(self.topbar.clone()).cached(
                gpui_kit::StyleRefinement::default()
                    .h_full()
                    .w(chrome_metrics.rail_width)
                    .flex_shrink_0(),
            )
        });
        let top_bar = (!nav_left).then(|| {
            gpui_kit::AnyView::from(self.topbar.clone()).cached(
                gpui_kit::StyleRefinement::default()
                    .w_full()
                    .h(chrome_metrics.bar_height)
                    .flex_shrink_0(),
            )
        });
        let panel_open = chrome.panel().is_some();
        let quick_search_shown =
            chrome.is_quick_search_open() || self.quick_search.read(cx).is_visible();
        // The docked column is drag-resizable, so it owns the slot's width.
        let panel_width = self.side_panel.read(cx).panel_width();
        let dock = self
            .dock_fade
            .sample(panel_open && connected, motion::MEDIUM, window, cx);
        let show_player_bar = connected && !compact;
        let player_at_top = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .player_bar_position
            == config::PlayerBarPosition::Top;
        let route = Navigator::global(cx).read(cx).current().clone();
        let route_key = route.key();
        // A leaving cached page keeps its focus handle alive off-screen, starving Shell shortcuts until focus returns.
        if !self.page_key.is_empty() && route_key != self.page_key {
            window.focus(&self.focus, cx);
        }
        let page = self.router.page(&route, window, cx);
        let previous = self.shown.replace(page.clone());
        let page = self.page_layer(route_key, page, previous, window, cx);
        let page = self.handover_layer(page, window, cx);
        let banners = match compact {
            true => div().into_any_element(),
            false => self
                .overlays
                .update(cx, |overlays, cx| overlays.banners(window, cx)),
        };
        // A skin with rounded panes sets the page and the side panel apart as tonal cards.
        let skin = components::style::chrome();
        let paned = skin.pane_radius > px(0.);
        let card = |pane: gpui_kit::Div| match paned {
            true => pane
                .rounded(skin.pane_radius)
                .overflow_hidden()
                .bg(components::style::white(PANE_TINT, cx)),
            false => pane,
        };

        // What is left beside the rail, the pane gaps included, is what the columns and the page share.
        let rail_room = match nav_left && !rail_hidden {
            true => chrome_metrics.rail_width,
            false => gpui_kit::px(0.),
        };
        let gaps = |columns: usize| match paned {
            true => pane_gaps(skin.pane_gap, columns, nav_left),
            false => gpui_kit::px(0.),
        };
        let rail_column = usize::from(nav_left && !rail_hidden);
        // Docked beside a page that would fall under its floor, the queue floats over the page edge instead.
        let queue_floats =
            window.viewport_size().width - rail_room - gaps(rail_column + 2) - panel_width
                < PAGE_FLOOR;
        let queue_docked = panel_open && connected && !queue_floats;
        let playlists_fit = playlists_fit(
            window.viewport_size().width
                - rail_room
                - gaps(rail_column + 2 + usize::from(queue_docked)),
            playlists_width,
            queue_docked.then_some(panel_width),
        );
        let playlists_side = store::layout(cx).panel.side;
        let queue_side = store::layout(cx).interface.queue_side;
        let playlists_column = (playlists_open && !in_rail && playlists_fit).then(|| {
            div()
                .w(playlists_width)
                .flex_shrink_0()
                .child(
                    gpui_kit::AnyView::from(self.playlists_panel.clone())
                        .cached(gpui_kit::StyleRefinement::default().size_full()),
                )
                .into_any_element()
        });
        let queue_column = (dock > 0. && !queue_floats).then(|| {
            card(div())
                .flex_shrink_0()
                .overflow_hidden()
                .w(panel_width * dock)
                .opacity(dock)
                .child(
                    gpui_kit::AnyView::from(self.side_panel.clone())
                        .cached(gpui_kit::StyleRefinement::default().w(panel_width).h_full()),
                )
                .into_any_element()
        });
        let queue_overlay = (dock > 0. && queue_floats).then(|| {
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                            Chrome::global(cx).update(cx, |chrome, cx| chrome.set_panel(None, cx));
                        })
                        .bg(components::style::black(MODAL_SCRIM * dock, cx)),
                )
                .child(
                    card(div())
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .occlude()
                        .map(|panel| match queue_side {
                            Side::Left => panel.left_0(),
                            Side::Right => panel.right_0(),
                        })
                        .w(panel_width)
                        .max_w_full()
                        .overflow_hidden()
                        .opacity(dock)
                        .bg(window_backdrop_color(cx))
                        .child(
                            gpui_kit::AnyView::from(self.side_panel.clone())
                                .cached(gpui_kit::StyleRefinement::default().size_full()),
                        ),
                )
                .into_any_element()
        });
        let (playlists_left, playlists_right) = match playlists_side {
            Side::Left => (playlists_column, None),
            Side::Right => (None, playlists_column),
        };
        let (queue_left, queue_right) = match queue_side {
            Side::Left => (queue_column, None),
            Side::Right => (None, queue_column),
        };
        // Compact swaps the body and nothing else. It used to return early, above the key context
        // and the dialog, sheet and notification layers, so the mini player had no shortcuts, no
        // toasts and no dialogs — and, being above the `connected` check, went on showing the last
        // track forever when the daemon went away.
        let body = if compact {
            self.mini_player.clone().into_any_element()
        } else if theme::mobile::is_compact(cx) {
            self.phone_body(page, banners, show_player_bar, panel_open && connected, cx)
        } else {
            v_flex()
                .size_full()
                .w_full()
                .when(controls_on_top, |body| {
                    body.child(
                        gpui_kit::AnyView::from(self.control_bar.clone()).cached(
                            gpui_kit::StyleRefinement::default()
                                .w_full()
                                .h(chrome_metrics.bar_height)
                                .flex_shrink_0(),
                        ),
                    )
                })
                .children(top_bar)
                .when(show_player_bar && player_at_top, |body| {
                    let bar_height = now_playing::bar_height(cx)
                        + if paned { skin.pane_gap * 2. } else { px(0.) };
                    body.child(
                        gpui_kit::AnyView::from(self.player_bar.clone()).cached(
                            gpui_kit::StyleRefinement::default()
                                .w_full()
                                .h(bar_height)
                                .flex_shrink_0(),
                        ),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        // Right to left puts the rail and the panel on the right, the side panel on the left.
                        .when(rtl, |body| body.flex_row_reverse())
                        .when(paned, |body| {
                            body.gap(skin.pane_gap)
                                .pt(skin.pane_gap)
                                .pr(skin.pane_gap * 1.5)
                                .when(!nav_left, |body| body.pl(skin.pane_gap * 1.5))
                        })
                        .children(rail_bar)
                        .children(playlists_left)
                        .children(queue_left)
                        .child(
                            card(v_flex())
                                .h_full()
                                .flex_1()
                                .min_w_0()
                                .relative()
                                // The banners push the page down; a disconnect dims it rather than
                                // replacing the window, so what was on screen stays on screen.
                                .child(banners)
                                .child(page_viewport(page, self.page_frame_bounds.clone(), cx))
                                .children(queue_overlay)
                                .child(self.overlays.clone())
                                .child(self.debug_overlay.clone()),
                        )
                        .children(queue_right)
                        .children(playlists_right),
                )
                .when(show_player_bar && !player_at_top, |window_body| {
                    let bar_height = now_playing::bar_height(cx)
                        + if paned { skin.pane_gap * 2. } else { px(0.) };
                    window_body.child(
                        gpui_kit::AnyView::from(self.player_bar.clone()).cached(
                            gpui_kit::StyleRefinement::default()
                                .w_full()
                                .h(bar_height)
                                .flex_shrink_0(),
                        ),
                    )
                })
                .into_any_element()
        };

        let backdrop = match compact {
            true => None,
            false => crate::backdrop::layer(window, cx),
        };
        let backed = backdrop.is_some();
        let shell = components::focus::watch(topbar::mouse_history(div()))
            .size_full()
            .track_focus(&self.focus)
            .key_context("Shell")
            .on_action(cx.listener(|this, _: &TogglePlayback, window, cx| {
                use gpui_kit::component::WindowExt as _;
                let elsewhere = window
                    .focused(cx)
                    .is_some_and(|focused| focused != this.focus);
                let covered = window.has_active_dialog(cx);
                if covered || (elsewhere && components::focus::keyboard(cx)) {
                    cx.propagate();
                    return;
                }
                this.toggle_playback(cx);
            }))
            .on_action(cx.listener(|this, _: &QuickSearch, _, cx| this.toggle_quick_search(cx)))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|_, _: &Forward, _, cx| {
                Navigator::global(cx).update(cx, |navigator, cx| navigator.go_forward(cx));
            }))
            .on_action(cx.listener(|_, _: &TogglePlaylistsPanel, _, cx| {
                playlists_panel::toggle(cx);
            }))
            .on_action(
                cx.listener(|this, _: &debug_overlay::ToggleDebugOverlay, _, cx| {
                    this.debug_overlay
                        .update(cx, |overlay, cx| overlay.toggle(cx));
                }),
            )
            .on_scroll_wheel(
                cx.listener(|this, event: &gpui_kit::ScrollWheelEvent, _, cx| {
                    components::scroll::saw_wheel(event);
                    if theme::mobile::is_touch(cx) {
                        return;
                    }
                    match this.swipe.feed(event) {
                        Some(SwipeNav::Back) => this.go_back(cx),
                        Some(SwipeNav::Forward) => {
                            Navigator::global(cx)
                                .update(cx, |navigator, cx| navigator.go_forward(cx));
                        }
                        None => {}
                    }
                }),
            )
            .bg(shell_background(cx))
            .text_color(cx.theme().foreground)
            .when(theme::mobile::is_touch(cx), |shell| {
                shell.child(components::phone::touch_gestures())
            })
            .children(backdrop)
            .child(body)
            .when(sheet_open && connected && !compact, |shell| {
                shell.child(div().absolute().inset_0().child(self.fullscreen.clone()))
            })
            .when(quick_search_shown && !compact, |shell| {
                shell.child(self.quick_search.clone())
            })
            .children(self.snowfall.clone())
            .children(self.dialog_scrim(window, cx))
            .children(Root::render_dialog_layer(window, cx))
            .children(Root::render_sheet_layer(window, cx))
            .children(Root::render_notification_layer(window, cx))
            .into_any_element();
        framed(shell, compact, backed, window, cx)
    }
}

impl Shell {
    /// Prompt once after launch or update when the user has not chosen a log-collection preference yet.
    fn maybe_prompt_log_consent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if self.log_consent_open || !self.connection.read(cx).is_connected() {
            return;
        }
        let config = ConfigModel::global(cx).read(cx);
        if !config.is_loaded() || config.is_saving() {
            return;
        }
        if config.config().system.log_collection_enabled.is_some()
            || config.is_locked("log_collection_enabled")
        {
            return;
        }
        if window.has_active_dialog(cx) {
            return;
        }
        self.log_consent_open = true;
        let saving = self.log_consent_saving.clone();
        let shell = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            open_log_consent_dialog(shell, saving, window, cx);
        });
    }
}

fn save_log_consent(
    enabled: bool,
    shell: gpui_kit::WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    use gpui_kit::component::WindowExt as _;
    let started = shell
        .update(cx, |this, cx| {
            if !this.log_consent_open || this.log_consent_saving.get() {
                return false;
            }
            this.log_consent_saving.set(true);
            cx.notify();
            true
        })
        .unwrap_or(false);
    if !started {
        return;
    }
    let edit =
        config::SettingsEdit::System(config::SystemEdit::LogCollectionEnabled(Some(enabled)));
    let call =
        link::Link::global(cx).call(move |api| async move { api.edit_config(vec![edit]).await });
    window
        .spawn(cx, async move |cx| match call.await {
            Ok(report) => {
                let outcome = report.outcomes.first().cloned();
                let settled = matches!(
                    outcome,
                    Some(api::EditOutcome::Applied | api::EditOutcome::Locked)
                );
                let _ = cx.update(|window, cx| {
                    ConfigModel::global(cx).update(cx, |model, cx| model.adopt(report.view, cx));
                    let should_close = shell
                        .update(cx, |this, cx| {
                            this.log_consent_saving.set(false);
                            let was_open = this.log_consent_open;
                            if settled {
                                this.log_consent_open = false;
                            }
                            cx.notify();
                            settled && was_open
                        })
                        .unwrap_or(false);
                    if should_close {
                        window.close_dialog(cx);
                    } else if let Some(api::EditOutcome::Invalid { reason }) = outcome {
                        store::Notices::error(reason, cx);
                    }
                });
            }
            Err(error) => {
                let _ = cx.update(|_, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        this.log_consent_saving.set(false);
                        cx.notify();
                    });
                    store::Notices::failed(&error, cx);
                });
            }
        })
        .detach();
}

fn open_log_consent_dialog(
    shell: gpui_kit::WeakEntity<Shell>,
    saving: std::rc::Rc<std::cell::Cell<bool>>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    use components::format::t;
    use gpui_kit::component::Disableable as _;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
    use gpui_kit::component::dialog::{DialogDescription, DialogFooter};

    window.open_dialog(cx, move |dialog, window, cx| {
        let viewport = window.viewport_size();
        let width = components::dialogs::DialogSize::Form
            .width()
            .min((viewport.width - px(32.)).max(px(0.)));
        let top = if components::phone::is_compact(cx) {
            theme::mobile::safe_insets(cx).top + px(16.)
        } else {
            ((viewport.height - px(260.)) * 0.42).max(px(72.))
        };
        let saving = saving.get();
        let shell_decline = shell.clone();
        let shell_accept = shell.clone();
        let shell_close = shell.clone();
        dialog
            .title(t("log_collection_prompt_title"))
            .close_button(false)
            .overlay_closable(false)
            .margin_top(top)
            .w(width)
            .on_close(move |_, _, cx| {
                let _ = shell_close.update(cx, |this, cx| {
                    this.log_consent_open = false;
                    this.log_consent_saving.set(false);
                    cx.notify();
                });
            })
            .child(DialogDescription::new().child(t("log_collection_prompt_body")))
            .footer(
                DialogFooter::new()
                    .gap_2()
                    .child(components::phone::touch_height(
                        Button::new("log-consent-decline")
                            .label(t("log_collection_keep_disabled"))
                            .disabled(saving)
                            .on_click(move |_, window, cx| {
                                save_log_consent(false, shell_decline.clone(), window, cx);
                            }),
                        cx,
                    ))
                    .child(components::phone::touch_height(
                        Button::new("log-consent-accept")
                            .with_variant(ButtonVariant::Primary)
                            .label(t("log_collection_enable"))
                            .disabled(saving)
                            .on_click(move |_, window, cx| {
                                save_log_consent(true, shell_accept.clone(), window, cx);
                            }),
                        cx,
                    )),
            )
    });
}

/// Wraps `content_frame(cx)` so wheel events in the empty side margins outside
/// a centred page still scroll the page column.
fn page_viewport(
    page: gpui_kit::AnyElement,
    frame_bounds: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>>,
    cx: &gpui_kit::App,
) -> gpui_kit::Div {
    let measure = frame_bounds.clone();
    div()
        .w_full()
        .flex_1()
        .min_h_0()
        .on_scroll_wheel(move |event: &gpui_kit::ScrollWheelEvent, window, cx| {
            let bounds = frame_bounds.get();
            if bounds.size.width <= px(0.) {
                return;
            }
            if event.position.x >= bounds.left() && event.position.x <= bounds.right() {
                return;
            }
            let original_position = event.position;
            let mut forwarded = event.clone();
            forwarded.position.x = bounds.center().x;
            cx.stop_propagation();
            window.defer(cx, move |window, cx| {
                window.dispatch_event(gpui_kit::PlatformInput::ScrollWheel(forwarded), cx);
                // Restore the real pointer position so hover hit testing does not stick on a centred row.
                window.dispatch_event(
                    gpui_kit::PlatformInput::MouseMove(gpui_kit::MouseMoveEvent {
                        position: original_position,
                        ..Default::default()
                    }),
                    cx,
                );
            });
        })
        .child(
            topbar::content_frame(cx)
                .h_full()
                .relative()
                .child(page)
                .child(
                    gpui_kit::canvas(move |bounds, _, _| measure.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                ),
        )
}

/// `content` kept out of the status bar, the cutout and the gesture bar on a phone; unchanged on desktop.
fn safe_area(content: gpui_kit::Div, cx: &gpui_kit::App) -> gpui_kit::Div {
    if !theme::mobile::is_compact(cx) {
        return content;
    }
    let insets = theme::mobile::safe_insets(cx);
    content
        .pt(insets.top)
        .pb(insets.bottom)
        .pl(insets.left)
        .pr(insets.right)
}

fn window_backdrop_color(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    let opacity = store::layout(cx).interface.window_backdrop.opacity();
    cx.theme().background.opacity(opacity)
}

/// What the shell paints itself: nothing under a see-through backdrop, which its frame washes.
fn shell_background(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    match store::layout(cx).interface.window_backdrop {
        store::layout::WindowBackdrop::Opaque => cx.theme().background,
        _ => cx.theme().transparent,
    }
}

/// `content` inside the window's frame: the app-drawn titlebar above it and the resize edges around it; `bare` is a screen without the top bar to move the window by, and `backed` one that draws its own backdrop.
fn framed(
    content: gpui_kit::AnyElement,
    bare: bool,
    backed: bool,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> gpui_kit::AnyElement {
    let titlebar = topbar::frame::titlebar(window, cx);
    let handles = topbar::frame::resize_handles(window);
    let drag = topbar::frame::traffic_lights(window, cx)
        .filter(|_| bare)
        .map(|_| {
            topbar::frame::drag_region("window-drag", window, cx)
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(components::style::chrome().bar_height)
                .occlude()
        });
    let iface = &store::layout(cx).interface;
    let backdrop_mode = iface.window_backdrop;
    let corners = iface.window_corners;
    let root_bg = window_backdrop_color(cx);
    let backed = backed && backdrop_mode != store::layout::WindowBackdrop::Opaque;
    let round_corners = !window.is_maximized()
        && !window.is_fullscreen()
        && corners == store::layout::WindowCorners::Rounded;
    if titlebar.is_none()
        && handles.is_none()
        && drag.is_none()
        && !round_corners
        && backdrop_mode == store::layout::WindowBackdrop::Opaque
    {
        return content;
    }
    v_flex()
        .size_full()
        .relative()
        .when(!backed, |frame| frame.bg(root_bg))
        .when(round_corners, |frame| {
            frame
                .rounded(components::style::radius_xl())
                .overflow_hidden()
        })
        .children(titlebar.map(|bar| {
            match backed {
                true => div()
                    .w_full()
                    .flex_shrink_0()
                    .bg(root_bg)
                    .child(bar)
                    .into_any_element(),
                false => bar,
            }
        }))
        .child(div().relative().w_full().flex_1().min_h_0().child(content))
        .children(drag)
        .children(handles)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::px;

    #[test]
    fn a_wide_window_keeps_the_playlists_beside_the_queue() {
        assert!(playlists_fit(px(1400.), px(260.), Some(px(320.))));
    }

    #[test]
    fn horizontal_trackpad_swipe_navigates_back_and_forward_once_per_gesture() {
        let mut swipe = SwipeNavigator::default();
        let make = |phase, dx: f32, dy: f32| gpui_kit::ScrollWheelEvent {
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(dx), px(dy))),
            touch_phase: phase,
            ..Default::default()
        };
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Started, 0., 0.)),
            None
        );
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Moved, 40., 2.)),
            None
        );
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Moved, 30., 2.)),
            Some(SwipeNav::Back)
        );
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Moved, 50., 0.)),
            None
        );
        assert_eq!(swipe.feed(&make(gpui_kit::TouchPhase::Ended, 0., 0.)), None);
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Started, 0., 0.)),
            None
        );
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Moved, -70., 80.)),
            None
        );
        assert_eq!(swipe.feed(&make(gpui_kit::TouchPhase::Ended, 0., 0.)), None);
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Started, 0., 0.)),
            None
        );
        assert_eq!(
            swipe.feed(&make(gpui_kit::TouchPhase::Moved, -80., 5.)),
            Some(SwipeNav::Forward)
        );
    }

    #[test]
    fn a_long_swipe_or_its_momentum_navigates_once() {
        use gpui_kit::TouchPhase::{Ended, Moved, Started};
        let fired = |events: Vec<(u64, gpui_kit::TouchPhase, f32)>| {
            let mut swipe = SwipeNavigator::default();
            let start = std::time::Instant::now();
            events
                .into_iter()
                .filter(|&(at, phase, dx)| {
                    let event = gpui_kit::ScrollWheelEvent {
                        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(dx), px(0.))),
                        touch_phase: phase,
                        ..Default::default()
                    };
                    let now = start + std::time::Duration::from_millis(at);
                    swipe.feed_at(&event, now).is_some()
                })
                .count()
        };
        let long: Vec<_> = (0..112).map(|step| (step * 8, Moved, 8.)).collect();
        assert_eq!(fired(long.clone()), 1);
        let again = long.iter().map(|&(at, phase, dx)| (at + 1_200, phase, dx));
        assert_eq!(fired(long.iter().copied().chain(again).collect()), 2);
        let mut flick = vec![(0, Started, 0.)];
        flick.extend((1..15).map(|step| (step * 8, Moved, 30.)));
        flick.push((121, Ended, 0.));
        flick.extend(
            (0..160).map(|step| (125 + step * 8, Moved, 30. * 0.975_f32.powi(step as i32))),
        );
        assert_eq!(fired(flick), 1);
    }

    #[test]
    fn the_playlists_step_aside_when_the_page_would_drop_under_its_floor() {
        // 960 - 320 - 260 leaves 380 for the page.
        assert!(!playlists_fit(px(960.), px(260.), Some(px(320.))));
        // The same window without the queue open keeps them.
        assert!(playlists_fit(px(960.), px(260.), None));
    }

    #[test]
    fn a_narrower_playlists_column_holds_on_longer() {
        assert!(playlists_fit(px(960.), px(200.), Some(px(320.))));
    }

    #[test]
    fn toasts_clear_a_bottom_bar() {
        assert_eq!(
            toast_spot(false, false, false, px(64.), px(8.)),
            (gpui_kit::Anchor::BottomCenter, px(96.))
        );
    }

    #[test]
    fn toasts_sit_low_when_the_bar_is_on_top() {
        assert_eq!(
            toast_spot(false, true, false, px(64.), px(8.)),
            (gpui_kit::Anchor::BottomCenter, TOAST_GAP)
        );
    }

    #[test]
    fn the_sheet_sends_toasts_to_the_top() {
        let top = (gpui_kit::Anchor::TopCenter, TOAST_GAP);
        assert_eq!(toast_spot(true, false, false, px(64.), px(8.)), top);
        assert_eq!(toast_spot(true, false, true, px(64.), px(8.)), top);
    }

    #[test]
    fn a_sheet_bar_on_top_pushes_toasts_below_it() {
        assert_eq!(
            toast_spot(true, true, true, px(64.), px(8.)),
            (gpui_kit::Anchor::TopCenter, px(96.))
        );
    }

    #[test]
    fn pane_gaps_count_the_columns_and_the_edges() {
        assert_eq!(pane_gaps(px(16.), 3, true), px(56.));
        assert_eq!(pane_gaps(px(16.), 3, false), px(80.));
        assert_eq!(pane_gaps(px(0.), 4, false), px(0.));
    }

    struct SideScrollFixture {
        scroll: gpui_kit::ScrollHandle,
        frame_bounds: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>>,
    }

    impl Render for SideScrollFixture {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            use gpui_kit::StatefulInteractiveElement as _;
            let page = div()
                .id("fixture-page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(div().w_full().h(px(2000.)))
                .into_any_element();
            v_flex().w(px(1600.)).h(px(600.)).child(page_viewport(
                page,
                self.frame_bounds.clone(),
                cx,
            ))
        }
    }

    #[gpui_kit::test]
    fn wheel_in_side_margins_scrolls_the_centred_page(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("an unconnected link");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let scroll = gpui_kit::ScrollHandle::new();
        let frame_bounds = std::rc::Rc::new(std::cell::Cell::new(gpui_kit::Bounds::default()));
        let (_, cx) = cx.add_window_view(|_, _| SideScrollFixture {
            scroll: scroll.clone(),
            frame_bounds: frame_bounds.clone(),
        });
        cx.run_until_parked();
        let bounds = frame_bounds.get();
        assert!(
            bounds.left() > px(10.),
            "standard page width should leave a left margin in a 1600px viewport"
        );
        cx.simulate_event(gpui_kit::ScrollWheelEvent {
            position: gpui_kit::point(px(5.), px(200.)),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-120.))),
            touch_phase: gpui_kit::TouchPhase::Moved,
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(
            scroll.offset().y < px(0.),
            "scrolling in the empty side margin must scroll the centred page"
        );
    }
}
