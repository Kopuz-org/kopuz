//! The one cover card every grid draws, and its list-row form.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use api::{AlbumInfo, ArtistInfo, ArtworkRef, CatalogItemKind, PlaylistInfo};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, Window, div, px,
};
use store::layout::Pin;
use store::{CatalogCache, Navigator, Pictured, Route, Target};

use crate::cover::Cover;
use crate::cover_overlay::CoverOverlay;
pub use crate::cover_overlay::PlayState;
use crate::drag::{PinItemDrag, carry};
use crate::explicit::ExplicitBadge;
use crate::format::t_with;
use crate::icon_button::IconTone;
use crate::icons;
use crate::menu_button::{MenuButton, MenuVariant};
use crate::menus::{self, Picture, WithContextMenu as _};
use crate::motion;
use crate::phone;
use crate::style;
use crate::transport::PlayPauseButton;

/// The tile's element and its transition channels, keyed off its id rather than formatted.
const ROOT: u64 = 0;
const HOVER: u64 = 1;
const WASH: u64 = 2;
const COVER: u64 = 3;
const TITLE: u64 = 4;
const PLAY: u64 = 5;
const EXPLICIT: u64 = 6;
const TITLE_ID: u64 = 7;
const SUBTITLE_ID: u64 = 8;

/// What a click on a card or row does.
pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A cell's place in a roving group that owns the tab stop and draws the ring.
#[derive(Clone)]
pub struct Slot {
    /// The group's cursor is on this cell.
    pub cursor: bool,
    activate: Rc<RefCell<Option<OnClick>>>,
}

impl Slot {
    pub fn new(cursor: bool, activate: Rc<RefCell<Option<OnClick>>>) -> Self {
        Self { cursor, activate }
    }

    /// Run what the cursor cell's click does, as Enter on the group does.
    pub fn activate(&self, window: &mut Window, cx: &mut App) {
        let click = self.activate.borrow().clone();
        if let Some(click) = click {
            click(&ClickEvent::default(), window, cx);
        }
    }

    fn offer(&self, click: &Option<OnClick>) {
        if self.cursor {
            *self.activate.borrow_mut() = click.clone();
        }
    }
}

/// The check that marks a picked tile or row.
fn picked_badge(cx: &App) -> gpui_kit::Div {
    div()
        .size_5()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded_full()
        .bg(cx.theme().primary)
        .child(
            icons::icon(icons::CHECK)
                .size(px(12.))
                .text_color(cx.theme().primary_foreground),
        )
}

/// A name for assistive technology: `title`, then `second` when there is one.
pub(crate) fn spoken_name(title: &SharedString, second: &str) -> SharedString {
    match second.is_empty() {
        true => title.clone(),
        false => format!("{title}, {second}").into(),
    }
}

/// A card's `root` as the button it is to assistive technology.
fn spoken(
    root: Stateful<Div>,
    title: &SharedString,
    subtitle: Option<&SharedString>,
    selected: bool,
) -> Stateful<Div> {
    root.role(gpui_kit::Role::Button)
        .aria_label(spoken_name(title, subtitle.map_or("", |line| line)))
        .aria_selected(selected)
}

/// `card`, which can be dragged to the sidebar when `menu` is for something that can be pinned.
fn pin_draggable(card: Stateful<Div>, menu: Option<&Target>) -> Stateful<Div> {
    card.when_some(menu.and_then(Pin::of), |card, pin| {
        card.on_drag(PinItemDrag { pin }, |drag, grabbed, _, cx| {
            carry(drag, grabbed, cx)
        })
    })
}

/// How a card sits on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Frame {
    /// Cover and lines on the page itself, the cover washing under the pointer: shelves and grids of art.
    #[default]
    Bare,
    /// A raised, padded card whose menu shows on hover: the catalog grids.
    Card,
}

/// A cover with a title under it, in every grid of the app.
#[derive(IntoElement)]
pub struct Tile {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    artwork: Option<ArtworkRef>,
    size: Pixels,
    round: bool,
    placeholder: &'static str,
    frame: Frame,
    click: Option<OnClick>,
    menu: Option<Target>,
    play: Option<(PlayState, OnClick)>,
    corner: Option<AnyElement>,
    playing: bool,
    selected: bool,
    cursor: bool,
    tint: bool,
    zoom_speed: Duration,
    pictured: Option<Pictured>,
    explicit: bool,
    prefetch: Option<(CatalogItemKind, SharedString)>,
    tab_stop: bool,
    slot: Option<Slot>,
}

