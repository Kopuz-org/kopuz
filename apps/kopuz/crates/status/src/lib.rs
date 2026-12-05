//! What the app is busy with: the bar's activity, downloads and notification popovers, the reconnect banner and toasts.

mod activity;
mod banner;
mod centre;
mod downloads;
mod loader;
mod logo;
mod network;
mod settings;
mod startup;
mod toasts;
mod update;
mod url_download;

use components::format::{t, t_with};
use components::{Heading, SectionHeading, icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    Pixels, Render, SharedString, Styled, Subscription, Window, div, px,
};
use store::layout::NavPosition;
use store::{DownloadsModel, ItemState, JobsModel, LayoutModel, Navigator, Notices};

pub use banner::ConnectionBanner;
pub use downloads::DownloadsPage;
pub use loader::Loader;
pub use logo::release as release_logo;
pub use network::NetworkBanner;
pub use settings::register as register_settings;
pub use startup::StartupError;
pub use toasts::Toasts;
pub use update::UpdateBanner;
pub use url_download::register as register_url_download;

/// Lucide names this crate needs that `components::icons` does not carry.
pub const BELL: &str = "icons/bell.svg";
pub const JOBS: &str = "icons/activity.svg";
pub const DONE: &str = "icons/circle-check.svg";
pub const FAILED: &str = "icons/circle-x.svg";
pub const RETRY: &str = "icons/rotate-cw.svg";

const GLYPH: Pixels = px(15.);
const POPOVER_WIDTH: Pixels = px(320.);
/// A list inside a popover scrolls rather than growing past the window.
const LIST_HEIGHT: Pixels = px(260.);
const LIST_SHARE: f32 = 0.24;
/// What a popover keeps besides its list: its heading, its actions and the edge it hangs from.
const POPOVER_CHROME: Pixels = px(96.);
/// How far below the header a phone's popover hangs.
const PHONE_DROP: Pixels = px(4.);
const BADGE: Pixels = px(14.);
/// A phone keeps a popover this far in from each side of the screen.
const PHONE_MARGIN: Pixels = px(16.);
/// Where the phone's badge sits in the overflow button it rides on: over the glyph's top-right corner.
const PHONE_BADGE_INSET: Pixels = px(6.);
const MENU_GLYPH: Pixels = px(16.);

/// How tall a popover's list may grow: a share of a tall window, never under the old cap; on a phone, what is left between the header and the tab bar or keyboard.
pub(crate) fn list_height(window: &Window, cx: &App) -> Pixels {
    let height = window.viewport_size().height;
    match theme::mobile::is_compact(cx) {
        true => (phone_room(window, cx) - POPOVER_CHROME).max(px(120.)),
        false => LIST_HEIGHT.max(height * LIST_SHARE),
    }
}

/// A phone popover's room: below the slim header, above the tab bar or the keyboard.
fn phone_room(window: &Window, cx: &App) -> Pixels {
    let top = theme::mobile::safe_insets(cx).top + theme::mobile::HEADER_HEIGHT + PHONE_DROP;
    (window.viewport_size().height - top - theme::mobile::bottom_clearance(cx) - px(8.)).max(px(0.))
}

/// Which popover of the three is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Activity,
    Downloads,
    Centre,
}

/// The bar's right-hand status cluster: jobs, downloads and the notification centre.
pub struct StatusCluster {
    open: Option<Which>,
    activity: Entity<activity::ActivityList>,
    downloads: Entity<downloads::DownloadsList>,
    centre: Entity<centre::NoticeCentre>,
    // Derived in observers: job progress streams, and render must not do work per tick.
    running: usize,
    pending: usize,
    failed: usize,
    unseen: usize,
    /// How wide a popover may be on a phone, set each frame; `None` off a phone.
    phone_width: Option<Pixels>,
    _subscriptions: Vec<Subscription>,
}

