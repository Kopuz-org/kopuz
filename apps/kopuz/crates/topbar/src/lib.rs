//! The navigation bar: history, the destination tabs, the palette field and the right-hand cluster.

mod bounds;
pub mod frame;
mod offline;
pub mod phone;
mod settings;
mod switcher;
mod tabs;

use components::format::t;
use components::marker::Along;
use components::skin::{self, Nav};
use components::{Bar, SearchTrigger, Tab, TabStrip, icons, style};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, Context, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, NavigationDirection, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Subscription, Window, div, px,
};
use store::layout::{NavPosition, Ordered as _, PanelSlot};
use store::{ConfigModel, LayoutModel, Navigator, Route, SourcesModel};

pub use bounds::{remember as remember_bounds, saved_bounds};
pub use settings::register as register_settings;
pub use switcher::SourceSwitcher;

/// Below this the tab labels go, leaving the glyphs; longer labels or the source switcher raise it.
pub const COMPACT_BELOW: Pixels = px(700.);
/// History, the search field shrunk to its glyph, the activity and settings buttons, and the gaps between.
const BESIDE_TABS: Pixels = px(264.);
/// The source switcher's slot and its gap, while the cluster shows it.
const SOURCE_SLOT: Pixels = px(188.);
/// A labelled tab's glyph, gap and padding, plus the strip's gap.
const TAB_CHROME: f32 = 52.;
/// An average `text_sm` glyph, wide enough that a label is never underestimated.
const LABEL_GLYPH: f32 = 7.5;

/// The search field below this reads as a sliver, so the bar swaps it for an icon button.
const SEARCH_PILL_MIN: Pixels = px(180.);
/// The search field's widest, as `SearchTrigger` caps it.
const SEARCH_PILL_MAX: Pixels = px(440.);
/// An icon-only tab's width and its gap, estimated.
const ICON_TAB: f32 = 44.;

/// The width the labelled tabs take, from each label's length.
fn labelled_tabs(label_chars: impl IntoIterator<Item = usize>) -> f32 {
    label_chars
        .into_iter()
        .map(|chars| TAB_CHROME + chars as f32 * LABEL_GLYPH)
        .sum()
}

/// The window width below which labelled tabs no longer fit beside the rest of the bar and a readable search pill.
fn compact_below(label_chars: impl IntoIterator<Item = usize>, source: bool) -> Pixels {
    let beside = BESIDE_TABS - SEARCH_FLOOR + SEARCH_PILL_MIN;
    let beside = match source {
        true => beside + SOURCE_SLOT,
        false => beside,
    };
    COMPACT_BELOW.max(px(labelled_tabs(label_chars)) + beside)
}

/// What the top strip leaves the search field once the tabs and the cluster have theirs.
fn search_room(width: Pixels, label_chars: &[usize], compact: bool, source: bool) -> Pixels {
    let tabs = match compact {
        true => label_chars.len() as f32 * ICON_TAB,
        false => labelled_tabs(label_chars.iter().copied()),
    };
    let source = match source {
        true => SOURCE_SLOT,
        false => px(0.),
    };
    width - (BESIDE_TABS - SEARCH_FLOOR) - px(tabs) - source
}
const STANDARD_WIDTH: Pixels = px(1400.);
const WIDE_WIDTH: Pixels = px(1920.);

const CHROME_GLYPH: Pixels = px(15.);
/// Room above the rail's first row for macOS's window buttons, which sit over it.
const RAIL_TRAFFIC_LIGHTS: Pixels = px(28.);
// `bg-black/40` and `border-white/5`: the chrome's own scrim, as the rail wore it.
const SCRIM: f32 = 0.40;
const SEARCH_IN_BAR: Pixels = px(360.);
const SWITCHER_IN_BAR: Pixels = px(168.);
/// The search field squeezed to its glyph.
const SEARCH_FLOOR: Pixels = px(36.);
/// Below this window width the controls bar's source switcher shows its glyph tile only.
const SWITCHER_FULL_FROM: Pixels = px(900.);
/// `h-10`: the sectioned sidebar's own room for the window buttons.
const SIDEBAR_TRAFFIC_LIGHTS: Pixels = px(40.);
// A section heading's ink and the divider's, as fractions of the sidebar's text colour.
const SECTION_INK: f32 = style::TEXT_SUBTLE;
const DIVIDER: f32 = 0.06;

