//! The one track row every table draws, and the lead, thumb, title and link cells it is built from.

use std::rc::Rc;
use std::time::Duration;

use api::{ArtistCredit, ArtworkRef, TrackInfo};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Div, ElementId, Entity, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, Length, MouseButton, ParentElement as _, RenderOnce,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Task, Window, div, px,
};
use store::{Pictured, Route};

use crate::columns::{self, Layout};
use crate::cover::Cover;
use crate::explicit::ExplicitBadge;
use crate::format::known_duration;
use crate::icons;
use crate::lead;
use crate::link::{Link, Tone};
use crate::menu_button::MenuButton;
use crate::menus::{self, Picture, Spot, WithContextMenu as _};
use crate::motion;
use crate::phone;
use crate::reorder::ReorderDropZones;
use crate::style;
use crate::track_list::TrackDrag;

// The row is the hover group, so the number can step aside for the play glyph.
const ROW_GROUP: &str = "track-row";

/// How long a press is held before it picks the row instead of playing it; the Dioxus row waited as long.
const LONG_PRESS: Duration = Duration::from_millis(600);

/// What a press on a row does.
pub type OnRowClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// What ticking a row's box does.
pub type OnPick = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
/// What holding a row down does.
pub type OnLongPress = Rc<dyn Fn(&mut Window, &mut App)>;
pub use crate::menus::Menu as RowMenu;

/// A track on its table's columns; whoever holds the rows says what is picked, playing and pressed.
#[derive(IntoElement)]
pub struct TrackRow {
    slot: usize,
    title: SharedString,
    artist: SharedString,
    credits: Vec<ArtistCredit>,
    album: SharedString,
    genre: SharedString,
    explicit: bool,
    artist_route: Option<Route>,
    album_route: Option<Route>,
    artwork: Option<ArtworkRef>,
    length: SharedString,
    format: SharedString,
    sample_rate: SharedString,
    bit_depth: SharedString,
    bitrate: SharedString,
    plays: u64,
    rating: u8,
    columns: Layout,
    height: Length,
    lead: Option<SharedString>,
    cover: bool,
    stored: bool,
    cached: bool,
    playing: bool,
    selected: bool,
    picking: bool,
    cursor: bool,
    stacked: bool,
    drag: Option<TrackDrag>,
    zones: Option<ReorderDropZones>,
    click: Option<OnRowClick>,
    pick: Option<OnPick>,
    long_press: Option<OnLongPress>,
    play: Option<lead::OnPlay>,
    menu: Option<RowMenu>,
}

impl TrackRow {
    /// `slot` is where the row sits in its list, which keys its tweens and its menu's open flag.
    pub fn new(track: &TrackInfo, slot: usize) -> Self {
        Self {
            slot,
            title: track.title.clone().into(),
            artist: track.artist.clone().into(),
            credits: track.credits.clone(),
            album: track.album.clone().into(),
            genre: SharedString::default(),
            explicit: track.explicit,
            artist_route: Route::artist_of(track),
            album_route: (!track.album_id.is_empty())
                .then(|| Route::Album(track.album_id.clone().into())),
            artwork: track.artwork.clone(),
            length: known_duration(track.duration_secs().map(|secs| secs * 1000)),
            format: track.format.clone().unwrap_or_default().into(),
            sample_rate: crate::format::sample_rate(track.khz),
            bit_depth: crate::format::bit_depth(track.bit_depth),
            bitrate: crate::format::bitrate(track.bitrate),
            plays: 0,
            rating: 0,
            columns: columns::standard(true),
            height: style::row_height().into(),
            lead: None,
            cover: true,
            stored: false,
            cached: track.cached,
            playing: false,
            selected: false,
            picking: false,
            cursor: false,
            stacked: false,
            drag: None,
            zones: None,
            click: None,
            pick: None,
            long_press: None,
            play: None,
            menu: None,
        }
    }

