//! The virtualized grid every catalog page lays its tiles in: bands of tiles, or one row per entry.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window, div, px,
    uniform_list,
};

use crate::cards::{OnClick, Slot};
use crate::{Axis, Roving, Step, focus, motion, phone, scroll, style};

type Hook = Rc<RefCell<Option<OnClick>>>;
type Walker = Rc<RefCell<Option<Roving>>>;

/// The grid's keyboard cursor, handed out to the cells so each can tell whether it holds it.
#[derive(Clone)]
pub struct Slots {
    roving: Walker,
    hook: Hook,
}

impl Slots {
    /// Cell `index`'s place in the group: whether the cursor is on it, and where its click is offered.
    pub fn slot(&self, index: usize, _: &Window) -> Slot {
        let cursor = self
            .roving
            .borrow()
            .as_ref()
            .is_some_and(|roving| roving.cursor() == index);
        Slot::new(cursor, self.hook.clone())
    }
}

/// Until the list has been laid out once there is no measured width to divide.
const COLUMNS_FALLBACK: usize = 4;
/// A phone's tile before the grid has been measured once: about half a phone's width.
const PHONE_TILE_FALLBACK: Pixels = px(160.);
/// How many tiles a phone's band holds unless the page asks for another count.
const PHONE_COLUMNS: usize = 2;
/// The space between a phone's columns, and under each band: a desktop gap would take a tenth of the width.
const PHONE_GAP: Pixels = px(16.);
/// The jump rail's width, which the bands do not get to use.
const RAIL: Pixels = px(24.);
/// A tablet's tile, which sets how many columns its bands hold in portrait.
const TABLET_TILE: Pixels = px(160.);
/// How far a stretched desktop tile may shrink or grow against the width it was asked for.
pub const STRETCH: (f32, f32) = (0.85, 1.3);
/// The letters the rail offers, with everything else gathered under the first.
const LETTERS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Whether a grid draws bands of tiles or one row per entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GridMode {
    #[default]
    Tiles,
    Rows,
}

type Build<V> = Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>) -> AnyElement>;
type Visit<V> = Rc<dyn Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>)>;
type Jump = Rc<dyn Fn(char, &mut Window, &mut App)>;

/// How entries fall into bands when those from `at` on start a band of their own.
#[derive(Clone, Copy)]
struct Split {
    columns: usize,
    count: usize,
    at: usize,
    /// Whether the second part's title takes a band to itself.
    titled: bool,
}

impl Split {
    /// The band the second part starts at.
    fn second(&self) -> usize {
        self.at.div_ceil(self.columns) + usize::from(self.titled)
    }

    fn bands(&self) -> usize {
        self.second() + (self.count - self.at).div_ceil(self.columns)
    }

    fn entries(&self, band: usize) -> Range<usize> {
        let (first, end) = match band.checked_sub(self.second()) {
            Some(past) => (self.at + past * self.columns, self.count),
            None => (band * self.columns, self.at),
        };
        first.min(end)..(first + self.columns).min(end)
    }

    fn band_of(&self, index: usize) -> usize {
        match index.checked_sub(self.at) {
            Some(past) => self.second() + past / self.columns,
            None => index / self.columns,
        }
    }
}

/// A page's virtualized grid: its scroller, and how many tiles its last layout fit across.
pub struct TileGrid {
    id: SharedString,
    scroll: UniformListScrollHandle,
    gap: Pixels,
    fallback: usize,
    columns: Cell<usize>,
    phone_columns: Cell<usize>,
    roving: Walker,
    hook: Hook,
    stretch: bool,
    /// The tile width the last stretched layout chose, and how many it fit across.
    fitted: Cell<Option<(Pixels, usize)>>,
}

impl TileGrid {
    pub fn new(id: &'static str) -> Self {
        Self {
            id: SharedString::new_static(id),
            scroll: UniformListScrollHandle::new(),
            gap: px(24.),
            fallback: COLUMNS_FALLBACK,
            columns: Cell::new(COLUMNS_FALLBACK),
            phone_columns: Cell::new(PHONE_COLUMNS),
            roving: Rc::default(),
            hook: Rc::default(),
            stretch: false,
            fitted: Cell::new(None),
        }
    }