/// The frame a page draws inside, so a table stops stretching and a grid centres.
pub fn content_frame(cx: &App) -> gpui_kit::Div {
    let frame = div().w_full().mx_auto();
    match store::layout(cx).interface.page_width {
        store::layout::PageWidth::Standard => frame.max_w(STANDARD_WIDTH),
        store::layout::PageWidth::Wide => frame.max_w(WIDE_WIDTH),
        store::layout::PageWidth::Full => frame,
    }
}

/// Mouse buttons 4 and 5, for the root of whatever window wants history on them.
pub fn mouse_history(root: gpui_kit::Div) -> gpui_kit::Div {
    root.on_mouse_down(
        MouseButton::Navigate(NavigationDirection::Back),
        |_, _, cx| {
            Navigator::global(cx).update(cx, |navigator, cx| navigator.go_back(cx));
        },
    )
    .on_mouse_down(
        MouseButton::Navigate(NavigationDirection::Forward),
        |_: &MouseDownEvent, _, cx| {
            Navigator::global(cx).update(cx, |navigator, cx| navigator.go_forward(cx));
        },
    )
}

/// The bar. Same entity either way up: `layout.nav.position` picks the axis.
pub struct TopBar {
    destinations: Vec<&'static str>,
    position: NavPosition,
    controls_up_top: bool,
    activity: Option<AnyView>,
    rail: Option<AnyView>,
    /// What the activity slot adds to a phone header's overflow menu, where its buttons have no room.
    phone_entries: Option<phone::MenuEntries>,
    compact: bool,
    compact_below: Pixels,
    label_chars: Vec<usize>,
    source: bool,
    search_collapsed: bool,
    _subscriptions: Vec<Subscription>,
}