    pub fn columns(mut self, columns: Layout) -> Self {
        self.columns = columns;
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    /// The number in the lead cell; none leaves it blank until the row plays.
    pub fn lead(mut self, lead: Option<SharedString>) -> Self {
        self.lead = lead;
        self
    }

    /// Whether an offline copy exists, shown as a corner mark on the cover.
    pub fn stored(mut self, stored: bool) -> Self {
        self.stored = stored;
        self
    }

    pub fn cover(mut self, cover: bool) -> Self {
        self.cover = cover;
        self
    }

    /// What the genre column reads; a track row carries none, so its album's comes from the page.
    pub fn genre(mut self, genre: impl Into<SharedString>) -> Self {
        self.genre = genre.into();
        self
    }

    /// What the plays column reads, when it is shown.
    pub fn plays(mut self, plays: u64) -> Self {
        self.plays = plays;
        self
    }

    /// What the rating column reads, in stars; 0 is unrated.
    pub fn rating(mut self, stars: u8) -> Self {
        self.rating = stars;
        self
    }

    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A selection is being built, so the lead is a box to tick.
    pub fn picking(mut self, picking: bool) -> Self {
        self.picking = picking;
        self
    }

    /// The keyboard is on this row.
    pub fn cursor(mut self, cursor: bool) -> Self {
        self.cursor = cursor;
        self
    }

    /// Draw the two-line row on a desktop too, for a table with no room for columns.
    pub fn stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self
    }

    /// What dragging the row carries, such as the selection it is part of.
    pub fn drag(mut self, drag: TrackDrag) -> Self {
        self.drag = Some(drag);
        self
    }

    /// The strips over the row that take a drop and draw where it lands.
    pub fn drop_zones(mut self, zones: ReorderDropZones) -> Self {
        self.zones = Some(zones);
        self
    }

    pub fn on_click(
        mut self,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some(Rc::new(click));
        self
    }

    pub fn on_pick(mut self, pick: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }

    /// What holding the row down does, which is how a touch or a mouse hold starts a selection.
    pub fn on_long_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.long_press = Some(Rc::new(press));
        self
    }

    /// What the hover ▷ does; without it the row has no play button of its own.
    pub fn on_play(mut self, play: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.play = Some(Rc::new(play));
        self
    }

    pub fn menu(mut self, menu: RowMenu) -> Self {
        self.menu = Some(menu);
        self
    }
}

/// A hold in progress, and whether one ran out, so the release that ends it does not also play the row.
#[derive(Default)]
struct Press {
    timer: Option<Task<()>>,
    fired: bool,
}

impl Press {
    /// Each press starts clean, so a hold that ran out and was released off the row swallows nothing later.
    fn begin(&mut self, timer: Option<Task<()>>) {
        self.fired = false;
        self.timer = timer;
    }

    /// Whether the click ending this press is the release of a long press, which must not also play the row.
    fn swallows_click(&mut self) -> bool {
        std::mem::take(&mut self.fired)
    }
}

/// Release, drag or leaving stops the hold; `fired` stays for the click that follows a release.
fn cancel(press: &Entity<Press>, cx: &mut App) {
    press.update(cx, |press, _| press.timer = None);
}