impl StatusCluster {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let jobs = JobsModel::global(cx);
        let downloads = DownloadsModel::global(cx);
        let notices = Notices::global(cx);
        let navigator = Navigator::global(cx);
        let list = cx.new(|cx| downloads::DownloadsList::new(window, cx));
        let subscriptions = vec![
            cx.observe(&jobs, |this, _, cx| this.recount(cx)),
            cx.observe(&downloads, |this, _, cx| this.recount(cx)),
            cx.observe(&notices, |this, _, cx| this.recount(cx)),
            cx.observe(&navigator, |this, _, cx| this.honour_intent(cx)),
            cx.observe(&LayoutModel::global(cx), |_, _, cx| cx.notify()),
            // A dialog over an open popover reads as two layers of chrome: the popover stands down.
            cx.subscribe(&list, |this, _, _: &downloads::Dismiss, cx| {
                this.set_open(None, cx)
            }),
        ];
        let mut this = Self {
            open: None,
            activity: cx.new(|cx| activity::ActivityList::new(window, cx)),
            downloads: list,
            centre: cx.new(|cx| centre::NoticeCentre::new(window, cx)),
            running: 0,
            pending: 0,
            failed: 0,
            unseen: 0,
            phone_width: None,
            _subscriptions: subscriptions,
        };
        this.reread(cx);
        this.honour_intent(cx);
        this
    }

    fn reread(&mut self, cx: &App) -> bool {
        let running = JobsModel::global(cx).read(cx).running().len();
        let queue = DownloadsModel::global(cx).read(cx);
        let pending = queue
            .queue()
            .iter()
            .filter(|item| matches!(item.state, ItemState::Queued | ItemState::Downloading))
            .count();
        let failed = queue
            .queue()
            .iter()
            .filter(|item| item.state == ItemState::Failed)
            .count();
        let unseen = Notices::global(cx).read(cx).unseen();
        let changed = (running, pending, failed, unseen)
            != (self.running, self.pending, self.failed, self.unseen);
        self.running = running;
        self.pending = pending;
        self.failed = failed;
        self.unseen = unseen;
        changed
    }

    /// Redraw on a count, not on a progress tick: a running job reports several times a second.
    fn recount(&mut self, cx: &mut Context<Self>) {
        if self.reread(cx) {
            cx.notify();
        }
    }

    /// A route that is no longer a place still said what it wanted; this is where it lands.
    fn honour_intent(&mut self, cx: &mut Context<Self>) {
        let navigator = Navigator::global(cx);
        // "activity" is the library's most-played listing, as the Dioxus Activity page was; the pulse button opens jobs.
        let wanted = match navigator.read(cx).intent() {
            Some("downloads") => Some(Which::Downloads),
            _ => None,
        };
        let Some(which) = wanted else { return };
        navigator.update(cx, |navigator, _| navigator.take_intent());
        self.set_open(Some(which), cx);
    }

    /// Open the notification centre, for a command with no route to redirect through.
    pub fn show_notifications(&mut self, cx: &mut Context<Self>) {
        self.set_open(Some(Which::Centre), cx);
    }

    fn set_open(&mut self, open: Option<Which>, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open == Some(Which::Downloads) {
            self.downloads.update(cx, |list, cx| list.opened(cx));
        }
        if open == Some(Which::Centre) {
            Notices::global(cx).update(cx, |notices, cx| notices.mark_seen(cx));
        }
        cx.notify();
    }

    fn trigger(
        &self,
        id: &'static str,
        glyph: &'static str,
        tip: SharedString,
        cx: &App,
    ) -> Button {
        Button::new(id)
            .custom(style::quiet_button(style::slate_400(cx), cx))
            .with_size(GLYPH * (4. / 3.))
            .size(style::chrome().button)
            .rounded(style::icon_corner(style::chrome().button))
            .icon(icons::icon(glyph))
            .tooltip(tip)
    }

    /// A phone's stand-in for a trigger: nothing to see or tap, only a corner for the popover to hang from.
    fn hidden_trigger(id: &'static str) -> Button {
        Button::new(id)
            .ghost()
            .with_size(px(0.))
            .size(px(0.))
            .p_0()
            .border_0()
            .opacity(0.)
    }

    fn popover(
        &self,
        which: Which,
        id: &'static str,
        glyph: &'static str,
        tip: SharedString,
        body: gpui_kit::AnyView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.open == Some(which);
        let side = components::skin::nav_position(store::layout(cx).nav.position);
        let room = phone_room(window, cx);
        let (trigger, width) = match self.phone_width {
            Some(width) => (Self::hidden_trigger(id), width),
            None => (self.trigger(id, glyph, tip, cx), POPOVER_WIDTH),
        };
        Popover::new(id)
            .map(|popover| match (self.phone_width.is_some(), side) {
                (true, _) => popover.anchor(Anchor::TopRight).mt(PHONE_DROP).max_h(room),
                (false, NavPosition::Top) => popover
                    .anchor(Anchor::TopRight)
                    .mt(style::chrome().button + px(6.)),
                (false, NavPosition::Left) => popover.anchor(Anchor::BottomLeft),
            })
            .p_0()
            .w(width)
            .rounded(style::radius_lg())
            .border_1()
            .border_color(style::white(style::BORDER, cx))
            .overflow_hidden()
            .open(open)
            .on_open_change(cx.listener(move |this, open: &bool, _, cx| {
                let next = match open {
                    true => Some(which),
                    false if this.open == Some(which) => None,
                    false => this.open,
                };
                this.set_open(next, cx);
            }))
            .trigger(trigger)
            .content(move |_, _, _| div().w_full().child(body.clone()))
            .into_any_element()
    }

    /// The count over a trigger, so something happening is visible without opening anything.
    fn badge(&self, count: usize, accent: gpui_kit::Hsla, cx: &App) -> Option<AnyElement> {
        self.corner_badge(count, accent, false, cx)
    }

    /// A failure badge reads `!` at the bottom-right, so it is not told apart by colour alone.
    fn corner_badge(
        &self,
        count: usize,
        accent: gpui_kit::Hsla,
        failure: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        if count == 0 {
            return None;
        }
        let label = match (failure, count > 9) {
            (true, _) => SharedString::new_static("!"),
            (false, true) => SharedString::new_static("9+"),
            (false, false) => SharedString::from(count.to_string()),
        };
        Some(
            div()
                .absolute()
                .when(failure, |badge| badge.bottom(px(-2.)))
                .when(!failure, |badge| badge.top(px(-2.)))
                .right(px(-2.))
                .min_w(BADGE)
                .h(BADGE)
                .px_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(accent)
                .text_size(style::text_10())
                .text_color(cx.theme().background)
                .child(label)
                .into_any_element(),
        )
    }
}