impl TopBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let layout = LayoutModel::global(cx);
        let subscriptions = vec![
            // Derived here rather than in render: the bar redraws on every notify in the app.
            cx.observe_in(&layout, window, |this: &mut Self, _, window, cx| {
                this.reread(cx);
                this.fit(window);
                cx.notify();
            }),
            cx.observe(&Navigator::global(cx), |_, _, cx| cx.notify()),
            // The language and the source switcher's toggle both move where the labels stop fitting.
            cx.observe_in(&ConfigModel::global(cx), window, |this, _, window, cx| {
                this.remeasure(cx);
                this.fit(window);
                cx.notify();
            }),
            cx.observe(&SourcesModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&store::Chrome::global(cx), |_, _, cx| cx.notify()),
            cx.observe_window_bounds(window, |this, window, cx| {
                bounds::remember(window, cx);
                if this.fit(window) {
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            destinations: Vec::new(),
            position: NavPosition::Top,
            controls_up_top: false,
            activity: None,
            rail: None,
            compact: false,
            compact_below: COMPACT_BELOW,
            label_chars: Vec::new(),
            source: false,
            search_collapsed: false,
            phone_entries: None,
            _subscriptions: subscriptions,
        };
        this.reread(cx);
        this.fit(window);
        this
    }

    /// Where the labels stop fitting, for the tabs and the cluster the bar shows now.
    fn remeasure(&mut self, cx: &App) {
        let source = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .show_source_toggle;
        self.label_chars = self
            .destinations
            .iter()
            .map(|name| t(tabs::label(name)).chars().count())
            .collect();
        self.source = source;
        self.compact_below = compact_below(self.label_chars.iter().copied(), source);
    }

    /// Drop or bring back the labels, and the search field's pill, for the window's width; true when either changed.
    fn fit(&mut self, window: &Window) -> bool {
        let width = window.viewport_size().width;
        let compact = width < self.compact_below;
        let collapsed =
            search_room(width, &self.label_chars, compact, self.source) < SEARCH_PILL_MIN;
        let changed = compact != self.compact || collapsed != self.search_collapsed;
        self.compact = compact;
        self.search_collapsed = collapsed;
        changed
    }

    /// Put a view in the slot left of the source switcher; `None` empties it again.
    pub fn set_activity(&mut self, view: Option<AnyView>, cx: &mut Context<Self>) {
        self.activity = view;
        cx.notify();
    }

    pub fn set_rail(&mut self, view: Option<AnyView>, cx: &mut Context<Self>) {
        if self.rail.as_ref().map(AnyView::entity_id) != view.as_ref().map(AnyView::entity_id) {
            self.rail = view;
            cx.notify();
        }
    }

    fn rail_room(&self) -> gpui_kit::Div {
        div().w_full().flex_1().min_h_0().children(
            self.rail
                .clone()
                .map(|view| view.cached(gpui_kit::StyleRefinement::default().size_full())),
        )
    }

    /// The entries the activity slot puts in a phone header's overflow menu; unused off a phone.
    pub fn set_phone_entries(
        &mut self,
        entries: Option<phone::MenuEntries>,
        cx: &mut Context<Self>,
    ) {
        self.phone_entries = entries;
        cx.notify();
    }

    fn reread(&mut self, cx: &App) {
        let nav = &store::layout(cx).nav;
        self.destinations = nav
            .visible()
            .into_iter()
            .filter_map(|name| {
                store::layout::DESTINATIONS
                    .iter()
                    .copied()
                    .find(|d| *d == name)
            })
            .collect();
        self.position = nav.position;
        self.controls_up_top = nav.controls_up_top;
        self.remeasure(cx);
    }

    pub fn controls_on_top(&self) -> bool {
        self.controls_up_top && self.position() == NavPosition::Left
    }

    fn source_switcher(&self, collapsed: bool, cx: &App) -> Option<AnyElement> {
        let shown = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .show_source_toggle;
        shown.then(|| {
            let sources = SourcesModel::global(cx).read(cx).sources().to_vec();
            let status = SourcesModel::global(cx).read(cx).active_status();
            div()
                .flex_shrink_0()
                .when(!collapsed, |slot| slot.w(SWITCHER_IN_BAR))
                .child(
                    SourceSwitcher::new(sources, status)
                        .bare(true)
                        .collapsed(collapsed),
                )
                .into_any_element()
        })
    }

    pub fn render_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let history = self.history(cx);
        let search = self.search(cx);
        let rail_shown = !store::layout(cx).nav.rail_hidden;
        let switcher = self.source_switcher(window.viewport_size().width < SWITCHER_FULL_FROM, cx);
        let side = store::Chrome::global(cx).read(cx).panel().is_some();
        let settings = chrome_button("controls-settings", icons::SETTINGS, cx)
            .tooltip(commands::tooltip("app.settings", t("settings"), cx))
            .on_click(|_, _, cx| Navigator::navigate(Route::Settings { section: None }, cx));
        let half = || {
            h_flex()
                .h_full()
                .flex_1()
                .flex_basis(px(0.))
                .items_center()
                .gap_1()
        };
        let start = half()
            .children(frame::traffic_lights(window, cx).map(|inset| {
                frame::drag_region("controls-traffic-lights", window, cx)
                    .h_full()
                    .w(inset)
                    .flex_shrink_0()
            }))
            .child(
                chrome_button("controls-sidebar", icons::PANEL_LEFT, cx)
                    .tooltip(t("toggle_sidebar"))
                    .when(rail_shown, |button| button.selected(true))
                    .on_click(|_, _, cx| {
                        LayoutModel::edit(cx, |layout| {
                            layout.nav.rail_hidden = !layout.nav.rail_hidden
                        })
                    }),
            )
            .child(history)
            .child(
                chrome_button("controls-refresh", icons::REFRESH, cx)
                    .tooltip(t("refresh"))
                    .on_click(|_, _, cx| {
                        store::Invalidation::global(cx)
                            .update(cx, |tables, cx| tables.invalidate_all(cx));
                        // Every page reads again in place, which on its own looks like nothing happened.
                        store::Notices::info(t("refreshing_everything"), cx);
                    }),
            )
            .child(
                frame::drag_region("controls-drag-start", window, cx)
                    .h_full()
                    .flex_1(),
            );
        let end = half()
            .child(
                frame::drag_region("controls-drag-end", window, cx)
                    .h_full()
                    .flex_1(),
            )
            .children(self.activity.clone())
            .children(offline::indicator(true, cx))
            .children(switcher)
            .child(settings)
            .child(
                // Lit for any open panel, so a press then closes whichever is open, and says so.
                chrome_button("controls-side-panel", icons::PANEL_RIGHT, cx)
                    .tooltip(match side {
                        true => t("hide_side_panel"),
                        false => t("up_next"),
                    })
                    .when(side, |button| button.selected(true))
                    .on_click(move |_, _, cx| {
                        store::Chrome::global(cx).update(cx, |chrome, cx| match side {
                            true => chrome.set_panel(None, cx),
                            false => chrome.toggle_panel(store::SidePanel::Queue, cx),
                        })
                    }),
            );
        h_flex()
            .w_full()
            .h(style::chrome().bar_height)
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_2()
            .bg(style::black(SCRIM, cx))
            .border_b_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .child(start)
            .child(
                div()
                    .flex_1()
                    .min_w(SEARCH_FLOOR)
                    .max_w(SEARCH_IN_BAR)
                    .child(search),
            )
            .child(end)
            .into_any_element()
    }

    /// Where the bar sits once the skin has had its say.
    fn position(&self) -> NavPosition {
        skin::nav_position(self.position)
    }

    fn open(&self, index: usize, cx: &mut App) {
        let Some(name) = self.destinations.get(index) else {
            return;
        };
        if let Some(route) = Route::destination(name) {
            Navigator::navigate(route, cx);
        }
    }

    fn strip(&self, current: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let vertical = self.position() == NavPosition::Left;
        let along = match vertical {
            true => Along::Column,
            false => Along::Row,
        };
        let compact = self.compact && !vertical;
        let tabs: Vec<Tab> = self
            .destinations
            .iter()
            .map(|name| {
                let label = t(tabs::label(name));
                let tooltip =
                    compact.then(|| commands::tooltip(tabs::command(name), label.clone(), cx));
                Tab::new(*name, tabs::icon(name))
                    .label((!compact).then_some(label))
                    .tooltip(tooltip)
            })
            .collect();
        let strip = TabStrip::new("nav-strip", along, Bar::Pill)
            .roving("NavBar")
            .current(current.map(|name| SharedString::from(name.to_string())))
            .tabs(tabs)
            .on_select(cx.listener(|this, index: &usize, _, cx| this.open(*index, cx)));
        div()
            .id("nav-strip-menu")
            .when(vertical, |slot| slot.w_full())
            .child(strip)
            .context_menu(|menu, _, cx| customize_menu(menu, true, cx))
            .into_any_element()
    }

    /// The palette's doorway: it looks like a field, and clicking it opens the palette.
    fn search(&self, cx: &App) -> AnyElement {
        let shortcut = commands::keystroke_for("app.palette", cx)
            .and_then(|held| gpui_kit::Keystroke::parse(&held).ok())
            .filter(|_| !theme::mobile::is_touch(cx));
        SearchTrigger::new("nav-search", t("search_placeholder"))
            .on_open(|_, cx| store::Chrome::open_quick_search(cx))
            .shortcut(shortcut)
            .into_any_element()
    }

    /// The search field's icon button, for a top strip with no room for the pill.
    fn search_button(&self, cx: &App) -> AnyElement {
        chrome_button("nav-search", icons::SEARCH, cx)
            .tooltip(commands::tooltip("app.palette", t("search"), cx))
            .on_click(|_, _, cx| store::Chrome::open_quick_search(cx))
            .into_any_element()
    }

    fn history(&self, cx: &mut Context<Self>) -> AnyElement {
        let navigator = Navigator::global(cx);
        let (back, forward) = {
            let navigator = navigator.read(cx);
            (navigator.can_go_back(), navigator.can_go_forward())
        };
        h_flex()
            .gap_0p5()
            .flex_shrink_0()
            .child(
                chrome_button("nav-back", icons::CHEVRON_LEFT, cx)
                    .disabled(!back)
                    .tooltip(commands::tooltip("nav.back", t("go_back"), cx))
                    .on_click(|_, _, cx| {
                        Navigator::global(cx).update(cx, |this, cx| this.go_back(cx));
                    }),
            )
            .child(
                chrome_button("nav-forward", icons::CHEVRON_RIGHT, cx)
                    .disabled(!forward)
                    .tooltip(commands::tooltip("nav.forward", t("go_forward"), cx))
                    .on_click(|_, _, cx| {
                        Navigator::global(cx).update(cx, |this, cx| this.go_forward(cx));
                    }),
            )
            .into_any_element()
    }

    fn cluster(&self, cx: &mut Context<Self>) -> AnyElement {
        let sources = SourcesModel::global(cx).read(cx).sources().to_vec();
        let status = SourcesModel::global(cx).read(cx).active_status();
        let compact = self.compact && self.position() == NavPosition::Top;
        let show_source_toggle = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .show_source_toggle;
        let settings = chrome_button("nav-settings", icons::SETTINGS, cx)
            .tooltip(commands::tooltip("app.settings", t("settings"), cx))
            .on_click(|_, _, cx| {
                Navigator::navigate(Route::Settings { section: None }, cx);
            });
        let offline = offline::indicator(compact, cx);
        let source = div().when(!compact, |slot| slot.w(px(180.))).child(
            SourceSwitcher::new(sources, status)
                .collapsed(compact)
                .bare(true),
        );

        match self.position() {
            NavPosition::Top => h_flex()
                .gap_1()
                .flex_shrink_0()
                .items_center()
                .children(self.activity.clone())
                .children(offline)
                .when(show_source_toggle, |cluster| cluster.child(source))
                .child(settings)
                .into_any_element(),
            NavPosition::Left => v_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .children(self.activity.clone())
                        .children(offline)
                        .child(settings),
                )
                .when(show_source_toggle, |cluster| {
                    cluster.child(div().w_full().child(source))
                })
                .into_any_element(),
        }
    }
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timing = profile::render("topbar");
        if theme::mobile::is_compact(cx) {
            return phone::header(self.activity.clone(), self.phone_entries.clone(), cx);
        }
        let artists_remote = store::SourcesModel::global(cx)
            .read(cx)
            .capabilities()
            .artists
            == api::ArtistPresentation::Remote;
        let current = Navigator::global(cx)
            .read(cx)
            .lit(artists_remote, &self.destinations);
        if skin::arrangement().nav == Nav::Sections {
            return self.sidebar(window, cx);
        }
        let strip = self.strip(current, cx);
        let search = match (self.position() == NavPosition::Top, self.search_collapsed) {
            (true, true) => self.search_button(cx),
            // A mis-estimate clips the drag gap beside the pill instead of slivering it.
            (true, false) => div()
                .w_full()
                .min_w(SEARCH_PILL_MIN)
                .max_w(SEARCH_PILL_MAX)
                .child(self.search(cx))
                .into_any_element(),
            (false, _) => self.search(cx),
        };
        let history = self.history(cx);
        let cluster = self.cluster(cx);

        let traffic_lights = frame::traffic_lights(window, cx);
        let rtl = i18n::is_rtl();

        match self.position() {
            NavPosition::Top => {
                let compact = self.compact;
                let sources = SourcesModel::global(cx).read(cx).sources().to_vec();
                let status = SourcesModel::global(cx).read(cx).active_status();
                let show_source_toggle = ConfigModel::global(cx)
                    .read(cx)
                    .config()
                    .ui
                    .show_source_toggle;
                let settings = chrome_button("nav-settings", icons::SETTINGS, cx)
                    .tooltip(commands::tooltip("app.settings", t("settings"), cx))
                    .on_click(|_, _, cx| {
                        Navigator::navigate(Route::Settings { section: None }, cx);
                    });
                let offline = offline::indicator(compact, cx);
                let mut nav_slot = Some(
                    h_flex()
                        .h_full()
                        .items_center()
                        .gap_2()
                        .when(rtl, |group| group.flex_row_reverse())
                        .child(history)
                        .child(strip)
                        .into_any_element(),
                );
                let mut search_slot = Some(
                    h_flex()
                        .h_full()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .items_center()
                        .child(
                            frame::drag_region("nav-drag-start", window, cx)
                                .h_full()
                                .flex_1(),
                        )
                        .child(search)
                        .child(
                            frame::drag_region("nav-drag-end", window, cx)
                                .h_full()
                                .flex_1(),
                        )
                        .into_any_element(),
                );
                let mut sources_slot = show_source_toggle.then(|| {
                    div()
                        .flex_shrink_0()
                        .when(!compact, |slot| slot.w(px(180.)))
                        .child(
                            SourceSwitcher::new(sources, status)
                                .collapsed(compact)
                                .bare(true),
                        )
                        .into_any_element()
                });
                let mut controls_slot = Some(
                    h_flex()
                        .gap_1()
                        .flex_shrink_0()
                        .items_center()
                        .children(self.activity.clone())
                        .children(offline)
                        .child(settings)
                        .into_any_element(),
                );
                let slot_order = {
                    let configured = &store::layout(cx).interface.panel_slots;
                    if configured.is_empty() {
                        PanelSlot::default_order()
                    } else {
                        configured.clone()
                    }
                };
                let mut ordered = Vec::with_capacity(4);
                for slot in slot_order {
                    let el = match slot {
                        PanelSlot::Navigation => nav_slot.take(),
                        PanelSlot::Search => search_slot.take(),
                        PanelSlot::Sources => sources_slot.take(),
                        PanelSlot::Controls => controls_slot.take(),
                    };
                    if let Some(el) = el {
                        ordered.push(el);
                    }
                }
                for leftover in [nav_slot, search_slot, sources_slot, controls_slot]
                    .into_iter()
                    .flatten()
                {
                    ordered.push(leftover);
                }
                h_flex()
                    .w_full()
                    .h(style::chrome().bar_height)
                    .flex_shrink_0()
                    .items_center()
                    .bg(style::black(SCRIM, cx))
                    .border_b_1()
                    .border_color(style::white(style::BORDER_SOFT, cx))
                    // The window buttons stay at the left whichever way the bar reads.
                    .when_some(traffic_lights, |bar, inset| {
                        bar.child(
                            frame::drag_region("nav-traffic-lights", window, cx)
                                .h_full()
                                .w(inset)
                                .flex_shrink_0(),
                        )
                    })
                    .child(
                        h_flex()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .when(rtl, |bar| bar.flex_row_reverse())
                            .children(ordered),
                    )
                    .into_any_element()
            }
            NavPosition::Left => v_flex()
                .h_full()
                .w(style::chrome().rail_width)
                .flex_shrink_0()
                .gap_2()
                .p_2()
                .bg(style::black(SCRIM, cx))
                .map(|rail| match rtl {
                    true => rail.border_l_1(),
                    false => rail.border_r_1(),
                })
                .border_color(style::white(style::BORDER_SOFT, cx))
                .when(
                    traffic_lights.is_some() && !self.controls_on_top(),
                    |rail| {
                        rail.child(
                            frame::drag_region("nav-rail-drag", window, cx)
                                .w_full()
                                .h(RAIL_TRAFFIC_LIGHTS)
                                .flex_shrink_0(),
                        )
                    },
                )
                .when(!self.controls_on_top(), |rail| {
                    rail.child(history).child(search)
                })
                .child(strip)
                .child(self.rail_room())
                .when(!self.controls_on_top(), |rail| {
                    rail.child(v_flex().w_full().gap_1().child(cluster))
                })
                .into_any_element(),
        }
    }
}