impl RenderOnce for TrackRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        profile::elements::built();
        let slot = self.slot;
        let accent = cx.theme().primary;
        let touch = phone::is_touch(cx);
        let wash = match (self.playing, self.selected) {
            (_, true) => style::selected(cx),
            (true, false) => style::accent(style::PLAYING, cx),
            (false, false) => style::white(0., cx),
        };
        let wash = match touch {
            true => wash,
            false => motion::color(motion::row_id("track-row-wash", slot), wash, window, cx),
        };
        let title_ink = match self.playing {
            true => accent,
            false => style::white(style::TEXT_STRONG, cx),
        };
        let title_ink = match touch {
            true => title_ink,
            false => motion::color(
                motion::row_id("track-row-title", slot),
                title_ink,
                window,
                cx,
            ),
        };
        let mark = CopyMark::of(self.stored, self.cached);
        let opacity = if mark.is_some() && !self.playing {
            1.
        } else {
            0.
        };
        let opacity = match touch {
            true => opacity,
            false => motion::amount(
                motion::row_id("track-row-badge", slot),
                opacity,
                motion::FAST,
                window,
                cx,
            ),
        };
        let badge = mark.map(|mark| Badge {
            id: motion::row_id("track-row-mark", slot),
            mark,
            opacity,
        });
        let picture = Picture::new(
            self.artwork.as_ref().filter(|_| self.cover),
            Pictured::Track {
                artist: self.artist.clone(),
                title: self.title.clone(),
            },
        );
        let spot = picture.as_ref().map(Picture::spot);
        let rows = crate::skin::arrangement().rows;
        let mut cover = self
            .cover
            .then(|| thumb(self.artwork.as_ref(), spot, badge, window, cx).mr(rows.cover_gap));
        let lead_ink = match self.playing {
            true => accent,
            false => style::white(rows.number, cx),
        };

        // Upstream the wash is an inline style, which outranks `hover:bg-white/5`; a refinement does not.
        let hover_wash = (!self.playing && !self.selected).then(|| style::white(rows.hover, cx));
        let ring = rows
            .hover_ring
            .filter(|_| !self.cursor)
            .map(|ring| style::white(ring, cx));
        let press = window.use_keyed_state(("track-row-press", slot), cx, |_, _| Press::default());
        let long_press = self.long_press.filter(|_| !self.picking);
        let zones = self.zones;
        let row = columns::frame()
            .id(("track-row", slot))
            .group(ROW_GROUP)
            .relative()
            .h(self.height)
            .rounded(style::radius_lg())
            .bg(wash)
            .when_some(self.drag, |row, drag| {
                let press = press.clone();
                row.on_drag(drag, move |drag, _, _, cx| {
                    cancel(&press, cx);
                    cx.new(|_| drag.clone())
                })
            })
            // Picking mode has no hold, but a hold that entered it may still have a release to forget.
            .on_mouse_down(MouseButton::Left, {
                let (down, long_press) = (press.clone(), long_press.clone());
                move |_, window, cx| {
                    let timer = long_press.clone().map(|long_press| {
                        let held = down.clone();
                        window.spawn(cx, async move |cx| {
                            cx.background_executor().timer(LONG_PRESS).await;
                            cx.update(|window, cx| {
                                held.update(cx, |press, _| press.fired = true);
                                long_press(window, cx);
                            })
                            .ok();
                        })
                    });
                    down.update(cx, |press, _| press.begin(timer));
                }
            })
            .when(long_press.is_some(), |row| {
                let (up, left) = (press.clone(), press.clone());
                row.on_mouse_up(MouseButton::Left, move |_, _, cx| cancel(&up, cx))
                    .on_hover(move |over, _, cx| {
                        if !*over {
                            cancel(&left, cx);
                        }
                    })
            })
            // The ring sits in a border that is always there, so the hover moves nothing.
            .when(ring.is_some(), |row| {
                row.border_1().border_color(style::white(0., cx))
            })
            .when(hover_wash.is_some() || ring.is_some(), |row| {
                row.hover(|row| {
                    let row = match hover_wash {
                        Some(wash) => row.bg(wash),
                        None => row,
                    };
                    match ring {
                        Some(ring) => row.border_color(ring),
                        None => row,
                    }
                })
            })
            .when(self.cursor, |row| {
                let edge = match crate::focus::keyboard(cx) {
                    true => cx.theme().ring,
                    false => style::white(0., cx),
                };
                row.border_1().border_color(edge)
            })
            .when_some(self.click, |row, click| {
                row.on_click(move |event, window, cx| {
                    if press.update(cx, |press, _| press.swallows_click()) {
                        return;
                    }
                    click(event, window, cx)
                })
            });

        let compact = phone::is_compact(cx);
        if compact || self.stacked {
            let subtitle = subtitle(&self.artist, &self.album, &self.length, compact);
            let subtitle_ink = style::slate_500(cx);
            let row = TwoLine {
                slot,
                row,
                cover: cover.take(),
                title: self.title.clone(),
                subtitle,
                subtitle_ink,
                title_ink,
                explicit: self.explicit,
                picking: self.picking,
                selected: self.selected,
                pick: self.pick,
                playing: self.playing,
                lead: self.lead,
                lead_ink,
                play: self.play.clone().filter(|_| !touch),
                menu: self.menu.clone(),
                zones,
                compact,
            }
            .build(cx);
            return row.with_context_menu(menus::pictured(self.menu, picture));
        }

        let mut row = row.child(
            columns::fixed(columns::index())
                .relative()
                .justify_center()
                .map(|cell| match (self.picking, self.pick) {
                    (true, Some(pick)) => cell.child(
                        Checkbox::new(("track-pick", slot))
                            .checked(self.selected)
                            .on_click(move |checked, window, cx| pick(checked, window, cx)),
                    ),
                    _ => cell.children(lead::lead_or_play(
                        ("track-lead-play", slot),
                        ROW_GROUP,
                        self.playing,
                        self.lead,
                        lead_ink,
                        self.play.clone().filter(|_| !touch),
                    )),
                }),
        );

        for shown in self.columns.iter() {
            let cell = columns::sized(shown).when(shown.spec.align_end, |cell| cell.justify_end());
            row = row.child(match shown.spec.id {
                "title" => cell
                    .children(cover.take())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .flex_1()
                            .min_w_0()
                            .child(title(("track-title", slot), self.title.clone(), title_ink))
                            .when(self.explicit, |line| {
                                line.child(ExplicitBadge::new(("track-explicit", slot)))
                            }),
                    )
                    .into_any_element(),
                "artist" => artist_cell(
                    cell,
                    slot,
                    &self.artist,
                    &self.credits,
                    self.artist_route.as_ref(),
                    cx,
                ),
                "album" => link(
                    cell,
                    ("track-album", slot),
                    self.album.clone(),
                    self.album_route.clone(),
                ),
                "genre" => dim(cell, cx)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(match self.genre.is_empty() {
                                true => SharedString::new_static("-"),
                                false => self.genre.clone(),
                            }),
                    )
                    .into_any_element(),
                // A track that has been played wears the flame, and its count reads brighter.
                "plays" => dim(cell, cx)
                    .gap_2()
                    .when(self.plays > 0, |cell| {
                        cell.text_color(cx.theme().foreground).child(
                            icons::icon(icons::FLAME)
                                .size(px(10.))
                                .text_color(cx.theme().warning.opacity(0.8)),
                        )
                    })
                    .child(self.plays.to_string())
                    .into_any_element(),
                "rating" => dim(cell, cx)
                    .child(crate::format::stars(self.rating))
                    .into_any_element(),
                "format" => dim(cell, cx).child(self.format.clone()).into_any_element(),
                "sample_rate" => dim(cell, cx)
                    .child(self.sample_rate.clone())
                    .into_any_element(),
                "bit_depth" => dim(cell, cx)
                    .child(self.bit_depth.clone())
                    .into_any_element(),
                "bitrate" => dim(cell, cx).child(self.bitrate.clone()).into_any_element(),
                // Tabular digits, so the lengths line up rather than wander by glyph width.
                _ => dim(cell, cx)
                    .font_family(crate::phone::mono_family(cx))
                    .child(self.length.clone())
                    .into_any_element(),
            });
        }

        let row = row.child(
            columns::fixed(columns::MENU)
                .id(("track-row-menu", slot))
                .justify_end()
                // The popover stops the press; this stops the rest of the cell playing the row.
                .on_click(|_, _, cx| cx.stop_propagation())
                .when_some(self.menu.clone(), |cell, menu| {
                    cell.child(
                        MenuButton::new(format!("track-row-dots-{slot}"), menu)
                            .reveal_in_group(ROW_GROUP),
                    )
                }),
        );
        let row = row.children(zones);
        row.with_context_menu(menus::pictured(self.menu, picture))
    }
}

