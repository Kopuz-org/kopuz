use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use api::TrackInfo;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, EntityId, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    ScrollStrategy, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    UniformListScrollHandle, WeakEntity, Window, actions, canvas, div, px, relative, uniform_list,
};
use store::{RowEdit, RowScope, Target};

use crate::columns::{self, Layout};
use crate::focus;
use crate::format::t;
use crate::menus;
use crate::reorder::{MoveRowDown, MoveRowUp, ReorderDropZones};
use crate::selection::Selection;
use crate::style;
use crate::track_row::TrackRow;

/// When a list lights the row now playing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NowPlaying {
    /// Whichever row has the playing track's key.
    #[default]
    ByKey,
    /// Only while the queue is this listing, so the same song in another list stays dark.
    WhenQueued,
}

impl NowPlaying {
    /// Whether the playing track's row lights, given whether the queue is this listing.
    pub fn lights(self, queued: bool) -> bool {
        match self {
            NowPlaying::ByKey => true,
            NowPlaying::WhenQueued => queued,
        }
    }
}

/// Which columns a list draws; an album view numbers its rows and hides the album column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackListOptions {
    pub show_index: bool,
    pub show_cover: bool,
    pub show_album: bool,
    /// False on an artist's own page when no row credits anyone else.
    pub show_artist: bool,
    pub track_numbers: bool,
    pub selectable: bool,
    pub now_playing: NowPlaying,
}

impl Default for TrackListOptions {
    fn default() -> Self {
        Self {
            show_index: true,
            show_cover: true,
            show_album: true,
            show_artist: true,
            track_numbers: false,
            selectable: true,
            now_playing: NowPlaying::ByKey,
        }
    }
}

pub use store::TrackActions;

/// The columns a list draws for `options`; the artist column goes when the page has no use for it.
pub(crate) fn page_layout(options: TrackListOptions) -> Layout {
    columns::standard(options.show_album)
        .iter()
        .filter(|shown| options.show_artist || shown.spec.id != "artist")
        .cloned()
        .collect()
}

/// A row as its artist's own page bills it: the other credited artists only, the page artist dropped by key.
pub fn beside(mut row: TrackInfo, artist: &str) -> TrackInfo {
    let kept: Vec<_> = row
        .credits
        .iter()
        .filter(|credit| credit.key.as_deref() != Some(artist))
        .cloned()
        .collect();
    if kept.len() == row.credits.len() {
        return row;
    }
    row.artist = kept
        .iter()
        .map(|credit| credit.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    row.credits = kept;
    row
}

/// A two-line row is never shorter than the media row, whatever the density.
pub fn row_height(stacked: bool, window: &Window) -> Pixels {
    let base = style::to_px(style::row_height(), window);
    match stacked {
        true => base.max(style::media_row()),
        false => base,
    }
}

/// What the page has to answer for; the list owns selection and the cursor, nothing else.
#[derive(Debug, Clone)]
pub enum TrackListEvent {
    /// A row was activated; the page decides what queue that starts.
    Play(usize),
    /// Row indices, ascending; the page removes them highest first.
    RemoveFromPlaylist(Vec<usize>),
    Delete(Vec<String>),
    PlayNext(Vec<String>),
    Queue(Vec<String>),
    ToggleFavorite(Vec<String>),
    Reorder {
        from: usize,
        to: usize,
    },
    SelectionChanged,
}

/// Tracks dragged out of a list, for a drop target such as the queue.
#[derive(Debug, Clone)]
pub struct TrackDrag {
    pub keys: std::sync::Arc<[String]>,
    pub label: SharedString,
    /// The list and row the drag left, which only that list's own reorder drops accept.
    pub origin: Option<(EntityId, usize)>,
}

impl Render for TrackDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::drag::DragChip::new(self.label.clone())
    }
}

/// The shared track list: virtualized rows, selection, and the row menu.
pub struct TrackList {
    rows: Vec<TrackInfo>,
    options: TrackListOptions,
    row_actions: TrackActions,
    me: WeakEntity<TrackList>,
    selection: Selection,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// The page scroller a list sized to all its rows sits in, which has to bring the cursor into view.
    page: Option<crate::scroll::Reveal>,
    /// Where the rows were last painted, in window coordinates, and the page offset they were painted at.
    painted: Rc<Cell<(Bounds<Pixels>, Pixels)>>,
    playing: Option<String>,
    queue_context: Option<api::QueueContext>,
    /// Whether the queue is exactly these rows, which `NowPlaying::WhenQueued` waits for.
    queued: bool,
    row_images: bool,
    stored: HashSet<String>,
    bound: Vec<gpui_kit::Subscription>,
    /// The list's own width as last measured; `None` until its first layout.
    available: Option<Pixels>,
    rem: Pixels,
}