impl TopBar {
    /// The sectioned sidebar: the switcher, each section under its heading, then the tools below a rule.
    fn sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let history = self.history(cx);
        let search = self.search(cx);
        let artists_remote = store::SourcesModel::global(cx)
            .read(cx)
            .capabilities()
            .artists
            == api::ArtistPresentation::Remote;
        let navigator = Navigator::global(cx).read(cx);
        let shown: Vec<&'static str> = skin::SECTIONS
            .iter()
            .flat_map(|section| section.entries.iter().copied())
            .chain(skin::TOOLS.iter().copied())
            .collect();
        let lit = sidebar_entry(
            navigator.current(),
            navigator.lit(artists_remote, &shown),
            artists_remote,
        );
        let over_art = theme::ambient(cx).is_some() || {
            let config = ConfigModel::global(cx);
            let background = &config.read(cx).config().background;
            background.cover_art_background || !background.custom_background_path.is_empty()
        };
        let show_source_toggle = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .show_source_toggle;
        let sources = SourcesModel::global(cx).read(cx).sources().to_vec();
        let status = SourcesModel::global(cx).read(cx).active_status();
        // The sections are fixed, as upstream: what the strip hides is the strip's own choice.
        let sections = skin::SECTIONS.iter().map(|section| {
            v_flex()
                .w_full()
                .mb_2()
                .child(
                    div()
                        .px_3()
                        .pt_3()
                        .pb_1()
                        .text_size(style::text_10())
                        .font_weight(FontWeight::BOLD)
                        .text_color(style::white(SECTION_INK, cx))
                        .child(t(section.label)),
                )
                .child(entry_strip(section.label, section.entries.to_vec(), lit))
        });
        let traffic_lights = frame::traffic_lights(window, cx);
        let controls_on_top = self.controls_on_top();

