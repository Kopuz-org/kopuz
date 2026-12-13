//! The tracks facet: the shared table with moveable, resizable, hideable columns, groups, and paging.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use api::{QueueContext, TrackInfo};
use components::columns::{self as table, Layout};
use components::format::t;
use components::track_header::{ColumnMove, ColumnResize};
use components::track_list::TrackDrag;
use components::track_row::RowMenu;
use components::{TrackHeader, TrackRow, menus, style};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FontWeight, IntoElement, ParentElement as _, Pixels,
    SharedString, Styled as _, WeakEntity, Window, div, uniform_list,
};
use store::layout::{Column, Density};
use store::{Link, Target, actions};

use crate::columns::{self, MAX_WIDTH, MIN_WIDTH};
use crate::filters;
use crate::{Library, Line};

/// What every row of one frame shares.
struct Frame {
    layout: Layout,
    stacked: bool,
    covers: bool,
    picked: Arc<[String]>,
}

impl Library {
    /// The lines the table draws: the loaded rows, with a heading wherever a group starts.
    pub(crate) fn rebuild_lines(&mut self) {
        self.lines.clear();
        let Some(field) = self.group_by().map(str::to_string) else {
            return;
        };
        let mut current: Option<String> = None;
        for (index, row) in self.rows.iter().enumerate() {
            let group = self.group_of(&field, row);
            if current.as_deref() != Some(group.as_str()) {
                self.lines
                    .push(Line::Group(SharedString::from(group.clone())));
                current = Some(group);
            }
            self.lines.push(Line::Track(index));
        }
    }

    /// What group a row falls in. A year is the album's, since a track row carries none.
    fn group_of(&self, field: &str, row: &TrackInfo) -> String {
        match field {
            "artist" => non_empty(&row.artist),
            "year" => self
                .albums_meta
                .get(&row.album_id)
                .map(|meta| meta.year)
                .filter(|year| *year > 0)
                .map(|year| year.to_string())
                .unwrap_or_else(|| t("library_group_unknown").to_string()),
            _ => non_empty(&row.album),
        }
    }

    /// Start playing at `index`, over whatever the filter set describes.
    /// The queue a windowed listing plays: the daemon materializes the filter itself, so a 40,000-row queue never crosses the wire.
    pub(crate) fn filter_context(&self) -> Option<QueueContext> {
        (!self.whole && self.filters().folder.is_none()).then(|| QueueContext::Filter {
            filter: self.filters().track_filter(self.sort()),
        })
    }

    /// Whether the queue is this listing: the same filter for a windowed one, the same rows for a whole one.
    pub(crate) fn listing_queued(&self, cx: &App) -> bool {
        let queue = store::QueueModel::global(cx).read(cx);
        match self.filter_context() {
            Some(context) => queue.built_from(&context, self.total()),
            None => queue.holds_tracks(&self.rows),
        }
    }

    pub(crate) fn play_from(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.stale(cx) {
            return;
        }
        if let Some(context) = self.filter_context() {
            let queue = store::QueueModel::global(cx);
            let key = self.track_at(index).map(|track| track.key.clone());
            // A reordered queue keeps its context and length, so the clicked row must still sit at its index.
            let same = queue.read(cx).built_from(&context, self.total())
                && key.is_some()
                && queue.read(cx).physical_key(index) == key.as_deref();
            match same {
                true => queue.update(cx, |queue, cx| queue.jump_physical(index as u32, cx)),
                false => actions::play_context(context, Some(index as u32), cx),
            }
            return;
        }
        let keys: Vec<String> = self.rows.iter().map(|row| row.key.clone()).collect();
        actions::play_listing(keys, index, cx);
    }

    /// Play the whole listing from the top, or shuffled from a random row; replacing the queue offers Undo.
    pub(crate) fn play_whole(&mut self, shuffle: bool, cx: &mut Context<Self>) {
        if self.stale(cx) || self.total() == 0 {
            return;
        }
        let Some(context) = self.filter_context() else {
            let keys: Vec<String> = self.rows.iter().map(|row| row.key.clone()).collect();
            match shuffle {
                true => commands::shuffle_play(&keys, cx),
                false => actions::play_all(keys, cx),
            }
            return;
        };
        if shuffle {
            commands::set_shuffle(true, cx);
        }
        let shuffled = shuffle || store::PlayerModel::global(cx).read(cx).shuffle();
        let start = match shuffled {
            true => random_below(self.total()),
            false => 0,
        };
        actions::play_context(context, Some(start), cx);
    }