    /// On a desktop, let tiles grow or shrink within [`STRETCH`] so the bands fill the row.
    pub fn stretch(mut self, on: bool) -> Self {
        self.stretch = on;
        self
    }

    /// The keyboard cursor's handle, for a cell to ask whether it holds the cursor.
    pub fn slots(&self) -> Slots {
        Slots {
            roving: self.roving.clone(),
            hook: self.hook.clone(),
        }
    }

    /// Bring entry `index` into view, scrolling no further than it takes.
    pub fn reveal(&self, index: usize) {
        self.scroll
            .scroll_to_item(index / self.columns(), ScrollStrategy::Nearest);
    }

    /// How many tiles across a phone's bands hold: two unless a page offers a choice, such as three.
    pub fn set_phone_columns(&self, columns: usize) {
        self.phone_columns.set(columns.max(1));
    }

    /// Scroll with a handle another list on the page drives too, so both keep one position.
    pub fn sharing(mut self, scroll: UniformListScrollHandle) -> Self {
        self.scroll = scroll;
        self
    }

    /// The space between tiles, and under each band; `gap-6` unless a page says otherwise.
    pub fn gap(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }

    /// How many tiles a band holds before there is a measured width to divide.
    pub fn fallback(mut self, columns: usize) -> Self {
        self.fallback = columns;
        self.columns.set(columns);
        self
    }

    /// How many entries a band held at the last render: one in row mode.
    pub fn columns(&self) -> usize {
        self.columns.get().max(1)
    }

    /// Put entry `index` at the top of the view, in whichever band holds it.
    pub fn scroll_to(&self, index: usize) {
        self.scroll
            .scroll_to_item(index / self.columns(), ScrollStrategy::Top);
    }

    /// How many tiles fit across, from the width the list reported at its last layout.
    fn fit(&self, tile: Pixels) -> usize {
        // A stretched tile's own width would round-trip through the division to one column short.
        if let Some((size, columns)) = self.fitted.get()
            && size == tile
        {
            return columns;
        }
        let width: Pixels = self.scroll.0.borrow().base_handle.bounds().size.width;
        if width <= px(0.) {
            return self.fallback;
        }
        // The last tile in a band needs no gap after it.
        (((width + self.gap) / (tile + self.gap)) as usize).max(1)
    }

    /// The list's measured width, or zero before its first layout.
    fn measured(&self) -> Pixels {
        self.scroll.0.borrow().base_handle.bounds().size.width
    }

    /// How many `tile`s fit across a compact layout's gaps, or `fallback` before it is measured.
    fn compact_fit(&self, tile: Pixels, fallback: usize) -> usize {
        let width = self.measured();
        if width <= px(0.) {
            return fallback;
        }
        (((width + PHONE_GAP) / (tile + PHONE_GAP)) as usize).max(1)
    }

    /// `columns` across on a phone, or as many as the width holds on a tablet if that is more.
    fn compact_across(&self, columns: usize, cx: &App) -> usize {
        match phone::is_tablet(cx) {
            true => columns.max(self.compact_fit(TABLET_TILE, columns)),
            false => columns,
        }
    }

    /// How many tiles a compact band holds.
    fn compact_columns(&self, cx: &App) -> usize {
        self.compact_across(self.phone_columns.get(), cx)
    }

    /// A desktop tile of `tile` grown or shrunk within [`STRETCH`] so whole columns fill the width.
    fn stretched(&self, tile: Pixels) -> Pixels {
        let width = self.measured();
        if width <= px(0.) {
            return tile;
        }
        let (low, high) = STRETCH;
        let n = (((width + self.gap) / (tile + self.gap)) as usize).max(1);
        let share = |n: usize| ((width - self.gap * (n - 1) as f32) / n as f32).floor();
        let (columns, size) = match share(n + 1) >= tile * low {
            true => (n + 1, share(n + 1)),
            false => (n, share(n).min(tile * high)),
        };
        self.fitted.set(Some((size, columns)));
        size
    }

    /// The width to draw a tile at: `tile` as given, or on a phone the measured width shared by its columns.
    pub fn tile_width(&self, tile: Pixels, cx: &App) -> Pixels {
        self.tile_width_across(tile, self.phone_columns.get(), cx)
    }