        v_flex()
            .h_full()
            .w(style::chrome().rail_width)
            .flex_shrink_0()
            .map(|sidebar| match over_art {
                true => sidebar.bg(style::black(SCRIM, cx)),
                false => sidebar.bg(cx.theme().popover),
            })
            .map(|sidebar| match i18n::is_rtl() {
                true => sidebar.border_l_1(),
                false => sidebar.border_r_1(),
            })
            .border_color(style::white(style::BORDER_SOFT, cx))
            .when(traffic_lights.is_some() && !controls_on_top, |sidebar| {
                sidebar.child(
                    frame::drag_region("nav-sidebar-drag", window, cx)
                        .w_full()
                        .h(SIDEBAR_TRAFFIC_LIGHTS)
                        .flex_shrink_0(),
                )
            })
            .when(show_source_toggle && !controls_on_top, |sidebar| {
                sidebar.child(
                    div().w_full().px_2().pb_1().child(
                        SourceSwitcher::new(sources, status)
                            .collapsed(false)
                            .bare(true),
                    ),
                )
            })
            .when(!controls_on_top, |sidebar| {
                sidebar.child(div().w_full().px_2().pb_2().child(search))
            })
            .child(
                v_flex()
                    .id("nav-sidebar-entries")
                    .when(self.rail.is_none(), |entries| entries.flex_1())
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_1()
                    .py_2()
                    .children(sections)
                    .child(
                        div()
                            .mx_2()
                            .my_2()
                            .h(px(1.))
                            .flex_shrink_0()
                            .bg(style::white(DIVIDER, cx)),
                    )
                    .child(entry_strip("tools", skin::TOOLS.to_vec(), lit))
                    .context_menu(|menu, _, cx| customize_menu(menu, false, cx)),
            )
            .when(self.rail.is_some(), |sidebar| {
                sidebar.child(self.rail_room().px_1())
            })
            .when(!controls_on_top, |sidebar| {
                sidebar.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .pb_2()
                        .gap_1()
                        .items_center()
                        .justify_between()
                        .child(history)
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .children(self.activity.clone())
                                .children(offline::indicator(false, cx)),
                        ),
                )
            })
            .into_any_element()
    }
}