    /// The table: its header and the rows under it, of which only a screenful is ever built.
    pub(crate) fn table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        components::scroll::smooth_list("library-table", &self.scroll, window, cx);
        let grouped = self.group_by().is_some();
        let count = match grouped {
            true => self.lines.len(),
            false => self.total(),
        };
        let sticky = grouped.then(|| self.sticky_group()).flatten();
        let room = components::measure::width(("library-table-width", cx.entity_id()), window, cx);
        let available = room.get(cx);
        let visible = table::visible(&self.columns);
        let layout = table::fit(
            &visible,
            available.unwrap_or(gpui_kit::px(f32::MAX)),
            window.rem_size(),
        );
        let stacked =
            available.is_some_and(|width| table::should_stack(&visible, width, window.rem_size()));
        let height = table_row_height(
            style::density_row(self.density),
            stacked,
            components::phone::is_compact(cx),
        );
        v_flex()
            .relative()
            .size_full()
            .gap_2()
            .when(!stacked, |column| {
                column.child(self.header(layout.clone(), cx))
            })
            .when(grouped, |column| {
                // The slot is always there, so the list does not jump when the first heading scrolls off.
                let slot = h_flex()
                    .w_full()
                    .h(style::list_row())
                    .flex_shrink_0()
                    .px_2()
                    .items_center()
                    .rounded(style::radius_lg())
                    .when(sticky.is_some(), |slot| {
                        slot.bg(style::white(style::RAISED, cx))
                    })
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(style::white(style::TEXT_SECONDARY, cx))
                    .children(sticky);
                column.child(slot)
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list(
                            "library-table",
                            count,
                            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                                this.note_visible(&range, cx);
                                this.ensure_window(&range, window, cx);
                                let frame = this.frame(layout.clone(), stacked, cx);
                                range
                                    .map(|index| this.line(index, grouped, height, &frame, cx))
                                    .collect()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .size_full()
                        .when_some(crate::phone_clearance(cx), |list, inset| list.pb(inset)),
                    )
                    .child(components::scroll::bar_with_right(
                        "library-tracks-scrollbar",
                        &self.scroll,
                        if components::phone::is_compact(cx) {
                            gpui_kit::px(0.)
                        } else {
                            gpui_kit::px(-12.)
                        },
                    )),
            )
            .child(room.probe())
            .into_any_element()
    }

    /// The heading the topmost visible row belongs to, pinned above the list once its own has scrolled off.
    fn sticky_group(&self) -> Option<SharedString> {
        self.lines[..self.visible_from.min(self.lines.len())]
            .iter()
            .rev()
            .find_map(|line| match line {
                Line::Group(name) => Some(name.clone()),
                Line::Track(_) => None,
            })
    }

    /// Where the viewport starts, for the pinned heading. Only a change of group costs a frame.
    fn note_visible(&mut self, range: &std::ops::Range<usize>, cx: &mut Context<Self>) {
        if self.visible_from == range.start {
            return;
        }
        let was_scrolled = self.visible_from > 0;
        let is_scrolled = range.start > 0;
        let before = self.sticky_group();
        self.visible_from = range.start;
        if self.group_by().is_some() && before != self.sticky_group() {
            cx.notify();
        }
        if was_scrolled != is_scrolled
            && let Some(panel) = self.listening.clone()
        {
            cx.defer(move |cx| {
                panel.update(cx, |panel, cx| panel.set_scrolled(is_scrolled, cx));
            });
        }
    }

    fn line(
        &self,
        index: usize,
        grouped: bool,
        height: Pixels,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !grouped {
            return self.row(index, index, height, frame, cx);
        }
        match self.lines.get(index) {
            Some(Line::Group(name)) => h_flex()
                .w_full()
                .h(height)
                .items_center()
                .px_2()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(style::white(style::TEXT_SECONDARY, cx))
                .child(name.clone())
                .into_any_element(),
            Some(Line::Track(row)) => self.row(*row, index, height, frame, cx),
            None => div().h(height).into_any_element(),
        }
    }

    /// What every row of one frame shares, read once rather than once per row.
    fn frame(&self, layout: Layout, stacked: bool, cx: &App) -> Frame {
        Frame {
            layout,
            stacked,
            covers: self.density == Density::Comfortable
                && store::ConfigModel::global(cx).read(cx).row_images(),
            picked: self.selection.picked_shared(),
        }
    }

