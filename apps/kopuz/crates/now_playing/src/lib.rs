//! One now-playing entity, drawn at three sizes: the bar, the sheet that grows out of it, and the mini window.

mod bar;
mod devices;
mod lyrics_view;
mod meta;
mod mini;
mod output;
mod panel;
mod phone;
mod queue_drop;
mod queue_selection;
mod queue_view;
mod quick;
mod seek;
mod settings;
mod sheet;
mod stage;
mod swap;
mod transport;
mod video;
mod volume;
mod window;

use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Global, IntoElement, Pixels,
    Render, Subscription, Task, Window,
};
use store::layout::SheetTab;
use store::{Chrome, ConfigModel, FavoritesModel, HubModel, PlayerModel, QueueModel, SourcesModel};

pub use bar::{bar_height, utility_metrics};
pub use lyrics_view::LyricsView;
pub use queue_drop::play_paths;
pub use queue_view::{ClearQueueSelection, QueueView};
pub use settings::register as register_settings;
pub use stage::{stage_is_open, toggle_stage};
pub use window::{MiniWindow, close_mini, is_open as mini_is_open, open_mini, toggle_mini};

use seek::{Layout, PlayheadClock, SeekRow};

const VOLUME_STEP: f32 = 0.001;

#[cfg(test)]
mod playhead_tests;

/// Which of the sizes one entity is drawn at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    /// The bar across the bottom, always there.
    Bar,
    SheetBar,
    /// The sheet the bar grows into, over the page.
    Sheet,
    /// The same queue and lyrics, docked beside the content instead.
    Panel,
    /// The ~380×148 window that floats over everything else.
    Mini,
}

/// Where the bar's cover sits on screen, so the sheet's hero can travel out of it.
#[derive(Default)]
struct CoverSlot(Option<Bounds<Pixels>>);

impl Global for CoverSlot {}

fn remember_cover_slot(bounds: Bounds<Pixels>, cx: &mut App) {
    cx.default_global::<CoverSlot>().0 = Some(bounds);
}

fn cover_slot(cx: &App) -> Option<Bounds<Pixels>> {
    cx.try_global::<CoverSlot>().and_then(|slot| slot.0)
}

/// How many rows the main bar is drawn in, for `bar_height`.
#[derive(Default, Clone, Copy, PartialEq)]
pub(crate) struct BarRows {
    pub two: bool,
    pub seek_below: bool,
}

impl Global for BarRows {}

/// Which view the compact mini-player displays above its transport bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum MiniTab {
    #[default]
    Artwork,
    Lyrics,
    Queue,
}