actions!(
    track_list,
    [
        CursorUp,
        CursorDown,
        ActivateRow,
        SelectAll,
        ClearSelection,
        PlayNextSelection,
        QueueSelection,
        FavoriteSelection,
        RemoveSelection
    ]
);

impl EventEmitter<TrackListEvent> for TrackList {}

impl Focusable for TrackList {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TrackList {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            rows: Vec::new(),
            options: TrackListOptions::default(),
            row_actions: TrackActions::default(),
            me: cx.weak_entity(),
            selection: Selection::new(),
            // A tab stop, so the arrows and Enter reach the rows without a click first.
            focus: crate::focus::stop_handle(cx),
            scroll: UniformListScrollHandle::new(),
            page: None,
            painted: Rc::default(),
            playing: None,
            queue_context: None,
            queued: false,
            row_images: true,
            stored: HashSet::new(),
            bound: Vec::new(),
            available: None,
            rem: px(16.),
        }
    }

    /// The key of the track now playing, which its row draws as such.
    pub fn set_playing(&mut self, playing: Option<String>, cx: &mut Context<Self>) {
        if self.playing != playing {
            self.playing = playing;
            cx.notify();
        }
    }

    pub fn with_queue_context(mut self, context: api::QueueContext) -> Self {
        self.queue_context = Some(context);
        self
    }

    pub fn matches_queue(&self, cx: &gpui_kit::App) -> bool {
        let queue = store::QueueModel::global(cx).read(cx);
        self.queue_context
            .as_ref()
            .is_none_or(|context| queue.built_from(context, self.rows.len()))
            && queue.holds_tracks(&self.rows)
    }

    /// Look at the queue again; the owner's binding calls this whenever it changes.
    pub fn refresh_queued(&mut self, cx: &mut Context<Self>) {
        let queued = self.matches_queue(cx);
        if self.queued != queued {
            self.queued = queued;
            cx.notify();
        }
    }

    /// The keys with an offline copy, which their rows mark.
    pub fn set_stored(&mut self, stored: HashSet<String>, cx: &mut Context<Self>) {
        if self.stored != stored {
            self.stored = stored;
            cx.notify();
        }
    }

    /// Whether rows draw a cover thumbnail, subject to the list's own options.
    pub fn set_row_images(&mut self, row_images: bool, cx: &mut Context<Self>) {
        if self.row_images != row_images {
            self.row_images = row_images;
            cx.notify();
        }
    }

    /// Tie subscriptions to this list's lifetime, so an owner's wiring goes when the list does.
    pub fn hold(&mut self, subscriptions: impl IntoIterator<Item = gpui_kit::Subscription>) {
        self.bound.extend(subscriptions);
    }

    pub fn with_options(mut self, options: TrackListOptions) -> Self {
        self.options = options;
        self
    }

    pub fn with_actions(mut self, actions: TrackActions) -> Self {
        self.row_actions = actions;
        self
    }

    /// The page scroller this list sits in, sized to all its rows, which shows the cursor row.
    pub fn reveal_in(mut self, page: crate::scroll::Reveal) -> Self {
        self.page = Some(page);
        self
    }

    pub fn options(&self) -> TrackListOptions {
        self.options
    }

    pub fn set_options(&mut self, options: TrackListOptions, cx: &mut Context<Self>) {
        self.options = options;
        cx.notify();
    }

    pub fn set_actions(&mut self, actions: TrackActions, cx: &mut Context<Self>) {
        self.row_actions = actions;
        cx.notify();
    }

    pub fn set_rows(&mut self, rows: Vec<TrackInfo>, cx: &mut Context<Self>) {
        let keys: HashSet<String> = rows.iter().map(|row| row.key.clone()).collect();
        let was_selecting = self.selection.is_active();
        self.selection.retain_loaded(&keys, true);
        // Select-all over a list that emptied would leave a "0 selected" pill eating clicks.
        if rows.is_empty() {
            self.selection.clear();
        }
        self.rows = rows;
        self.queued = self.matches_queue(cx);
        cx.notify();
        if was_selecting != self.selection.is_active() {
            cx.emit(TrackListEvent::SelectionChanged);
        }
    }

    /// How far the rows are scrolled from the top.
    pub fn scrolled(&self) -> Pixels {
        -self.scroll.0.borrow().base_handle.offset().y
    }

    /// How far the rows can scroll in all.
    pub fn scroll_room(&self) -> Pixels {
        self.scroll.0.borrow().base_handle.max_offset().y
    }

    pub fn rows(&self) -> &[TrackInfo] {
        &self.rows
    }

    pub fn keys(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.key.clone()).collect()
    }

    pub fn selected_keys(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|row| self.selection.contains(&row.key))
            .map(|row| row.key.clone())
            .collect()
    }

    pub fn is_selecting(&self) -> bool {
        self.selection.is_active()
    }

    /// The indices of the selected rows, ascending.
    fn selected_indices(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.selection.contains(&row.key))
            .map(|(index, _)| index)
            .collect()
    }

    /// What taking `index` out of a playlist removes: the whole selection when the row is in it.
    fn removal(&self, index: usize) -> Vec<usize> {
        match self
            .rows
            .get(index)
            .is_some_and(|row| self.selection.contains(&row.key))
        {
            true => self.selected_indices(),
            false => vec![index],
        }
    }

    fn event_for(&self, edit: RowEdit) -> TrackListEvent {
        match edit {
            RowEdit::Reorder { from, to } => TrackListEvent::Reorder { from, to },
            RowEdit::RemoveFromPlaylist(index) => {
                TrackListEvent::RemoveFromPlaylist(self.removal(index))
            }
            RowEdit::Delete(keys) => TrackListEvent::Delete(keys),
        }
    }

    /// What a row's menu acts on: the whole selection when the row is in it, else the row alone.
    fn scope(&self, index: usize) -> RowScope {
        let list = self.me.clone();
        RowScope::new(index, self.rows.len(), self.row_actions, move |edit, cx| {
            list.update(cx, |list, cx| {
                let event = list.event_for(edit);
                cx.emit(event);
            })
            .ok();
        })
    }

    /// Alt+arrow: move the cursor row one place, keeping the cursor on it.
    fn move_row(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(from) = self
            .selection
            .cursor()
            .filter(|_| self.row_actions.reorder && self.selection.count(self.rows.len()) <= 1)
        else {
            cx.propagate();
            return;
        };
        let Some(to) = from
            .checked_add_signed(step)
            .filter(|to| *to < self.rows.len())
        else {
            return;
        };
        self.selection.set_cursor(Some(to));
        self.scroll_to(to);
        self.reveal_on_page(to);
        cx.notify();
        cx.emit(TrackListEvent::Reorder { from, to });
    }

    fn row_target(&self, index: usize) -> Target {
        let Some(row) = self.rows.get(index) else {
            return Target::None;
        };
        if !self.selection.contains(&row.key) {
            return Target::track(row.key.clone(), row.title.clone()).with_row(self.scope(index));
        }
        let keys: Vec<SharedString> = self
            .selected_keys()
            .into_iter()
            .map(SharedString::from)
            .collect();
        Target::selection(keys, row.title.clone()).with_row(self.scope(index))
    }

    /// What the keyboard acts on: the selection when there is one, else the row under the cursor.
    pub fn focus_target(&self) -> Target {
        let index = self
            .rows
            .iter()
            .position(|row| self.selection.contains(&row.key))
            .or(self.selection.cursor());
        index.map_or(Target::None, |index| self.row_target(index))
    }

    fn action_keys(&self) -> Vec<String> {
        match self.selection.is_active() {
            true => self.selected_keys(),
            false => self
                .selection
                .cursor()
                .and_then(|index| self.rows.get(index))
                .map(|row| vec![row.key.clone()])
                .unwrap_or_default(),
        }
    }

    fn emit_keys(&self, event: fn(Vec<String>) -> TrackListEvent, cx: &mut Context<Self>) {
        let keys = self.action_keys();
        if !keys.is_empty() {
            cx.emit(event(keys));
        }
    }

    /// The Delete key: take the cursor row out of its playlist, or off disk once confirmed.
    fn remove_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = self.action_keys();
        if keys.is_empty() {
            cx.propagate();
            return;
        }
        if self.row_actions.remove_from_playlist {
            let indices = match self.selection.is_active() {
                true => self.selected_indices(),
                false => self.selection.cursor().into_iter().collect(),
            };
            if !indices.is_empty() {
                cx.emit(TrackListEvent::RemoveFromPlaylist(indices));
                if self.selection.is_active() {
                    self.clear_selection(cx);
                }
            }
            return;
        }
        if !self.row_actions.delete {
            cx.propagate();
            return;
        }
        let label = self.focus_target().label();
        let from_disk = store::SourcesModel::global(cx)
            .read(cx)
            .capabilities()
            .delete_from_disk;
        let (title, body) = (
            match from_disk {
                true => t("delete_from_disk"),
                false => t("remove_from_library"),
            },
            crate::dialogs::delete_tracks_body(&label, keys.len(), from_disk),
        );
        let list = cx.entity().downgrade();
        crate::dialogs::confirm(
            crate::dialogs::ConfirmKind::Delete,
            title,
            body,
            move |_, cx| {
                list.update(cx, |_, cx| cx.emit(TrackListEvent::Delete(keys.clone())))
                    .ok();
            },
            window,
            cx,
        );
    }

    /// How many rows are selected, without the per-row allocation `selected_keys` pays.
    pub fn selected_count(&self) -> usize {
        self.selection.count(self.rows.len())
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selection.clear();
        cx.notify();
        cx.emit(TrackListEvent::SelectionChanged);
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        self.selection.select_everything();
        cx.notify();
        cx.emit(TrackListEvent::SelectionChanged);
    }

    /// The row now playing, when this list lights one.
    fn playing_row(&self) -> Option<usize> {
        let key = self.playing.as_deref()?;
        let lit = self.options.now_playing.lights(self.queued);
        lit.then(|| self.rows.iter().position(|row| row.key == key))
            .flatten()
    }

    pub fn scroll_to(&self, index: usize) {
        self.scroll
            .scroll_to_item(index, gpui_kit::ScrollStrategy::Center);
    }

    fn reveal_on_page(&self, index: usize) {
        let Some(page) = &self.page else {
            return;
        };
        let (rows, painted_at) = self.painted.get();
        if self.rows.is_empty() || rows.size.height <= px(0.) {
            return;
        }
        let height = rows.size.height / self.rows.len() as f32;
        page.ask(rows.top() + height * index as f32 - painted_at, height);
    }

    /// A hold on a row starts a selection with that row in it.
    fn long_press(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.options.selectable || self.selection.is_active() {
            return;
        }
        self.selection.set_cursor(Some(index));
        self.toggle_selected(index, cx);
    }

    // Select-all is held as a flag, so a single pick needs it spelled out first.
    fn resolve_everything(&mut self) {
        let keys = self.keys();
        self.selection.resolve(keys);
    }

    fn toggle_selected(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(key) = self.rows.get(index).map(|row| row.key.clone()) else {
            return;
        };
        self.resolve_everything();
        self.selection.toggle(&key, index);
        cx.notify();
        cx.emit(TrackListEvent::SelectionChanged);
    }

    /// Move the keyboard cursor, starting from the top when there is none yet.
    fn move_cursor(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() - 1;
        let next = match self.selection.cursor() {
            Some(current) => current.saturating_add_signed(step).min(last),
            None if step < 0 => last,
            None => 0,
        };
        self.selection.set_cursor(Some(next));
        self.scroll_to(next);
        self.reveal_on_page(next);
        crate::focus::moved_by_key(cx);
        cx.notify();
    }

    /// Enter on the cursor row: play it, or tick it when a selection is being built.
    fn activate_cursor(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.selection.cursor() else {
            return;
        };
        if index >= self.rows.len() {
            return;
        }
        if self.selection.is_active() {
            self.toggle_selected(index, cx);
        } else {
            cx.emit(TrackListEvent::Play(index));
        }
    }

    /// Select every row between the last one picked and `index`, the way a shift-click reads.
    fn select_through(&mut self, index: usize, cx: &mut Context<Self>) {
        self.resolve_everything();
        let rows = &self.rows;
        self.selection
            .extend_to(index, |slot| rows.get(slot).map(|row| row.key.clone()));
        cx.notify();
        cx.emit(TrackListEvent::SelectionChanged);
    }

    /// The columns the rows draw, for a page's header to sit over them.
    pub fn layout(&self) -> Layout {
        let standard = page_layout(self.options);
        match self.available {
            Some(available) => columns::fit(&standard, available, self.rem),
            None => standard,
        }
    }

    /// Whether the list is too narrow for columns and draws two-line rows instead.
    pub fn stacked(&self) -> bool {
        self.available
            .is_some_and(|width| columns::should_stack(&page_layout(self.options), width, self.rem))
    }

    fn row(
        &self,
        index: usize,
        columns: &Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(track) = self.rows.get(index) else {
            return div().into_any_element();
        };
        let key = track.key.clone();
        let playing = self.options.now_playing.lights(self.queued)
            && self.playing.as_deref() == Some(key.as_str());
        let selected = self.selection.contains(&key);
        let lead = self.options.show_index.then(|| {
            let number = match self.options.track_numbers {
                true => track.track_number.unwrap_or(index as u32 + 1),
                false => index as u32 + 1,
            };
            SharedString::from(number.to_string())
        });
        let height = row_height(self.stacked(), window);
        let target = self.row_target(index);
        // A row inside a selection drags the selection; the queue is where it lands.
        let keys: Vec<String> = match selected {
            true => target.keys().iter().map(ToString::to_string).collect(),
            false => vec![key.clone()],
        };
        let label = target.label();
        let menu = Rc::new(
            move |popup, window: &mut Window, cx: &mut Context<PopupMenu>| {
                menus::build(target.clone(), popup, window, cx)
            },
        );
        TrackRow::new(track, index)
            .columns(columns.clone())
            .height(height)
            .lead(lead)
            .cover(self.options.show_cover && self.row_images)
            .playing(playing)
            .stored(self.stored.contains(&key))
            .selected(selected)
            .picking(self.options.selectable && self.selection.is_active())
            .cursor(self.selection.cursor() == Some(index))
            .stacked(self.stacked())
            .drag(TrackDrag {
                keys: keys.into(),
                label,
                origin: Some((cx.entity_id(), index)),
            })
            .when(self.row_actions.reorder, |row| {
                let (list, id) = (self.me.clone(), cx.entity_id());
                row.drop_zones(
                    ReorderDropZones::new(("track-row-drop", index), height, index)
                        .on_drop::<TrackDrag>(move |drag, at, _, cx| {
                            let Some((origin, from)) = drag.origin else {
                                return;
                            };
                            let to = if at > from { at - 1 } else { at };
                            if origin == id && to != from {
                                list.update(cx, |_, cx| {
                                    cx.emit(TrackListEvent::Reorder { from, to })
                                })
                                .ok();
                            }
                        }),
                )
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // A click is also where the arrows should carry on from.
                this.selection.set_cursor(Some(index));
                window.focus(&this.focus, cx);
                let modifiers = event.modifiers();
                // Ctrl/cmd picks one, shift extends from the last pick.
                if modifiers.secondary() {
                    this.toggle_selected(index, cx);
                } else if modifiers.shift && this.selection.is_active() {
                    this.select_through(index, cx);
                } else if this.selection.is_active() {
                    this.toggle_selected(index, cx);
                } else if crate::phone::is_touch(cx) || event.click_count() >= 2 {
                    cx.emit(TrackListEvent::Play(index));
                } else {
                    cx.notify();
                }
            }))
            .on_play({
                let list = self.me.clone();
                move |_, cx| {
                    list.update(cx, |_, cx| cx.emit(TrackListEvent::Play(index)))
                        .ok();
                }
            })
            .on_pick(cx.listener(move |this, _: &bool, _, cx| this.toggle_selected(index, cx)))
            .when(self.options.selectable, |row| {
                let list = self.me.clone();
                row.on_long_press(move |_, cx| {
                    list.update(cx, |this, cx| this.long_press(index, cx)).ok();
                })
            })
            .menu(menu)
            .into_any_element()
    }
}