impl Tile {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            artwork: None,
            size: px(160.),
            round: false,
            placeholder: icons::MUSIC,
            frame: Frame::Bare,
            click: None,
            menu: None,
            play: None,
            corner: None,
            playing: false,
            selected: false,
            cursor: false,
            tint: false,
            zoom_speed: motion::SLOW,
            pictured: None,
            explicit: false,
            prefetch: None,
            tab_stop: true,
            slot: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }

    /// Whether the tile is a tab stop of its own; a roving group turns it off.
    pub fn tab_stop(mut self, on: bool) -> Self {
        self.tab_stop = on;
        self
    }

    /// Hand the tab stop and the ring to a roving group; the tile only offers its click to the cursor.
    pub fn slot(mut self, slot: Slot) -> Self {
        self.tab_stop = false;
        self.cursor = false;
        self.slot = Some(slot);
        self
    }

    /// The source marks it explicit, which the title line says with a badge.
    pub fn explicit(mut self, explicit: bool) -> Self {
        self.explicit = explicit;
        self
    }

    /// A catalog tile whose first page is fetched once the pointer rests on it, so playing it starts at once.
    pub fn prefetch(mut self, kind: CatalogItemKind, id: impl Into<SharedString>) -> Self {
        self.prefetch = Some((kind, id.into()));
        self
    }

    pub fn artwork(mut self, artwork: Option<&ArtworkRef>) -> Self {
        self.artwork = artwork.cloned();
        self
    }

    /// The cover's edge; a framed card adds its padding around it.
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Artists are round everywhere in the app.
    pub fn round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }

    pub fn placeholder(mut self, icon: &'static str) -> Self {
        self.placeholder = icon;
        self
    }

    pub fn frame(mut self, frame: Frame) -> Self {
        self.frame = frame;
        self
    }

    /// Where a click goes.
    pub fn route(self, route: Route) -> Self {
        self.on_click(move |_, _, cx| Navigator::navigate(route.clone(), cx))
    }

    /// What a click does, when it is more than a navigation.
    pub fn on_click(
        mut self,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some(Rc::new(click));
        self
    }

    /// What its menu acts on: right-click anywhere, and on a framed card a dots button too.
    pub fn menu(mut self, target: Option<Target>) -> Self {
        self.menu = target;
        self
    }

    /// A play button over the cover's corner, shown under the pointer or the keyboard.
    pub fn play(
        mut self,
        state: PlayState,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.play = Some((state, Rc::new(click)));
        self
    }

    /// A control over the cover's top corner, shown under the pointer or the keyboard.
    pub fn corner(mut self, corner: Option<impl IntoElement>) -> Self {
        self.corner = corner.map(IntoElement::into_any_element);
        self
    }

    /// What it names is playing: a badge on the cover, and the title in the accent.
    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The keyboard's place in a grid it walks itself.
    pub fn cursor(mut self, cursor: bool) -> Self {
        self.cursor = cursor;
        self
    }

    /// The title takes the accent under the pointer, as artists and playlists do upstream.
    pub fn tint(mut self, tint: bool) -> Self {
        self.tint = tint;
        self
    }

    /// What its picture is of, which lets a right-click on the cover copy or save it.
    pub fn pictured(mut self, of: Pictured) -> Self {
        self.pictured = Some(of);
        self
    }

    /// How long the cover's hover zoom takes.
    pub fn zoom_speed(mut self, duration: Duration) -> Self {
        self.zoom_speed = duration;
        self
    }

    /// The bare tile, named for assistive technology.
    pub(crate) fn spoken(&self, id: impl Into<ElementId>) -> Stateful<Div> {
        spoken(
            v_flex().id(id),
            &self.title,
            self.subtitle.as_ref(),
            self.selected,
        )
    }
}