/// A row's two-line form: the phone's, and the desktop's when its table has no room for columns.
struct TwoLine {
    slot: usize,
    row: Stateful<Div>,
    cover: Option<Div>,
    title: SharedString,
    subtitle: SharedString,
    subtitle_ink: Hsla,
    title_ink: Hsla,
    explicit: bool,
    picking: bool,
    selected: bool,
    pick: Option<OnPick>,
    playing: bool,
    lead: Option<SharedString>,
    lead_ink: Hsla,
    play: Option<lead::OnPlay>,
    menu: Option<RowMenu>,
    zones: Option<ReorderDropZones>,
    compact: bool,
}

/// The play glyph over a desktop two-line row's cover: the playing mark always, the ▷ on hover.
fn cover_lead(
    slot: usize,
    playing: bool,
    play: Option<lead::OnPlay>,
    ink: Hsla,
    cx: &App,
) -> Option<Div> {
    if !playing && play.is_none() {
        return None;
    }
    let scrim = style::black(0.5, cx);
    let overlay = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(style::thumb_radius());
    let ink = match playing {
        true => ink,
        false => style::white(style::TEXT_STRONG, cx),
    };
    let overlay = match playing {
        true => overlay.bg(scrim),
        false => overlay.group_hover(ROW_GROUP, move |overlay| overlay.bg(scrim)),
    };
    Some(overlay.children(lead::lead_or_play(
        ("track-cover-play", slot),
        ROW_GROUP,
        playing,
        None,
        ink,
        play,
    )))
}