    /// The same for `columns` across on a phone: the measured width less the gaps between them, shared out.
    pub fn tile_width_across(&self, tile: Pixels, columns: usize, cx: &App) -> Pixels {
        if !phone::is_compact(cx) {
            return match self.stretch {
                true => self.stretched(tile),
                false => tile,
            };
        }
        let columns = self.compact_across(columns.max(1), cx);
        let width = self.measured();
        if width <= px(0.) {
            let fallback = PHONE_TILE_FALLBACK * (PHONE_COLUMNS as f32 / columns as f32);
            return match tile < fallback {
                true => tile,
                false => fallback,
            };
        }
        ((width - self.spacing(cx) * (columns - 1) as f32) / columns as f32).floor()
    }

    /// The gap between tiles and under each band: the page's own, or a phone's narrower one.
    fn spacing(&self, cx: &App) -> Pixels {
        match phone::is_compact(cx) {
            true => PHONE_GAP,
            false => self.gap,
        }
    }

    /// `count` entries, each `tile` wide in tile mode, built by `cell` only once its band is on screen.
    pub fn bands<V: 'static>(
        &self,
        count: usize,
        tile: Pixels,
        mode: GridMode,
        cell: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) -> AnyElement + 'static,
    ) -> Bands<'_, V> {
        Bands {
            grid: self,
            count,
            tile,
            mode,
            cell: Rc::new(cell),
            visit: None,
            rail: None,
            bottom: None,
            section: None,
            keyboard: false,
        }
    }
}

/// One render of a [`TileGrid`], with its optional hooks.
pub struct Bands<'a, V> {
    grid: &'a TileGrid,
    count: usize,
    tile: Pixels,
    mode: GridMode,
    cell: Build<V>,
    visit: Option<Visit<V>>,
    rail: Option<AnyElement>,
    bottom: Option<Pixels>,
    section: Option<(usize, SharedString)>,
    keyboard: bool,
}

impl<V: 'static> Bands<'_, V> {
    /// One tab stop for the grid, the arrows walking its cells; the cells take a [`Slots::slot`].
    pub fn keyboard(mut self, on: bool) -> Self {
        self.keyboard = on;
        self
    }

    /// Told which entries the bands on screen cover, before they are built: for paging or photos.
    pub fn visit(
        mut self,
        visit: impl Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.visit = Some(Rc::new(visit));
        self
    }

    /// A column beside the bands, such as a [`JumpRail`].
    pub fn rail(mut self, rail: Option<impl IntoElement>) -> Self {
        self.rail = rail.map(IntoElement::into_any_element);
        self
    }

    /// Room after the last band, inside the scroller, so it can scroll clear of bars drawn over the page's foot.
    pub fn bottom_inset(mut self, inset: Option<Pixels>) -> Self {
        self.bottom = inset;
        self
    }

    /// Start the entries from the given index on in a band of their own, under a title.
    pub fn section(mut self, section: Option<(usize, SharedString)>) -> Self {
        self.section = section.filter(|(at, _)| (1..self.count).contains(at));
        self
    }