impl RenderOnce for Tile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        profile::elements::built();
        let id = self.id.clone();
        let root = self.spoken(motion::channel(&id, ROOT));
        let framed = self.frame == Frame::Card;
        let radius = match (self.round, framed) {
            (true, _) => self.size / 2.,
            (false, true) => style::to_px(style::radius_lg(), window),
            (false, false) => style::to_px(style::radius_xl(), window),
        };
        let (hovered, pointer) = motion::hovered(motion::channel(&id, HOVER), window, cx);
        let focus = self
            .tab_stop
            .then(|| crate::focus::handle(format!("tile-focus:{id}"), window, cx));
        let focused = focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window));
        let within = focus
            .as_ref()
            .is_some_and(|handle| crate::focus::within(handle, window, cx));
        let wash = motion::color(
            motion::channel(&id, WASH),
            match (framed, self.selected, hovered || within) {
                (true, true, _) => style::selected(cx),
                (true, false, true) => style::white(style::HOVER, cx),
                (true, false, false) => style::white(style::RAISED, cx),
                (false, _, true) => style::black(0.2, cx),
                (false, _, false) => style::black(0., cx),
            },
            window,
            cx,
        );
        let title_ink = motion::color(
            motion::channel(&id, TITLE),
            match (self.playing, self.tint && hovered) {
                (true, _) => cx.theme().primary,
                (false, true) => cx.theme().primary_hover,
                (false, false) => cx.theme().foreground,
            },
            window,
            cx,
        );
        let play_shown = motion::amount(
            motion::channel(&id, PLAY),
            if hovered || within { 1. } else { 0. },
            motion::FAST,
            window,
            cx,
        );
        let touch = phone::is_touch(cx);
        let title_text = self.title.clone();
        // Only a card under the pointer or the keyboard, or still fading its button out, builds one.
        let play = self
            .play
            .filter(|_| play_shown > 0. && !touch)
            .map(|(state, click)| {
                PlayPauseButton::new(format!("{id}-play"))
                    .cover(state)
                    .on_click(move |event, window, cx| click(event, window, cx))
            });
        let click = self.click.clone();
        if let Some(slot) = &self.slot {
            slot.offer(&click);
        }
        let more_label = || {
            t_with(
                "more_actions_for",
                &[("name", title_text.to_string().into())],
            )
        };
        let trailing = (touch && !framed)
            .then(|| self.menu.clone())
            .flatten()
            .map(|target| {
                MenuButton::new(id.clone(), menus::menu_for(target))
                    .variant(MenuVariant::Icon {
                        size: phone::TOUCH_TARGET,
                        glyph: px(20.),
                        tone: IconTone::Scrim,
                    })
                    .label(more_label())
                    .into_any_element()
            });

        let picture = self
            .pictured
            .clone()
            .filter(|_| self.menu.is_some())
            .and_then(|of| Picture::new(self.artwork.as_ref(), of));
        let cover = CoverOverlay::new(
            id.clone(),
            Cover::new(self.artwork.as_ref())
                .size(self.size)
                .rounded(radius)
                .placeholder(self.placeholder)
                .zoom(motion::channel(&id, COVER), hovered)
                .zoom_speed(self.zoom_speed)
                .spot(picture.as_ref().map(Picture::spot)),
        )
        .radius(radius)
        .wash((!framed).then_some(wash))
        .playing(self.playing)
        .play(play)
        .play_shown(play_shown)
        .trailing(trailing)
        .corner(self.corner.filter(|_| hovered || within));

        let dots = self.menu.clone().filter(|_| framed).map(|target| {
            let dots = MenuButton::new(id.clone(), menus::menu_for(target)).label(more_label());
            let dots = match touch {
                true => dots.variant(MenuVariant::Icon {
                    size: phone::TOUCH_TARGET,
                    glyph: px(20.),
                    tone: IconTone::Scrim,
                }),
                false => dots
                    .variant(MenuVariant::Scrim)
                    .reveal(hovered || within || self.cursor),
            };
            dots.into_any_element()
        });
        // The dots share the last text line, so they never sit over the subtitle.
        let (title_dots, subtitle_dots) = match self.subtitle.is_some() {
            true => (None, dots),
            false => (dots, None),
        };
        let title_line = h_flex()
            .gap_1p5()
            .when(self.round, |line| line.justify_center())
            .child(
                div()
                    .id(motion::channel(&id, TITLE_ID))
                    .min_w_0()
                    .truncate()
                    .tooltip(tip(self.title.clone()))
                    .when(self.round, |line| line.text_center())
                    .map(|line| match framed {
                        true => line.font_weight(FontWeight::MEDIUM),
                        false => line.font_weight(FontWeight::BOLD),
                    })
                    .text_color(title_ink)
                    .child(self.title),
            )
            .when(self.explicit, |line| {
                line.child(ExplicitBadge::new(motion::channel(&id, EXPLICIT)))
            });
        let title_line = match title_dots {
            Some(dots) => h_flex()
                .w_full()
                .gap_1()
                .items_center()
                .child(title_line.flex_1().min_w_0())
                .child(dots)
                .into_any_element(),
            None => title_line.w_full().into_any_element(),
        };
        let subtitle_line = self.subtitle.map(|subtitle| {
            let line = div()
                .id(motion::channel(&id, SUBTITLE_ID))
                .truncate()
                .tooltip(tip(subtitle.clone()))
                .text_sm()
                .when(!framed, |line| line.font_weight(FontWeight::SEMIBOLD))
                .when(self.round, |line| line.text_center())
                .text_color(style::ink(style::TEXT_MUTED, cx))
                .child(subtitle);
            match subtitle_dots {
                Some(dots) => h_flex()
                    .w_full()
                    .gap_1()
                    .items_center()
                    .child(line.flex_1().min_w_0())
                    .child(dots)
                    .into_any_element(),
                None => line.w_full().into_any_element(),
            }
        });
        let lines = v_flex()
            .w(self.size)
            .when(!framed, |lines| lines.px_1().gap_1())
            .when(self.round, |lines| lines.items_center())
            .child(title_line)
            .children(subtitle_line);

        let root = match &focus {
            Some(focus) => crate::focus::tab_stop(root, focus),
            None => root,
        };
        let tile = pin_draggable(root, self.menu.as_ref())
            .relative()
            .flex_shrink_0()
            .map(|tile| match framed {
                true => tile.gap_3().p_4().rounded(style::radius_xl()).bg(wash),
                false => tile.gap_4(),
            })
            .when(click.is_some(), |tile| tile.cursor_pointer())
            .on_hover({
                let track = motion::track(pointer);
                let prefetch = self.prefetch;
                move |over, window, cx| {
                    track(over, window, cx);
                    if let Some((kind, id)) = &prefetch {
                        match *over {
                            true => CatalogCache::arm(*kind, id.to_string(), cx),
                            false => CatalogCache::disarm(id, cx),
                        }
                    }
                }
            })
            .when_some(click, |tile, click| {
                tile.on_click(move |event, window, cx| click(event, window, cx))
            })
            .child(cover)
            .child(lines)
            .when(self.selected, |tile| {
                let inset = if framed { px(24.) } else { px(8.) };
                tile.child(
                    div()
                        .absolute()
                        .top(inset)
                        .left(inset)
                        .child(picked_badge(cx)),
                )
            })
            .when(
                crate::focus::visible(focused, cx) || (self.cursor && crate::focus::keyboard(cx)),
                |tile| tile.child(crate::focus::ring(style::radius_xl(), cx)),
            );
        tile.with_context_menu(menus::pictured(self.menu.map(menus::menu_for), picture))
    }
}