    /// One row, or the shape of one while its window is still being read.
    fn row(
        &self,
        index: usize,
        slot: usize,
        height: Pixels,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let covers = frame.covers;
        let Some(track) = self.track_at(index) else {
            return components::skeleton::row(slot, height, covers, frame.layout.len(), cx)
                .into_any_element();
        };
        let key = track.key.clone();
        let selected = self.selection.contains(&key);
        let shared = selected && !self.selection.is_everything();
        let drag_keys: Arc<[String]> = match shared {
            true => frame.picked.clone(),
            false => Arc::from([key.clone()]),
        };
        let drag_label = match drag_keys.len() {
            0 | 1 => SharedString::from(track.title.clone()),
            many => SharedString::from(format!("{} +{}", track.title, many - 1)),
        };
        let menu: RowMenu = match shared {
            true => {
                let (picked, title) = (frame.picked.clone(), track.title.clone());
                Rc::new(menus::lazy_builder(move || {
                    let keys = picked.iter().map(|key| SharedString::from(key.clone()));
                    Target::selection(keys.collect(), title.clone())
                }))
            }
            false => Rc::new(menus::builder(Target::track(
                track.key.clone(),
                track.title.clone(),
            ))),
        };
        TrackRow::new(track, slot)
            .columns(frame.layout.clone())
            .stacked(frame.stacked)
            .height(height)
            .lead(Some(SharedString::from((index + 1).to_string())))
            .cover(covers)
            .stored(store::DownloadsModel::global(cx).read(cx).is_stored(&key))
            .plays(self.plays_for(track))
            .rating(self.rating_for(track))
            .genre(self.genre_of(track).to_string())
            .playing(self.is_playing(&key))
            .selected(selected)
            .picking(self.selection.is_active())
            .cursor(self.selection.cursor() == Some(index))
            .on_play({
                let page = cx.weak_entity();
                move |window, cx| {
                    page.update(cx, |this, cx| {
                        window.focus(&this.focus, cx);
                        this.selection.set_cursor(Some(index));
                        this.play_from(index, cx);
                        cx.notify();
                    })
                    .ok();
                }
            })
            .drag(TrackDrag {
                keys: drag_keys,
                label: drag_label,
                origin: None,
            })
            .on_click(cx.listener({
                let key = key.clone();
                move |this, event: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    let modifiers = event.modifiers();
                    if modifiers.secondary() {
                        this.selection.toggle(&key, index);
                    } else if modifiers.shift && this.selection.is_active() {
                        let offset = this.pager.offset();
                        let whole = this.whole;
                        let rows = this.rows.clone();
                        let missing = Cell::new(None::<(usize, usize)>);
                        this.selection.extend_to(index, |slot| {
                            let at = match whole {
                                true => Some(slot),
                                false => slot.checked_sub(offset),
                            };
                            let key = at.and_then(|at| rows.get(at)).map(|row| row.key.clone());
                            if key.is_none() {
                                let (low, high) = missing.get().unwrap_or((slot, slot));
                                missing.set(Some((low.min(slot), high.max(slot))));
                            }
                            key
                        });
                        if let Some((low, high)) = missing.get() {
                            this.fetch_range(low..high + 1, index, cx);
                        }
                    } else if this.selection.is_active() {
                        this.selection.toggle(&key, index);
                    } else if components::phone::is_touch(cx) || event.click_count() >= 2 {
                        this.selection.set_cursor(Some(index));
                        this.play_from(index, cx);
                    } else {
                        this.selection.set_cursor(Some(index));
                    }
                    cx.notify();
                }
            }))
            .on_long_press({
                let (page, key) = (cx.weak_entity(), key.clone());
                move |_, cx| {
                    page.update(cx, |this, cx| {
                        if !this.selection.is_active() {
                            this.selection.toggle(&key, index);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            })
            .on_pick(cx.listener(move |this, _: &bool, _, cx| {
                this.selection.toggle(&key, index);
                cx.notify();
            }))
            .menu(menu)
            .into_any_element()
    }

    /// A shift-click reached rows no page holds yet: read them, then extend again with their keys in hand.
    fn fetch_range(&mut self, range: Range<usize>, index: usize, cx: &mut Context<Self>) {
        let page = store::paging::page(range.start, range.len());
        let filter = self.filters.track_filter(&self.sort);
        let folder = self.filters.folder.clone();
        let call = Link::global(cx).call(move |api| {
            let (filter, folder) = (filter.clone(), folder.clone());
            async move {
                match folder {
                    Some(prefix) => api.folder_tracks(prefix, page).await,
                    None => api.tracks(filter, page).await,
                }
            }
        });
        let start = range.start;
        cx.spawn(async move |this, cx| {
            let reply = call.await;
            this.update(cx, |this, cx| match reply {
                Ok(read) => {
                    if !this.selection.is_active() {
                        return;
                    }
                    let fetched: HashMap<usize, String> = read
                        .items
                        .into_iter()
                        .enumerate()
                        .map(|(at, track)| (start + at, track.key))
                        .collect();
                    let (offset, whole) = (this.pager.offset(), this.whole);
                    let rows = this.rows.clone();
                    this.selection.extend_to(index, |slot| {
                        let at = match whole {
                            true => Some(slot),
                            false => slot.checked_sub(offset),
                        };
                        at.and_then(|at| rows.get(at))
                            .map(|row| row.key.clone())
                            .or_else(|| fetched.get(&slot).cloned())
                    });
                    cx.notify();
                }
                Err(error) => {
                    tracing::warn!(%error, "could not read the rows a range selection spans");
                    store::Notices::failed(&error, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The header: a sort control per column, a grip between them, and a menu to hide them.
    fn header(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let sort = self.sort();
        let page = cx.entity().downgrade();
        let held = self.columns.clone();
        let header = TrackHeader::new("library-header", layout)
            .sort(
                Some((sort.field.as_str(), sort.descending)),
                |id| {
                    filters::is_server_sortable(id)
                        || matches!(id, "format" | "sample_rate" | "bit_depth" | "bitrate")
                },
                cx.listener(|this, id: &str, _, cx| {
                    let next = match this.is_liked() {
                        true => this.sort().toggled_or_unsorted(id),
                        false => this.sort().toggled(id),
                    }
                    .to_layout();
                    this.write_facet(cx, move |facet| {
                        if facet.group_by.as_deref() != Some(next.field.as_str()) {
                            facet.group_by = None;
                        }
                        facet.sort = next;
                    });
                }),
            )
            .reorder(cx.listener(|this, moved: &ColumnMove, _, cx| {
                let mut held = this.columns.clone();
                columns::reorder(&mut held, moved.moved, moved.before);
                this.columns = held.clone();
                this.write_facet(cx, move |facet| facet.columns = held);
            }))
            .resize(cx.listener(|this, resize: &ColumnResize, _, cx| {
                this.resize_column(resize.id, resize.width, cx)
            }))
            .menu(move |menu, window, cx| columns_menu(page.clone(), &held, menu, window, cx));
        match self.selection.is_active() {
            true => header
                .select_all(
                    self.selection.is_everything(),
                    cx.listener(|this, _: &bool, _, cx| {
                        match this.selection.is_everything() {
                            true => this.selection.clear(),
                            false => this.selection.select_everything(),
                        }
                        cx.notify();
                    }),
                )
                .into_any_element(),
            false => header.into_any_element(),
        }
    }

    fn resize_column(&mut self, id: &str, width: f32, cx: &mut Context<Self>) {
        let width = width.clamp(MIN_WIDTH, MAX_WIDTH);
        let mut held = self.columns.clone();
        let Some(column) = held.iter_mut().find(|column| column.id == id) else {
            return;
        };
        if column.width == Some(width) {
            return;
        }
        column.width = Some(width);
        self.columns = held.clone();
        self.write_facet(cx, move |facet| facet.columns = held);
    }
}

/// The show-and-hide menu, reached from the header's right-click and from the toolbar alike.
pub(crate) fn columns_menu(
    page: WeakEntity<Library>,
    held: &[Column],
    menu: PopupMenu,
    _: &mut Window,
    _: &mut Context<PopupMenu>,
) -> PopupMenu {
    let toggle = move |id: &str, cx: &mut App| {
        let id = id.to_string();
        page.update(cx, |this, cx| {
            let mut columns = this.columns.clone();
            if let Some(column) = columns.iter_mut().find(|column| column.id == id) {
                column.visible = !column.visible;
            }
            this.columns = columns.clone();
            this.write_facet(cx, move |facet| facet.columns = columns);
        })
        .ok();
    };
    table::hide_menu(held, Rc::new(toggle), menu)
}

/// A start row for a shuffled listing; store's own helper is private.
fn random_below(len: usize) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let value = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    (value % len.max(1) as u64) as u32
}

fn non_empty(value: &str) -> String {
    match value.trim().is_empty() {
        true => t("library_group_unknown").to_string(),
        false => value.trim().to_string(),
    }
}

/// One listing row: the density's height, a phone's touch row at the least, and the media row once rows go two-line.
fn table_row_height(density: Pixels, stacked: bool, compact: bool) -> Pixels {
    let base = match compact {
        true => density.max(components::phone::ROW),
        false => density,
    };
    match stacked {
        true => base.max(style::media_row()),
        false => base,
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::*;

    #[test]
    fn a_shuffled_start_lands_inside_the_listing() {
        assert_eq!(random_below(1), 0);
        assert_eq!(random_below(0), 0);
        assert!((0..200).all(|_| random_below(7) < 7));
    }

    #[test]
    fn a_stacked_row_is_never_shorter_than_the_media_row() {
        assert_eq!(
            table_row_height(px(32.), true, false),
            style::media_row().max(px(32.))
        );
    }

    #[test]
    fn a_phone_row_keeps_its_touch_height() {
        assert_eq!(
            table_row_height(px(32.), false, true),
            components::phone::ROW
        );
    }

    #[test]
    fn a_one_line_desktop_row_keeps_its_density() {
        assert_eq!(table_row_height(px(44.), false, false), px(44.));
    }
}