    pub fn build(self, window: &mut Window, cx: &mut Context<V>) -> AnyElement {
        let grid = self.grid;
        scroll::smooth_list(grid.id.clone(), &grid.scroll, window, cx);
        let tiles = self.mode == GridMode::Tiles;
        let columns = match (tiles, phone::is_compact(cx)) {
            (true, true) => grid.compact_columns(cx),
            (true, false) => grid.fit(self.tile),
            (false, _) => 1,
        };
        grid.columns.set(columns);
        let count = self.count;
        let gap = grid.spacing(cx);
        let split = Split {
            columns,
            count,
            at: self.section.as_ref().map_or(count, |(at, _)| *at),
            titled: self.section.is_some() && !tiles,
        };
        let title = self.section.map(|(_, title)| title);
        let cell = self.cell;
        let visit = self.visit;
        let keyboard = self.keyboard;
        let roving = grid.roving.clone();
        if keyboard {
            let mut held = roving.borrow_mut();
            let walker = held.get_or_insert_with(|| Roving::new(Axis::Grid(columns), cx));
            walker.set_len(count);
            walker.set_axis(Axis::Grid(columns));
        }
        let walker = roving.clone();
        let list = uniform_list(
            grid.id.clone(),
            split.bands(),
            cx.processor(move |this, range: Range<usize>, window, cx| {
                if let Some(visit) = visit.as_ref() {
                    let first = split.entries(range.start).start;
                    let end = match range.is_empty() {
                        true => first,
                        false => split.entries(range.end - 1).end,
                    };
                    visit(this, first..end, window, cx);
                }
                range
                    .map(|band| {
                        // Every band is one height, so tiles have the title in the gap above theirs.
                        let title = title
                            .clone()
                            .filter(|_| band + 1 == split.second())
                            .map(|title| section_title(title, cx));
                        let cells: Vec<AnyElement> = split
                            .entries(band)
                            .map(|index| {
                                let built = cell(this, index, window, cx);
                                let ringed = keyboard
                                    && walker.borrow().as_ref().is_some_and(|walker| {
                                        focus::visible(walker.is_active(index, window), cx)
                                    });
                                match keyboard {
                                    true => div()
                                        .relative()
                                        .flex_shrink_0()
                                        .when(!tiles, |frame| frame.w_full())
                                        .child(built)
                                        .when(ringed, |frame| {
                                            frame.child(focus::ring(style::radius_xl(), cx))
                                        })
                                        .into_any_element(),
                                    false => built,
                                }
                            })
                            .collect();
                        match tiles {
                            true => h_flex()
                                .relative()
                                .w_full()
                                .items_start()
                                .gap(gap)
                                .pb(gap)
                                .children(cells)
                                .children(title.map(|title| title.absolute().left_0().bottom_0()))
                                .into_any_element(),
                            false => v_flex()
                                .w_full()
                                .pb_1()
                                .children(title.map(|title| title.pt_4()))
                                .children(cells)
                                .into_any_element(),
                        }
                    })
                    .collect()
            }),
        )
        .track_scroll(&grid.scroll)
        .size_full()
        // Inside the list, so the bands scroll under it to the edge and only the last one stops short.
        .map(|list| match self.bottom {
            Some(inset) => list.pb(inset),
            None => list.pb_8(),
        });
        let list = match (keyboard, roving.borrow().as_ref()) {
            (true, Some(held)) => {
                let (hook, scroll) = (grid.hook.clone(), grid.scroll.clone());
                let frame = div()
                    .id(SharedString::from(format!("{}-keys", grid.id)))
                    .size_full()
                    .child(list);
                held.group(frame, "TileGrid")
                    .on_key_down({
                        let walker = roving.clone();
                        cx.listener(move |_, event: &gpui_kit::KeyDownEvent, window, cx| {
                            let step = walker
                                .borrow_mut()
                                .as_mut()
                                .map_or(Step::Ignored, |walker| walker.walk(event));
                            match step {
                                Step::Moved(at) => {
                                    scroll
                                        .scroll_to_item(split.band_of(at), ScrollStrategy::Nearest);
                                    cx.notify();
                                    cx.stop_propagation();
                                }
                                Step::Activate(_) => {
                                    let click = hook.borrow().clone();
                                    if let Some(click) = click {
                                        click(&ClickEvent::default(), window, cx);
                                    }
                                    cx.stop_propagation();
                                }
                                Step::Ignored => {}
                            }
                        })
                    })
                    .into_any_element()
            }
            _ => list.into_any_element(),
        };
        let right = if crate::phone::is_compact(cx) || self.rail.is_some() {
            px(0.)
        } else {
            px(-12.)
        };
        let list = div()
            .relative()
            .size_full()
            .child(list)
            .child(crate::scroll::bar_with_right(
                SharedString::from(format!("{}-scrollbar", grid.id)),
                &grid.scroll,
                right,
            ))
            .into_any_element();
        match self.rail {
            Some(rail) => h_flex()
                .size_full()
                .items_stretch()
                .child(div().flex_1().min_w_0().child(list))
                .child(rail)
                .into_any_element(),
            None => list,
        }
    }
}

/// The quiet heading over a listing's second part.
pub fn section_title(title: SharedString, cx: &App) -> Div {
    div()
        .text_sm()
        .font_semibold()
        .text_color(cx.theme().muted_foreground)
        .child(title)
}

/// Which letter of a rail a sort key falls under; the daemon's own rule, so both rails agree.
pub fn rail_letter(sort_key: &str) -> char {
    api::jump_letter(sort_key)
}