/// The same thing as a list row: a thumb, two lines, and its menu at the end.
#[derive(IntoElement)]
pub struct TileRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    artwork: Option<ArtworkRef>,
    round: bool,
    placeholder: &'static str,
    lead: Option<SharedString>,
    detail: Option<SharedString>,
    click: Option<OnClick>,
    menu: Option<Target>,
    play: Option<(PlayState, OnClick)>,
    playing: bool,
    selected: bool,
    /// The keyboard cursor rests here, though focus is on the list around it.
    cursor: bool,
    thumb: bool,
    pictured: Option<Pictured>,
    tab_stop: bool,
    slot: Option<Slot>,
    carded: bool,
}

impl TileRow {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            artwork: None,
            round: false,
            placeholder: icons::MUSIC,
            lead: None,
            detail: None,
            click: None,
            menu: None,
            play: None,
            playing: false,
            selected: false,
            cursor: false,
            thumb: true,
            pictured: None,
            tab_stop: true,
            slot: None,
            carded: false,
        }
    }

    /// The row fills a card of its own, so it leaves no gap for a row under it.
    pub fn carded(mut self) -> Self {
        self.carded = true;
        self
    }

    /// Whether the row is a tab stop of its own; a roving group turns it off.
    pub fn tab_stop(mut self, on: bool) -> Self {
        self.tab_stop = on;
        self
    }

    /// Hand the tab stop and the ring to a roving group; the row only offers its click to the cursor.
    pub fn slot(mut self, slot: Slot) -> Self {
        self.tab_stop = false;
        self.cursor = false;
        self.slot = Some(slot);
        self
    }

    /// A rank before the thumb, for a list that is an ordering.
    pub fn lead(mut self, lead: impl Into<SharedString>) -> Self {
        self.lead = Some(lead.into());
        self
    }

    /// A muted note at the row's end, such as a year or a count.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.is_empty()).then_some(detail);
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }

    pub fn artwork(mut self, artwork: Option<&ArtworkRef>) -> Self {
        self.artwork = artwork.cloned();
        self
    }

    pub fn round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }

    pub fn placeholder(mut self, icon: &'static str) -> Self {
        self.placeholder = icon;
        self
    }

    pub fn route(self, route: Route) -> Self {
        self.on_click(move |_, _, cx| Navigator::navigate(route.clone(), cx))
    }

    pub fn on_click(
        mut self,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some(Rc::new(click));
        self
    }

    pub fn menu(mut self, target: Option<Target>) -> Self {
        self.menu = target;
        self
    }

    /// A play button before the menu, shown under the pointer; `state` says whether it would pause.
    pub fn play(
        mut self,
        state: PlayState,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.play = Some((state, Rc::new(click)));
        self
    }

    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    /// What its picture is of, which lets a right-click on the cover copy or save it.
    pub fn pictured(mut self, of: Pictured) -> Self {
        self.pictured = Some(of);
        self
    }

    /// Whether the row draws its cover thumbnail, which a setting turns off.
    pub fn thumb(mut self, thumb: bool) -> Self {
        self.thumb = thumb;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn cursor(mut self, cursor: bool) -> Self {
        self.cursor = cursor;
        self
    }

    /// The bare row, named for assistive technology.
    pub(crate) fn spoken(&self, id: impl Into<ElementId>) -> Stateful<Div> {
        spoken(
            h_flex().id(id),
            &self.title,
            self.subtitle.as_ref(),
            self.selected,
        )
    }
}