fn customize_menu(mut menu: PopupMenu, destinations: bool, cx: &App) -> PopupMenu {
    let layout = store::layout(cx);
    if destinations {
        for name in layout.nav.arranged() {
            let shown = layout.nav.shows(name);
            menu = menu.item(
                PopupMenuItem::new(t(tabs::label(name)))
                    .checked(shown)
                    .on_click(move |_, _, cx| {
                        LayoutModel::edit(cx, |layout| layout.nav.show(name, !shown))
                    }),
            );
        }
        menu = menu.separator();
    }
    let (pins, playlists) = (layout.panel.show_pins, layout.panel.show_playlists);
    let covers = layout.panel.playlist_covers;
    menu.item(
        PopupMenuItem::new(t("interface_panel_show_pins"))
            .checked(pins)
            .on_click(move |_, _, cx| {
                LayoutModel::edit(cx, |layout| layout.panel.show_pins = !pins)
            }),
    )
    .item(
        PopupMenuItem::new(t("interface_panel_show_playlists"))
            .checked(playlists)
            .on_click(move |_, _, cx| {
                LayoutModel::edit(cx, |layout| layout.panel.show_playlists = !playlists)
            }),
    )
    .item(
        PopupMenuItem::new(t("interface_panel_playlist_covers"))
            .checked(covers)
            .on_click(move |_, _, cx| {
                LayoutModel::edit(cx, |layout| layout.panel.playlist_covers = !covers)
            }),
    )
    .separator()
    .item(
        PopupMenuItem::new(t("customize_sidebar"))
            .icon(Icon::default().path(icons::SLIDERS))
            .on_click(|_, _, cx| {
                Navigator::navigate(
                    Route::Settings {
                        section: Some("interface".into()),
                    },
                    cx,
                )
            }),
    )
}