impl TwoLine {
    fn build(self, cx: &App) -> Stateful<Div> {
        let (slot, compact) = (self.slot, self.compact);
        let row = match compact {
            true => self.row.min_h(phone::ROW),
            false => self.row.gap_3(),
        };
        let row = match (compact, self.picking, self.pick) {
            (true, true, Some(pick)) => row.child(
                columns::fixed(phone::TOUCH_TARGET).justify_center().child(
                    Checkbox::new(("track-pick", slot))
                        .checked(self.selected)
                        .on_click(move |checked, window, cx| pick(checked, window, cx)),
                ),
            ),
            (false, true, Some(pick)) => row.child(
                columns::fixed(px(24.)).justify_center().child(
                    Checkbox::new(("track-pick", slot))
                        .checked(self.selected)
                        .on_click(move |checked, window, cx| pick(checked, window, cx)),
                ),
            ),
            _ => row,
        };
        let has_cover = self.cover.is_some();
        let cover = self.cover.map(|cover| match compact {
            true => cover,
            false => cover.mr_0().children(cover_lead(
                slot,
                self.playing,
                self.play.clone(),
                self.lead_ink,
                cx,
            )),
        });
        let row = row
            .when(!compact && !has_cover, |row| {
                let width = match self.lead.is_some() {
                    true => columns::index(),
                    false => px(20.),
                };
                row.child(columns::fixed(width).relative().justify_center().children(
                    lead::lead_or_play(
                        ("track-lead-play", slot),
                        ROW_GROUP,
                        self.playing,
                        self.lead.clone(),
                        self.lead_ink,
                        self.play.clone(),
                    ),
                ))
            })
            .children(cover)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .map(|title| match compact {
                                        true => title.text_size(phone::ROW_TITLE),
                                        false => title.text_sm(),
                                    })
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(self.title_ink)
                                    .child(self.title),
                            )
                            .when(self.explicit, |line| {
                                line.child(ExplicitBadge::new(("track-explicit", slot)))
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .map(|line| match compact {
                                true => line.text_size(phone::BODY),
                                false => line.text_xs(),
                            })
                            .text_color(self.subtitle_ink)
                            .child(self.subtitle),
                    ),
            );
        let width = match compact {
            true => phone::TOUCH_TARGET,
            false => columns::MENU,
        };
        row.child(
            columns::fixed(width)
                .id(("track-row-menu", slot))
                .map(|cell| match compact {
                    true => cell.justify_center(),
                    false => cell.justify_end(),
                })
                .on_click(|_, _, cx| cx.stop_propagation())
                .when_some(self.menu, |cell, menu| {
                    let dots = MenuButton::new(format!("track-row-dots-{slot}"), menu);
                    cell.child(match compact {
                        true => dots,
                        false => dots.reveal_in_group(ROW_GROUP),
                    })
                }),
        )
        .children(self.zones)
    }
}

/// Which copy a row's corner mark says the track has; a download outranks a cached copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMark {
    Downloaded,
    Cached,
}

impl CopyMark {
    /// The mark a track wears, if any: a download wins over the cache.
    pub fn of(stored: bool, cached: bool) -> Option<Self> {
        match (stored, cached) {
            (true, _) => Some(Self::Downloaded),
            (false, true) => Some(Self::Cached),
            (false, false) => None,
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Downloaded => icons::CHECK,
            Self::Cached => icons::HARD_DRIVE,
        }
    }

    fn label(self) -> SharedString {
        crate::format::t(match self {
            Self::Downloaded => "offline_mark",
            Self::Cached => "cached_mark",
        })
    }
}

/// A corner mark as drawn: which, how faded in, and the id its tooltip hangs off.
pub struct Badge {
    pub id: ElementId,
    pub mark: CopyMark,
    pub opacity: f32,
}

/// `bg-black/60` behind the cached mark: quieter than a download's accent, legible on any cover.
const CACHED_FILL: f32 = 0.60;

/// A row's cover, with the corner mark saying it has a downloaded or cached copy.
pub fn thumb(
    artwork: Option<&ArtworkRef>,
    spot: Option<Spot>,
    badge: Option<Badge>,
    window: &Window,
    cx: &App,
) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .child(
            Cover::new(artwork)
                .size(style::to_px(style::row_cover(), window))
                .rounded(style::thumb_radius())
                .spot(spot),
        )
        .when_some(badge.filter(|badge| badge.opacity > 0.), |thumb, badge| {
            let fill = match badge.mark {
                CopyMark::Downloaded => cx.theme().primary,
                CopyMark::Cached => style::black(CACHED_FILL, cx),
            };
            let label = badge.mark.label();
            thumb.child(
                div()
                    .id(badge.id)
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .size_3()
                    .opacity(badge.opacity)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_tl(style::radius(cx))
                    .bg(fill)
                    .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
                    .child(
                        icons::icon(badge.mark.glyph())
                            .size(px(6.))
                            .text_color(cx.theme().foreground),
                    ),
            )
        })
}