/// The edge of a row's thumb.
const ROW_THUMB: Pixels = px(48.);
/// `w-8 h-8` with a `text-xs` glyph, the play button at a row's end.
const ROW_PLAY: Pixels = px(32.);
const ROW_PLAY_GLYPH: Pixels = px(12.);

impl RenderOnce for TileRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        profile::elements::built();
        let id = self.id.clone();
        let (hovered, pointer) = motion::hovered(motion::channel(&id, HOVER), window, cx);
        let focus = self
            .tab_stop
            .then(|| crate::focus::handle(format!("row-focus:{id}"), window, cx));
        let focused = focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window));
        let within = focus
            .as_ref()
            .is_some_and(|handle| crate::focus::within(handle, window, cx));
        let wash = motion::color(
            motion::channel(&id, WASH),
            match (self.selected, hovered || within) {
                (true, _) => style::selected(cx),
                (false, true) => style::white(style::HOVER, cx),
                (false, false) => style::white(0., cx),
            },
            window,
            cx,
        );
        let picture = self
            .pictured
            .clone()
            .filter(|_| self.thumb && self.menu.is_some())
            .and_then(|of| Picture::new(self.artwork.as_ref(), of));
        let touch = phone::is_touch(cx);
        let title_text = self.title.clone();
        if let Some(slot) = &self.slot {
            slot.offer(&self.click);
        }
        let root = self.spoken(motion::channel(&id, ROOT));
        let root = match &focus {
            Some(focus) => crate::focus::tab_stop(root, focus),
            None => root,
        };
        let row = pin_draggable(root, self.menu.as_ref())
            .relative()
            .w_full()
            .gap_3()
            .items_center()
            .px_3()
            .py_2()
            .when(!self.carded, |row| row.mb_1())
            .rounded(style::radius_lg())
            .bg(wash)
            .when(self.selected, |row| row.child(picked_badge(cx)))
            .on_hover(motion::track(pointer))
            .when_some(self.click, |row, click| {
                row.cursor_pointer()
                    .on_click(move |event, window, cx| click(event, window, cx))
            })
            .when_some(self.lead, |row, lead| {
                row.child(
                    div()
                        .w(px(24.))
                        .flex_none()
                        .text_right()
                        // Tabular digits, so the numbers line up rather than wander by glyph width.
                        .font_family(crate::phone::mono_family(cx))
                        .text_xs()
                        .text_color(style::ink(style::TEXT_SUBTLE, cx))
                        .child(lead),
                )
            })
            .when(self.thumb, |row| {
                row.child(
                    Cover::new(self.artwork.as_ref())
                        .size(ROW_THUMB)
                        .rounded(match self.round {
                            true => ROW_THUMB / 2.,
                            false => style::thumb_radius(),
                        })
                        .placeholder(self.placeholder)
                        .spot(picture.as_ref().map(Picture::spot)),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id(motion::channel(&id, TITLE_ID))
                            .truncate()
                            .tooltip(tip(self.title.clone()))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(match self.playing {
                                true => cx.theme().primary,
                                false => cx.theme().foreground,
                            })
                            .child(self.title),
                    )
                    .when_some(self.subtitle, |lines, subtitle| {
                        lines.child(
                            div()
                                .id(motion::channel(&id, SUBTITLE_ID))
                                .truncate()
                                .tooltip(tip(subtitle.clone()))
                                .text_sm()
                                .text_color(style::ink(style::TEXT_MUTED, cx))
                                .child(subtitle),
                        )
                    }),
            )
            .when(self.playing, |row| {
                row.child(
                    icons::icon(icons::VOLUME)
                        .size(px(14.))
                        .text_color(cx.theme().primary),
                )
            })
            .when_some(self.detail, |row, detail| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .text_sm()
                        .text_color(style::ink(style::TEXT_MUTED, cx))
                        .child(detail),
                )
            })
            .when_some(
                self.play.filter(|_| (hovered || within) && !touch),
                |row, (state, click)| {
                    row.child(
                        PlayPauseButton::new(format!("{id}-play"))
                            .playing(state == PlayState::Playing)
                            .size(ROW_PLAY, ROW_PLAY_GLYPH)
                            .stop_propagation(true)
                            .on_click(move |event, window, cx| click(event, window, cx)),
                    )
                },
            )
            .when_some(self.menu.clone(), |row, target| {
                let more = t_with(
                    "more_actions_for",
                    &[("name", title_text.to_string().into())],
                );
                let dots = MenuButton::new(id.clone(), menus::menu_for(target)).label(more);
                let dots = match touch {
                    true => dots.variant(MenuVariant::Icon {
                        size: phone::TOUCH_TARGET,
                        glyph: px(20.),
                        tone: IconTone::Quiet,
                    }),
                    false => dots.variant(MenuVariant::Scrim).reveal(hovered || within),
                };
                row.child(div().flex_shrink_0().child(dots))
            })
            .when(
                (self.cursor && crate::focus::keyboard(cx)) || crate::focus::visible(focused, cx),
                |row| row.child(crate::focus::ring(style::radius_lg(), cx)),
            );
        row.with_context_menu(menus::pictured(self.menu.map(menus::menu_for), picture))
    }
}