impl StatusCluster {
    /// The cluster's three lists as entries of a phone header's overflow menu, each with its count,
    /// opening the same popover the desktop's buttons open.
    pub fn phone_entries(this: &Entity<Self>, menu: PopupMenu, cx: &App) -> PopupMenu {
        let cluster = this.read(cx);
        let entries = [
            (
                Which::Activity,
                JOBS,
                counted(t("activity"), cluster.running),
            ),
            (
                Which::Downloads,
                icons::DOWNLOAD,
                counted(t("downloads"), cluster.pending + cluster.failed),
            ),
            (
                Which::Centre,
                BELL,
                counted(t("notifications"), cluster.unseen),
            ),
        ];
        entries
            .into_iter()
            .fold(menu, |menu, (which, glyph, label)| {
                let cluster = this.clone();
                menu.item(
                    components::menus::entry(
                        label,
                        Some(Icon::default().path(glyph).size(MENU_GLYPH)),
                        false,
                        cx,
                    )
                    .on_click(move |_, _, cx| {
                        if which == Which::Downloads {
                            Navigator::navigate(store::Route::Downloader, cx);
                            return;
                        }
                        let cluster = cluster.clone();
                        cx.defer(move |cx| {
                            cluster.update(cx, |this, cx| this.set_open(Some(which), cx));
                        });
                    }),
                )
            })
    }