/// One section's entries as a roving strip, lit on `lit` when it is one of them.
fn entry_strip(id: &'static str, entries: Vec<&'static str>, lit: &'static str) -> TabStrip {
    let current = entries.contains(&lit).then_some(lit);
    let tabs = entries
        .iter()
        .map(|entry| Tab::new(*entry, tabs::icon(entry)).label(Some(t(tabs::label(entry)))));
    TabStrip::new(id, Along::Column, Bar::Sidebar)
        .roving("NavBar")
        .current(current)
        .tabs(tabs)
        .on_select(move |index: &usize, _, cx| {
            if let Some(route) = entries.get(*index).and_then(|entry| skin::route_of(entry)) {
                Navigator::navigate(route, cx);
            }
        })
}

/// The sidebar entry a route lights: a detail opened from the library keeps its own facet, one opened elsewhere lights that.
fn sidebar_entry(route: &Route, lit: Option<&'static str>, artists_remote: bool) -> &'static str {
    match lit.filter(|_| route.is_detail()) {
        Some("library") => skin::entry_of(route, false),
        Some(origin) => origin,
        None => skin::entry_of(route, artists_remote),
    }
}

/// The bar's own icon buttons: no fill of their own, a wash under the pointer.
fn chrome_button(id: &'static str, glyph: &'static str, cx: &App) -> Button {
    Button::new(id)
        .tab_index(0)
        .custom(style::quiet_button(style::slate_400(cx), cx))
        .with_size(CHROME_GLYPH * (4. / 3.))
        .size(style::chrome().button)
        .rounded(style::icon_corner(style::chrome().button))
        .icon(icons::icon(glyph))
}

pub struct ControlBar {
    bar: gpui_kit::Entity<TopBar>,
    _bar: Subscription,
}

impl ControlBar {
    pub fn new(bar: gpui_kit::Entity<TopBar>, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&bar, |_, _, cx| cx.notify());
        Self {
            bar,
            _bar: observed,
        }
    }
}