/// The album tile: click opens the album, its menu is the album's.
pub fn album_tile(album: &AlbumInfo) -> Tile {
    Tile::new(album.id.clone(), album.title.clone())
        .subtitle(album.artist.clone())
        .artwork(album.artwork.as_ref())
        .pictured(Pictured::Album {
            artist: album.artist.clone().into(),
            title: album.title.clone().into(),
        })
        .placeholder(icons::DISC)
        .route(Route::Album(album.id.clone().into()))
        .menu(Some(Target::Album {
            id: album.id.clone().into(),
            title: album.title.clone().into(),
        }))
}

/// The album tile with its year under the title, for a listing that is not read by artist.
pub fn album_tile_dated(album: &AlbumInfo) -> Tile {
    let tile = album_tile(album);
    match album.year {
        0 => tile.subtitle(SharedString::default()),
        year => tile.subtitle(year.to_string()),
    }
}

/// The artist tile: round, click opens the artist.
pub fn artist_tile(artist: &ArtistInfo) -> Tile {
    Tile::new(artist.key.to_string(), artist.name.clone())
        .artwork(artist.artwork.as_ref())
        .pictured(Pictured::Artist(artist.name.clone().into()))
        .placeholder(icons::MIC)
        .round(true)
        .tint(true)
        .zoom_speed(motion::SLOWEST)
        .route(Route::Artist(artist.key.clone()))
        .menu(Some(Target::Artist {
            key: artist.key.clone(),
            name: artist.name.clone().into(),
        }))
}