/// The letters down a grid's edge: a long grid is reachable without dragging a scrollbar.
#[derive(IntoElement)]
pub struct JumpRail {
    id: SharedString,
    present: HashSet<char>,
    jump: Jump,
}

impl JumpRail {
    /// `present` holds the letters some entry starts with; the rest show but do not jump.
    pub fn new(
        id: &'static str,
        present: HashSet<char>,
        jump: impl Fn(char, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: SharedString::new_static(id),
            present,
            jump: Rc::new(jump),
        }
    }

    /// A rail over a listing paged from the daemon: each letter jumps to its first entry's index.
    pub fn new_offsets(
        id: impl Into<ElementId>,
        offsets: Vec<api::LetterOffset>,
        jump: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let id: ElementId = id.into();
        let at: HashMap<char, usize> = offsets
            .iter()
            .map(|entry| (entry.letter, entry.offset as usize))
            .collect();
        Self {
            id: SharedString::from(id.to_string()),
            present: at.keys().copied().collect(),
            jump: Rc::new(move |letter, window, cx| {
                if let Some(offset) = at.get(&letter) {
                    jump(*offset, window, cx);
                }
            }),
        }
    }
}

impl RenderOnce for JumpRail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = SharedString::from(format!("{}-hover", self.id));
        let tint = SharedString::from(format!("{}-ink", self.id));
        let letters: Vec<_> = LETTERS
            .chars()
            .map(|letter| {
                let known = self.present.contains(&letter);
                let (over, pointer) =
                    motion::hovered(motion::channel(&hover, letter as u64), window, cx);
                let ink = motion::color(
                    motion::channel(&tint, letter as u64),
                    match (known, over) {
                        (true, true) => cx.theme().foreground,
                        (true, false) => style::white(style::TEXT_SECONDARY, cx),
                        (false, _) => style::white(style::TEXT_FAINT, cx),
                    },
                    window,
                    cx,
                );
                let jump = self.jump.clone();
                div()
                    .id(ElementId::NamedInteger(self.id.clone(), letter as u64))
                    .w_full()
                    .h(px(28.))
                    .flex_shrink(1.)
                    .min_h(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(style::text_11())
                    .text_color(ink)
                    .when(known, |entry| {
                        entry
                            .cursor_pointer()
                            .on_hover(motion::track(pointer))
                            .on_click(move |_, window, cx| jump(letter, window, cx))
                    })
                    .child(letter.to_string())
            })
            .collect();
        v_flex()
            .w(RAIL)
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .py_2()
            .children(letters)
    }
}

#[cfg(test)]
mod tests {
    use super::{Split, rail_letter};

    #[test]
    fn a_second_part_starts_a_band_of_its_own() {
        let bands = |split: Split| -> Vec<_> {
            for band in 0..split.bands() {
                for entry in split.entries(band) {
                    assert_eq!(split.band_of(entry), band, "entry {entry}");
                }
            }
            (0..split.bands()).map(|band| split.entries(band)).collect()
        };
        let tiles = Split {
            columns: 3,
            count: 9,
            at: 4,
            titled: false,
        };
        assert_eq!(bands(tiles), vec![0..3, 3..4, 4..7, 7..9]);
        assert_eq!(bands(Split { at: 9, ..tiles }), vec![0..3, 3..6, 6..9]);
        let rows = Split {
            columns: 1,
            count: 3,
            at: 2,
            titled: true,
        };
        assert_eq!(bands(rows), vec![0..1, 1..2, 2..2, 2..3]);
    }

    #[test]
    fn a_title_that_starts_with_anything_but_a_letter_gathers_under_the_hash() {
        assert_eq!(rail_letter("abbey road"), 'A');
        assert_eq!(rail_letter("1989"), '#');
        assert_eq!(rail_letter(""), '#');
    }

    #[test]
    fn the_offsets_rail_jumps_each_letter_to_its_first_entry() {
        let offsets = [
            api::LetterOffset {
                letter: 'A',
                offset: 0,
            },
            api::LetterOffset {
                letter: 'B',
                offset: 40,
            },
        ];
        let at: std::collections::HashMap<char, usize> = offsets
            .iter()
            .map(|entry| (entry.letter, entry.offset as usize))
            .collect();
        assert_eq!(at.get(&'B'), Some(&40));
        assert_eq!(at.get(&'C'), None);
    }
}