impl Render for ControlBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bar
            .update(cx, |bar, cx| bar.render_controls(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_bar_keeps_its_labels_down_to_the_old_floor() {
        assert_eq!(compact_below([4, 5], false), COMPACT_BELOW);
        assert_eq!(compact_below([4, 5], true), px(171.5 + 408. + 188.));
    }

    #[test]
    fn the_source_switcher_and_longer_labels_drop_them_sooner() {
        let labels = [3, 10, 5, 5, 8];
        let without = compact_below(labels, false);
        let with = compact_below(labels, true);
        assert!(without > COMPACT_BELOW);
        assert_eq!(without, px(492.5 + 408.));
        assert_eq!(with, without + SOURCE_SLOT);
        assert!(compact_below([3, 10, 5, 5, 20], true) > with);
    }

    #[test]
    fn labels_stay_only_while_a_readable_pill_fits_beside_them() {
        assert_eq!(compact_below(L5.iter().copied(), true), px(1103.5));
        assert_eq!(compact_below(L5.iter().copied(), false), px(915.5));
        for source in [false, true] {
            let edge = compact_below(L5.iter().copied(), source);
            assert!(search_room(edge, L5, false, source) >= SEARCH_PILL_MIN);
        }
    }

    const L3: &[usize] = &[4, 7, 8];
    const L5: &[usize] = &[4, 7, 8, 5, 9];

    fn room(width: f32, labels: &[usize], source: bool) -> Pixels {
        let compact = px(width) < compact_below(labels.iter().copied(), source);
        search_room(px(width), labels, compact, source)
    }

    #[test]
    fn the_search_room_matches_the_viewport_table() {
        let table: [(f32, &[usize], bool, f32); 20] = [
            (720., L3, true, 172.),
            (900., L3, true, 185.5),
            (1014., L3, true, 299.5),
            (1080., L3, true, 365.5),
            (1440., L3, true, 725.5),
            (720., L3, false, 193.5),
            (900., L3, false, 373.5),
            (1014., L3, false, 487.5),
            (1080., L3, false, 553.5),
            (1440., L3, false, 913.5),
            (720., L5, true, 84.),
            (900., L5, true, 264.),
            (1014., L5, true, 378.),
            (1080., L5, true, 444.),
            (1440., L5, true, 516.5),
            (720., L5, false, 272.),
            (900., L5, false, 452.),
            (1014., L5, false, 278.5),
            (1080., L5, false, 344.5),
            (1440., L5, false, 704.5),
        ];
        for (width, labels, source, expected) in table {
            assert_eq!(
                room(width, labels, source),
                px(expected),
                "{width} {source}"
            );
        }
    }

    fn is_compact(width: f32, labels: &[usize], source: bool) -> bool {
        px(width) < compact_below(labels.iter().copied(), source)
    }

    #[test]
    fn five_tabs_go_icon_only_before_the_search_gives_up_its_pill() {
        for width in [900., 1014., 1080.] {
            assert!(is_compact(width, L5, true), "{width}");
            assert!(room(width, L5, true) >= SEARCH_PILL_MIN, "{width}");
        }
        assert!(!is_compact(1440., L5, true));
        assert!(room(1440., L5, true) >= SEARCH_PILL_MIN);
    }

    #[test]
    fn only_icon_tabs_that_still_leave_no_pill_collapse_the_search() {
        assert!(is_compact(720., L5, true));
        assert!(room(720., L5, true) < SEARCH_PILL_MIN);
    }

    #[test]
    fn the_default_bar_keeps_a_readable_pill_from_900() {
        for width in [900., 1014., 1080., 1440.] {
            assert!(room(width, L3, true) >= SEARCH_PILL_MIN, "{width}");
        }
    }

    #[test]
    fn a_detail_opened_from_the_library_lights_its_facet() {
        assert_eq!(
            sidebar_entry(&Route::Album("x".into()), Some("library"), false),
            "albums"
        );
        assert_eq!(
            sidebar_entry(&Route::Artist("a".into()), Some("library"), true),
            "artists"
        );
    }

    #[test]
    fn a_detail_opened_elsewhere_lights_where_it_came_from() {
        assert_eq!(
            sidebar_entry(&Route::Artist("a".into()), Some("discover"), false),
            "discover"
        );
    }

    #[test]
    fn a_top_page_keeps_its_own_entry() {
        assert_eq!(
            sidebar_entry(
                &Route::LibraryView("f=albums".into()),
                Some("library"),
                false
            ),
            "albums"
        );
    }

    #[test]
    fn a_detail_without_an_origin_falls_back_to_its_own() {
        assert_eq!(
            sidebar_entry(&Route::Playlist("p".into()), None, false),
            "playlists"
        );
    }
}