impl Render for TrackList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.rows.len();
        crate::scroll::smooth_list("track-list", &self.scroll, window, cx);
        let measured = crate::measure::width(("track-list-width", cx.entity_id()), window, cx);
        let width = measured.get(cx);
        let rem = window.rem_size();
        if width != self.available || rem != self.rem {
            self.available = width;
            self.rem = rem;
            cx.notify();
        }
        let root = v_flex()
            .relative()
            .size_full()
            .child(measured.probe())
            // Without a handle here no list took arrows, Enter, select-all or Escape.
            .track_focus(&self.focus);
        focus::space_plays(root, &self.focus)
            .key_context("TrackList")
            .on_action(cx.listener(|this, _: &CursorDown, _, cx| this.move_cursor(1, cx)))
            .on_action(cx.listener(|this, _: &CursorUp, _, cx| this.move_cursor(-1, cx)))
            .on_action(cx.listener(|this, _: &ActivateRow, _, cx| this.activate_cursor(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &PlayNextSelection, _, cx| {
                this.emit_keys(TrackListEvent::PlayNext, cx)
            }))
            .on_action(cx.listener(|this, _: &QueueSelection, _, cx| {
                this.emit_keys(TrackListEvent::Queue, cx)
            }))
            .on_action(cx.listener(|this, _: &FavoriteSelection, _, cx| {
                this.emit_keys(TrackListEvent::ToggleFavorite, cx)
            }))
            .on_action(cx.listener(|this, _: &RemoveSelection, window, cx| {
                this.remove_selection(window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveRowUp, _, cx| this.move_row(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveRowDown, _, cx| this.move_row(1, cx)))
            .on_action(cx.listener(|this, _: &ClearSelection, _, cx| {
                if this.selection.is_active() {
                    this.clear_selection(cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(
                uniform_list(
                    "track-list",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                        if crate::phone::is_touch(cx) && this.options.show_cover && this.row_images
                        {
                            let ahead = range.start.saturating_sub(8)
                                ..range.end.saturating_add(8).min(this.rows.len());
                            let edge = store::decode_edge(
                                style::to_px(style::row_cover(), window),
                                window,
                            );
                            for track in &this.rows[ahead] {
                                if let Some(artwork) = &track.artwork {
                                    store::prefetch_artwork(artwork, edge, window, cx);
                                }
                            }
                        }
                        let columns = this.layout();
                        range
                            .map(|index| this.row(index, &columns, window, cx))
                            .collect()
                    }),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .size_full(),
            )
            .when(self.page.is_none(), |list| {
                let right = if crate::phone::is_compact(cx) {
                    px(0.)
                } else {
                    px(-12.)
                };
                let playing_marker = (count > 1 && self.scroll_room() > px(0.))
                    .then(|| self.playing_row())
                    .flatten()
                    .map(|playing_idx| {
                        let scroll = self.scroll.clone();
                        playing_marker((playing_idx as f32 + 0.5) / count as f32, right, cx)
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                scroll.scroll_to_item(playing_idx, ScrollStrategy::Center);
                            })
                    });
                list.child(crate::scroll::bar_with_right(
                    "track-list-scrollbar",
                    &self.scroll,
                    right,
                ))
                .children(playing_marker)
            })
            .when_some(self.page.clone(), |list, page| {
                let painted = self.painted.clone();
                let (list_id, playing) = (cx.entity_id(), self.playing_row());
                list.relative().child(
                    canvas(
                        move |bounds, window, _| {
                            painted.set((bounds, page.offset()));
                            let row = playing.map(|at| {
                                let height = bounds.size.height / count as f32;
                                (bounds.top() + height * at as f32 - page.offset(), height)
                            });
                            page.mark(list_id, row, window);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}

/// The mark on a scrollbar beside the song now playing, `at` a share of the way down.
fn playing_marker(at: f32, right: Pixels, cx: &App) -> Stateful<Div> {
    div()
        .id("track-list-playing-marker")
        .absolute()
        .right(right + px(4.))
        .top(relative(at.clamp(0.01, 0.99)))
        .mt(px(-4.))
        .w(px(6.))
        .h(px(8.))
        .rounded_full()
        .bg(cx.theme().primary)
        .cursor_pointer()
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(t("jump_to_current_song")).build(window, cx)
        })
        .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
}

/// A page's own scrollbar over the lists that scroll with it, marking the song now playing.
pub fn page_bar(id: &'static str, page: &crate::scroll::Reveal, cx: &App) -> AnyElement {
    let marker = page.playing_at().map(|at| {
        let page = page.clone();
        playing_marker(at, px(0.), cx).on_click(move |_, window, cx| {
            cx.stop_propagation();
            page.show_playing();
            window.refresh();
        })
    });
    div()
        .absolute()
        .inset_0()
        .child(crate::scroll::bar(id, page.handle()))
        .children(marker)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{NowPlaying, TrackList, TrackListOptions, beside, page_layout};
    use crate::columns;
    use crate::scroll::Reveal;
    use api::{ArtistCredit, TrackInfo};
    use gpui_kit::{
        AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
        Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, TestAppContext,
        VisualTestContext, Window, div, px,
    };

    fn credit(name: &str, key: Option<&str>) -> ArtistCredit {
        ArtistCredit {
            name: name.into(),
            key: key.map(Into::into),
        }
    }

    fn row(credits: Vec<ArtistCredit>) -> TrackInfo {
        let artist = credits
            .iter()
            .map(|credit| credit.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        TrackInfo {
            artist,
            credits,
            ..TrackInfo::default()
        }
    }

    struct Page {
        list: Entity<TrackList>,
        scroll: ScrollHandle,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(div().h(px(500.)))
                .child(div().h(px(4000.)).child(self.list.clone()))
                .child(div().h(px(500.)))
        }
    }

    #[gpui_kit::test]
    fn a_list_scrolled_by_its_page_marks_the_playing_row_there(cx: &mut TestAppContext) {
        crate::a11y_tests::boot(cx);
        let scroll = ScrollHandle::new();
        let reveal = Reveal::new(scroll.clone());
        let list = cx.new(|cx| TrackList::new(cx).reveal_in(reveal.clone()));
        let (_, cx) = cx.add_window_view(|_, _| Page {
            list: list.clone(),
            scroll: scroll.clone(),
        });
        let play = |key: Option<&str>, cx: &mut VisualTestContext| {
            list.update(cx, |list, cx| list.set_playing(key.map(Into::into), cx));
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
            reveal.playing_at()
        };
        let rows = (0..100).map(|row| TrackInfo {
            key: row.to_string(),
            ..TrackInfo::default()
        });
        list.update(cx, |list, cx| list.set_rows(rows.collect(), cx));
        assert_eq!(play(None, cx), None);
        // Row 50 of 100 spans 40 px of the list, which starts 500 px down a page of 5000.
        let at = play(Some("50"), cx).expect("the row is marked");
        assert!((at - 2520. / 5000.).abs() < 1e-3, "{at}");
        reveal.show_playing();
        let middle = px(2520.) + scroll.offset().y;
        assert!((middle - scroll.bounds().size.height / 2.).abs() < px(1.));
        assert_eq!(play(Some("elsewhere"), cx), None);
    }

    fn ids(layout: &columns::Layout) -> Vec<&'static str> {
        layout.iter().map(|shown| shown.spec.id).collect()
    }

    #[test]
    fn beside_drops_the_page_artist_by_key() {
        let row = beside(
            row(vec![credit("A", Some("a")), credit("B", Some("b"))]),
            "a",
        );
        assert_eq!(row.artist, "B");
        assert_eq!(row.credits, vec![credit("B", Some("b"))]);
    }

    #[test]
    fn beside_leaves_a_sole_artist_row_blank() {
        let row = beside(row(vec![credit("A", Some("a"))]), "a");
        assert_eq!(row.artist, "");
        assert!(row.credits.is_empty());
    }

    #[test]
    fn beside_never_matches_by_name() {
        let before = row(vec![credit("a", None)]);
        let after = beside(before.clone(), "a");
        assert_eq!(after.artist, before.artist);
        assert_eq!(after.credits, before.credits);
    }

    #[test]
    fn page_layout_hides_artist_only_when_asked() {
        let hidden = TrackListOptions {
            show_artist: false,
            ..TrackListOptions::default()
        };
        assert_eq!(ids(&page_layout(hidden)), ["title", "album", "duration"]);
        assert_eq!(
            ids(&page_layout(TrackListOptions::default())),
            ids(&columns::standard(true))
        );
    }

    #[test]
    fn a_listing_waiting_for_its_queue_stays_dark_until_it_plays() {
        assert!(NowPlaying::ByKey.lights(false));
        assert!(!NowPlaying::WhenQueued.lights(false));
        assert!(NowPlaying::WhenQueued.lights(true));
    }
}