/// The player, in whichever size it was built for. Every part is written once and drawn by each.
pub struct NowPlaying {
    presentation: Presentation,
    mini_tab: MiniTab,
    sheet_focus: sheet::ModalFocus,
    /// Follows the playhead on its own, so a tick never rebuilds this entity.
    seek: Option<Entity<SeekRow>>,
    clock: Option<Entity<PlayheadClock>>,
    volume: Entity<SliderState>,
    /// Whether the pointer is holding the level, which the daemon's own echo must not undo.
    volume_held: bool,
    tab: SheetTab,
    default_tab: SheetTab,
    /// The phone player's queue or lyrics, shown in place of the artwork; `None` is the artwork.
    phone_tab: Option<SheetTab>,
    /// How far a finger has dragged the phone's bar sideways, toward the next or previous track.
    bar_drag: Pixels,
    /// How far a finger has pulled the phone's player down, toward closing it, and whether one still is.
    sheet_drag: Pixels,
    sheet_pulling: bool,
    /// What the docked column has been dragged to, once it has been.
    panel_width: Option<Pixels>,
    /// Where the sheet and its hero cover landed last frame, so the cover can travel into it.
    root: Option<Bounds<Pixels>>,
    hero: Option<Bounds<Pixels>>,
    /// The bar's measured width this frame, which every fit below answers to.
    bar_room: Pixels,
    /// Where the sheet's stage landed last frame, so the hero can be sized square inside it.
    stage: Option<Bounds<Pixels>>,
    /// The phone player's artwork area as last laid out.
    phone_room: Option<Bounds<Pixels>>,
    /// The height the phone player's title block took last frame.
    phone_title: Pixels,
    /// Whether the pan now running began in the system's back-gesture strip.
    pan_from_edge: bool,
    /// The track this surface last drew, and the one still fading out under it.
    swap: swap::TrackSwap,
    /// The sheet's own fade, so it can fold away before the shell takes it down.
    sheet_fade: components::motion::Fade,
    detached: bool,
    /// The tab body drawn last and the one it is crossfading from.
    tab_drawn: Option<SheetTab>,
    tab_leaving: Option<SheetTab>,
    tab_fade: components::motion::Fade,
    /// Why the last device read failed, so the popover does not pass it off as no devices.
    devices_error: Option<gpui_kit::SharedString>,
    devices_open: bool,
    devices: Vec<api::ExternalDevice>,
    devices_loading: bool,
    /// The device just picked (None is this app), marked until the refreshed list lands.
    selecting: Option<Option<String>>,
    outputs_open: bool,
    outputs: Vec<api::OutputDevice>,
    outputs_loading: bool,
    outputs_error: Option<gpui_kit::SharedString>,
    /// The cut asked for and the track it was asked on, shown pressed until the swap lands.
    requested_version: Option<(String, api::TrackVersion)>,
    video: Option<(Entity<video::MusicVideo>, Subscription)>,
    queue: Option<Entity<QueueView>>,
    lyrics: Option<Entity<LyricsView>>,
    /// The plugin tab last picked, kept while another tab shows.
    plugin_tab: Option<Entity<components::plugin_ui::PluginTab>>,
    sheet_bar: Option<Entity<NowPlaying>>,
    // Around the mini player's corner buttons, so keyboard focus shows them as hover does.
    corner_focus: FocusHandle,
    // Around the sheet's controls, which "Automatic" fades until hovered or focused.
    controls_focus: FocusHandle,
    /// The bar's button for plugin controls; only the main bar has one.
    quick: Option<(Entity<quick::QuickControls>, Subscription)>,
    _devices_fetch: Option<Task<()>>,
    _outputs_fetch: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl NowPlaying {
    /// The bar's size preset; every other surface keeps its own measures.
    fn scale(&self, cx: &App) -> f32 {
        match self.presentation {
            Presentation::Bar => store::layout(cx).player.size.scale(),
            _ => 1.,
        }
    }

    /// The bar across the bottom of the window.
    pub fn bar(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(Presentation::Bar, window, cx)
    }

    /// The sheet that grows out of the bar, over the page.
    pub fn sheet(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(Presentation::Sheet, window, cx)
    }

    pub fn detached_sheet(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(Presentation::Sheet, window, cx);
        this.detached = true;
        // No main sheet opens this one, so it starts open and stays open until its window goes.
        this.sheet_focus.set_open(true, window, cx);
        this.sync_video(cx);
        this
    }

    /// The docked queue-and-lyrics column beside the content.
    pub fn panel(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(Presentation::Panel, window, cx)
    }

    /// The compact surface the mini window draws.
    pub fn mini(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(Presentation::Mini, window, cx)
    }

    fn new(presentation: Presentation, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let level = PlayerModel::global(cx).read(cx).volume();
        let volume = cx.new(|_| fraction_state(VOLUME_STEP, level));
        let holds_tabs = matches!(
            presentation,
            Presentation::Sheet | Presentation::Panel | Presentation::Mini
        );
        let mini = presentation == Presentation::Mini;
        let seek = (presentation != Presentation::Panel).then(|| {
            let layout = if mini {
                Layout::BarOnly
            } else {
                Layout::Clocked
            };
            let scaled = presentation == Presentation::Bar;
            cx.new(|cx| SeekRow::new(layout, scaled, window, cx))
        });
        let clock = seek
            .as_ref()
            .filter(|_| mini)
            .map(|seek| cx.new(|cx| PlayheadClock::new(seek, cx)));

        let subscriptions = vec![
            cx.subscribe_in(&volume, window, Self::on_volume),
            cx.observe_in(&PlayerModel::global(cx), window, |this, _, window, cx| {
                this.sync(window, cx);
            }),
            cx.observe_in(&Chrome::global(cx), window, |this, chrome, window, cx| {
                if this.presentation == Presentation::Sheet {
                    let open = this.detached || chrome.read(cx).is_sheet_open();
                    // Forgetting the landing makes the cover head for the bar now and fly out of it on every open.
                    if !open {
                        this.hero = None;
                    }
                    this.sheet_focus.set_open(open, window, cx);
                    this.sync_video(cx);
                }
                cx.notify();
            }),
            cx.observe(&QueueModel::global(cx), |_, _, cx| cx.notify()),
            // Plugin tabs come and go as their plugins are turned on and off.
            cx.observe(
                &store::plugin_actions::PluginActions::global(cx),
                |_, _, cx| cx.notify(),
            ),
            cx.observe(&FavoritesModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&ConfigModel::global(cx), |this, _, cx| {
                this.forget_devices(cx);
                cx.notify();
            }),
            cx.observe(&HubModel::global(cx), |this, _, cx| {
                this.forget_devices(cx);
                cx.notify();
            }),
            cx.observe(&store::LayoutModel::global(cx), |this, _, cx| {
                let next_default = store::layout(cx).sheet.tab;
                if next_default != this.default_tab {
                    this.default_tab = next_default;
                    this.tab = next_default;
                }
                cx.notify();
            }),
            cx.observe(&SourcesModel::global(cx), |this, _, cx| {
                this.forget_devices(cx);
                this.sync_video(cx);
                cx.notify();
            }),
            cx.observe(&link::Link::connection(cx), |this, _, cx| {
                this.sync_video(cx)
            }),
        ];

        Self {
            presentation,
            mini_tab: MiniTab::Artwork,
            sheet_focus: sheet::ModalFocus::new(cx),
            seek,
            clock,
            volume,
            volume_held: false,
            tab: store::layout(cx).sheet.tab,
            default_tab: store::layout(cx).sheet.tab,
            phone_tab: None,
            bar_drag: Pixels::ZERO,
            sheet_drag: Pixels::ZERO,
            sheet_pulling: false,
            panel_width: store::layout(cx).interface.queue_width.map(gpui_kit::px),
            root: None,
            hero: None,
            bar_room: Pixels::ZERO,
            stage: None,
            phone_room: None,
            phone_title: Pixels::ZERO,
            pan_from_edge: false,
            sheet_fade: components::motion::Fade::hidden(),
            detached: false,
            plugin_tab: None,
            tab_drawn: None,
            tab_leaving: None,
            tab_fade: components::motion::Fade::shown(),
            swap: {
                let mut swap = swap::TrackSwap::default();
                swap.follow(PlayerModel::global(cx).read(cx).track());
                swap
            },
            devices_error: None,
            devices_open: false,
            devices: Vec::new(),
            devices_loading: false,
            selecting: None,
            outputs_open: false,
            outputs: Vec::new(),
            outputs_loading: false,
            outputs_error: None,
            requested_version: None,
            video: None,
            queue: holds_tabs.then(|| cx.new(|cx| QueueView::new(window, cx))),
            lyrics: holds_tabs.then(|| {
                let sheet = presentation == Presentation::Sheet;
                cx.new(|cx| LyricsView::new(sheet, window, cx))
            }),
            sheet_bar: (presentation == Presentation::Sheet)
                .then(|| cx.new(|cx| Self::new(Presentation::SheetBar, window, cx))),
            corner_focus: cx.focus_handle(),
            controls_focus: cx.focus_handle(),
            quick: (presentation == Presentation::Bar).then(|| {
                let quick = cx.new(|cx| quick::QuickControls::new(window, cx));
                let subscription = cx.observe(&quick, |_, _, cx| cx.notify());
                (quick, subscription)
            }),
            _devices_fetch: None,
            _outputs_fetch: None,
            _subscriptions: subscriptions,
        }
    }

    /// Carry the daemon's level into the slider the pointer is not holding.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let playing = PlayerModel::global(cx).read(cx).track().cloned();
        self.swap.follow(playing.as_ref());
        self.sync_video(cx);
        if let Some((key, cut)) = &self.requested_version
            && playing
                .as_ref()
                .is_none_or(|track| track.key != *key || track.version() == Some(*cut))
        {
            self.requested_version = None;
        }
        if !self.volume_held {
            let shown = PlayerModel::global(cx).read(cx).volume();
            self.volume
                .update(cx, |state, cx| state.set_value(shown, window, cx));
        }
        cx.notify();
    }