/// A row's title line, whose tooltip recovers what truncation cuts off.
pub fn title(id: impl Into<ElementId>, title: SharedString, ink: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .min_w_0()
        .truncate()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .tooltip({
            let title = title.clone();
            move |window, cx| Tooltip::new(title.clone()).build(window, cx)
        })
        .child(title)
}

fn artist_cell(
    cell: Div,
    slot: usize,
    artist: &SharedString,
    credits: &[ArtistCredit],
    artist_route: Option<&Route>,
    cx: &App,
) -> AnyElement {
    let links = crate::link::artist_links(artist, credits, artist_route);
    if links.len() <= 1 {
        return link(
            cell,
            ("track-artist", slot),
            artist.clone(),
            artist_route.cloned(),
        );
    }
    let mut row = div()
        .flex()
        .items_center()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .text_sm()
        .text_color(style::slate_500(cx));
    for (index, (name, route)) in links.into_iter().enumerate() {
        if index > 0 {
            row = row.child(div().flex_shrink_0().whitespace_nowrap().child(", "));
        }
        row = row.child(
            Link::new(SharedString::from(format!("track-artist-{slot}-{index}")))
                .label(name.clone())
                .route(route)
                .tone(Tone::Dim)
                .stop_propagation(true)
                .tooltip(Some(name))
                .min_w_0()
                .text_sm(),
        );
    }
    cell.child(row).into_any_element()
}

/// An artist or album cell that opens what it names, and brightens to say so.
fn link(
    cell: Div,
    id: impl Into<ElementId>,
    value: SharedString,
    route: Option<Route>,
) -> AnyElement {
    cell.child(
        Link::new(id)
            .label(value.clone())
            .route(route)
            .tone(Tone::Dim)
            // Without this the row's own click would play the track too.
            .stop_propagation(true)
            .tooltip(Some(value))
            .flex_1()
            .min_w_0()
            .text_sm(),
    )
    .into_any_element()
}

/// A two-line row's second line: the non-empty parts of artist, album and (off compact) length.
fn subtitle(artist: &str, album: &str, length: &str, compact: bool) -> SharedString {
    let length = if compact { "" } else { length };
    [artist, album, length]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
        .into()
}

fn dim(cell: Div, cx: &App) -> Div {
    // Small type needs more ink than a large label to stay readable.
    cell.text_xs()
        .text_color(style::white(style::TEXT_SUBTLE, cx))
}

#[cfg(test)]
mod tests {
    use gpui_kit::Task;

    use super::{CopyMark, Press, subtitle};

    #[test]
    fn subtitle_skips_empty_parts() {
        assert_eq!(&*subtitle("", "Album", "3:12", false), "Album · 3:12");
        assert_eq!(&*subtitle("A", "", "", true), "A");
        assert_eq!(&*subtitle("A", "B", "1:00", true), "A · B");
    }

    #[test]
    fn a_download_outranks_a_cached_copy() {
        assert_eq!(CopyMark::of(true, true), Some(CopyMark::Downloaded));
        assert_eq!(CopyMark::of(true, false), Some(CopyMark::Downloaded));
        assert_eq!(CopyMark::of(false, true), Some(CopyMark::Cached));
        assert_eq!(CopyMark::of(false, false), None);
    }

    #[test]
    fn a_long_press_swallows_only_its_own_release() {
        let mut press = Press::default();
        press.begin(None);
        press.fired = true;
        assert!(press.swallows_click());
        assert!(!press.swallows_click());
    }

    #[test]
    fn a_long_press_released_off_the_row_leaves_the_next_click_alone() {
        let mut press = Press::default();
        press.begin(None);
        // The hold ran out, then the pointer left the row, so no click consumed the mark.
        press.fired = true;
        press.begin(None);
        assert!(!press.swallows_click());
    }

    #[test]
    fn a_press_in_picking_mode_forgets_the_hold_that_entered_it() {
        let mut press = Press::default();
        press.begin(Some(Task::ready(())));
        // The hold ran out and picked the row; the release landed off it, then a press came with no hold to arm.
        press.fired = true;
        press.begin(None);
        assert!(press.timer.is_none());
        assert!(!press.swallows_click());
    }
}