/// The album as a list row: click opens the album, its year at the end.
pub fn album_row(album: &AlbumInfo) -> TileRow {
    TileRow::new(album.id.clone(), album.title.clone())
        .subtitle(album.artist.clone())
        .artwork(album.artwork.as_ref())
        .pictured(Pictured::Album {
            artist: album.artist.clone().into(),
            title: album.title.clone().into(),
        })
        .placeholder(icons::DISC)
        .detail(match album.year {
            0 => SharedString::default(),
            year => year.to_string().into(),
        })
        .route(Route::Album(album.id.clone().into()))
        .menu(Some(Target::Album {
            id: album.id.clone().into(),
            title: album.title.clone().into(),
        }))
}

/// The artist as a list row: a round thumb, click opens the artist.
pub fn artist_row(artist: &ArtistInfo) -> TileRow {
    TileRow::new(artist.key.clone(), artist.name.clone())
        .artwork(artist.artwork.as_ref())
        .pictured(Pictured::Artist(artist.name.clone().into()))
        .placeholder(icons::MIC)
        .round(true)
        .route(Route::Artist(artist.key.clone()))
        .menu(Some(Target::Artist {
            key: artist.key.clone(),
            name: artist.name.clone().into(),
        }))
}

/// The playlist tile: click opens the playlist.
pub fn playlist_tile(playlist: &PlaylistInfo) -> Tile {
    Tile::new(playlist.id.clone(), playlist.name.clone())
        .artwork(playlist.artwork.as_ref())
        .pictured(Pictured::Playlist(playlist.name.clone().into()))
        .placeholder(icons::LIST)
        .tint(true)
        .zoom_speed(motion::SLOWEST)
        .route(Route::Playlist(playlist.id.clone().into()))
}

/// The wrapping grid every tile page lays its tiles out in.
pub fn tile_grid() -> gpui_kit::Div {
    div().flex().flex_wrap().gap_6()
}

/// The full text of a line the card's width cuts short.
fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, Context, Render, TestAppContext, VisualTestContext};

    use super::*;

    struct Rows;

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            crate::focus::watch(div())
                .size_full()
                .children(["one", "two"].map(|id| {
                    TileRow::new(id, id)
                        .play(PlayState::Idle, |_, _, _| {})
                        .menu(Some(Target::None))
                }))
        }
    }

    #[gpui_kit::test]
    fn tab_goes_through_a_rows_buttons_to_the_next_row(cx: &mut TestAppContext) {
        crate::a11y_tests::boot(cx);
        cx.update(crate::focus::watch_tab);
        let view = cx.update(|cx| cx.new(|_| Rows));
        let root = cx.add_window(|window, cx| gpui_kit::component::Root::new(view, window, cx));
        let mut cx = VisualTestContext::from_window(root.into(), cx);
        cx.simulate_click(gpui_kit::point(px(80.), px(10.)), Default::default());
        // Each row, its play button and its dots.
        let mut stops = Vec::new();
        for _ in 0..6 {
            let stop = cx.update(|window, cx| window.focused(cx));
            assert!(stop.is_some() && !stops.contains(&stop), "{}", stops.len());
            stops.push(stop);
            cx.simulate_keystrokes("tab");
        }
    }
}