    /// Whether the sheet is still on screen, opening, open or folding away.
    pub fn sheet_visible(&self) -> bool {
        self.sheet_fade.is_visible()
    }

    fn track(&self, cx: &App) -> Option<api::TrackInfo> {
        PlayerModel::global(cx).read(cx).track().cloned()
    }
}

/// Whether the bar has anything to show: a track loaded, or a queue waiting to play. The phone drops the
/// bar, and the room it takes, without either; the desktop bar is always there.
pub fn has_content(cx: &App) -> bool {
    PlayerModel::global(cx).read(cx).track().is_some()
        || !QueueModel::global(cx).read(cx).is_empty()
}

/// A slider over the 0..1 fraction of something, since a `SliderState`'s range is fixed at build time.
fn fraction_state(step: f32, start: f32) -> SliderState {
    components::settings::slider_state(0., 1., step, start)
}

fn played_fraction(player: &PlayerModel) -> f32 {
    match track_duration_ms(player) {
        Some(total) => (player.position_ms() as f64 / total as f64).clamp(0., 1.) as f32,
        None => 0.,
    }
}

/// A playable length, so radio (which reports none) and a stopped player both answer `None`.
fn track_duration_ms(player: &PlayerModel) -> Option<u64> {
    player
        .duration_ms()
        .filter(|total| *total > 0 && *total != u64::MAX)
}

impl Render for NowPlaying {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timing = profile::render("now_playing");
        match self.presentation {
            Presentation::Bar | Presentation::SheetBar => self.render_bar(window, cx),
            Presentation::Sheet => self.render_sheet(window, cx),
            Presentation::Panel => self.render_panel(window, cx),
            Presentation::Mini => self.render_mini(window, cx),
        }
    }
}

impl NowPlaying {
    fn on_volume(
        &mut self,
        _: &Entity<SliderState>,
        event: &SliderEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = match event {
            SliderEvent::Change(value) => {
                self.volume_held = true;
                value.end()
            }
            SliderEvent::Release(value) => {
                self.volume_held = false;
                value.end()
            }
        };
        PlayerModel::global(cx).update(cx, |player, cx| player.set_volume(shown, cx));
    }
}

fn seekable_duration_ms(cx: &App) -> Option<u64> {
    let player = PlayerModel::global(cx);
    let player = player.read(cx);
    if player.is_loading() {
        return None;
    }
    track_duration_ms(player)
}