    /// A phone's cluster, laid over the header's overflow button: no buttons of its own, only the
    /// badge that says something wants looking at, and the corner its popovers hang from.
    fn render_phone(&self, popovers: [AnyElement; 2], cx: &App) -> AnyElement {
        let badge = match (self.unseen, self.failed) {
            (0, 0) => None,
            (0, failed) => self.badge(failed, cx.theme().danger, cx),
            (unseen, _) => self.badge(unseen, cx.theme().primary, cx),
        };
        div()
            .size_full()
            .relative()
            .children(badge.map(|badge| {
                div()
                    .absolute()
                    .top(PHONE_BADGE_INSET)
                    .right(PHONE_BADGE_INSET)
                    .child(badge)
            }))
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .size_0()
                    .children(popovers),
            )
            .into_any_element()
    }
}

impl Render for StatusCluster {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timing = profile::render("status-cluster");
        self.phone_width = theme::mobile::is_compact(cx)
            .then(|| POPOVER_WIDTH.min(window.viewport_size().width - PHONE_MARGIN * 2.));
        let jobs = self.popover(
            Which::Activity,
            "status-activity",
            JOBS,
            counted(t("activity"), self.running),
            self.activity.clone().into(),
            window,
            cx,
        );
        let downloads_tip = match self.pending + self.failed {
            0 => t("downloads"),
            _ => t_with(
                "downloads_status",
                &[
                    ("pending", self.pending.to_string().into()),
                    ("failed", self.failed.to_string().into()),
                ],
            ),
        };
        let downloads = self
            .trigger("status-downloads", icons::DOWNLOAD, downloads_tip, cx)
            .on_click(|_, _, cx| Navigator::navigate(store::Route::Downloader, cx))
            .into_any_element();
        let centre = self.popover(
            Which::Centre,
            "status-notifications",
            BELL,
            t("notifications"),
            self.centre.clone().into(),
            window,
            cx,
        );
        if self.phone_width.is_some() {
            return self.render_phone([jobs, centre], cx);
        }
        let queued = self.badge(self.pending, cx.theme().primary, cx);
        let failed = self.corner_badge(self.failed, cx.theme().danger, true, cx);
        h_flex()
            .gap_0p5()
            .flex_shrink_0()
            .items_center()
            .child(div().relative().child(jobs).children(self.badge(
                self.running,
                cx.theme().warning,
                cx,
            )))
            .child(
                div()
                    .relative()
                    .child(downloads)
                    .children(queued)
                    .children(failed),
            )
            .child(div().relative().child(centre).children(self.badge(
                self.unseen,
                cx.theme().primary,
                cx,
            )))
            .into_any_element()
    }
}

fn counted(label: SharedString, count: usize) -> SharedString {
    match count {
        0 => label,
        count => SharedString::from(format!("{label} ({count})")),
    }
}

/// A popover's own heading, with whatever action belongs beside it.
pub(crate) fn header(title: SharedString, action: Option<AnyElement>, cx: &App) -> AnyElement {
    let mut heading = SectionHeading::new(title).heading(Heading::Label);
    if let Some(action) = action {
        heading = heading.trailing(action);
    }
    div()
        .w_full()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(style::white(style::BORDER, cx))
        .child(heading)
        .into_any_element()
}

/// Let a popover be opened from anywhere: a redirected route is what carries the request.
pub fn open_downloads(cx: &mut App) {
    Navigator::navigate(store::Route::Downloader, cx);
}

pub fn open_activity(cx: &mut App) {
    Navigator::navigate(store::Route::Activity, cx);
}
