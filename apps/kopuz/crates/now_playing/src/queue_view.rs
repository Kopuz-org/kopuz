//! The queue: what has been played, what is playing, and what is next, in one list.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use components::format::{duration, t, t_with};
use components::{
    Axis, EmptyState, Heading, Link, PlayingFromLink, QueueRow, ReorderDropZones, Roving,
    SectionHeading, Step, Tone, TrackDrag, dialogs, focus, icons, style,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, ExternalPaths, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, Pixels, Render, ScrollStrategy, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled, Subscription, UniformListScrollHandle,
    Window, div, px, rems, uniform_list,
};
use store::layout::QueueStyle;
use store::{ConfigModel, LayoutModel, PlaylistsModel, QueueModel, SourcesModel, Target};

// Above this point in a row a drop lands before it, below it after.
const DROP_SPLIT: Pixels = px(23.);
const TOOL_GLYPH: Pixels = px(13.);

const CLEAR: &str = "icons/list-x.svg";
const SAVE: &str = "icons/bookmark-plus.svg";

/// One line of the list: a section heading, or the queue row at that play-order index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    History(usize),
    Now,
    Next(usize),
    Track(usize),
}

/// One or more queue rows dragged over the list, to reorder or drag out to remove.
#[derive(Clone)]
struct QueueRowDrag {
    indices: Vec<u32>,
    label: SharedString,
}

impl Render for QueueRowDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        components::DragChip::new(self.label.clone())
    }
}

/// Remove a set of queue indices (in descending order) and show an Undo toast restoring them.
fn remove_indices_with_undo(indices: &[u32], cx: &mut App) {
    if indices.is_empty() {
        return;
    }
    let mut sorted: Vec<u32> = indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() == 1 {
        store::actions::queue_remove(sorted[0], cx);
        return;
    }
    let snapshot: Vec<(u32, String)> = {
        let queue = QueueModel::global(cx).read(cx);
        sorted
            .iter()
            .filter_map(|&idx| {
                queue
                    .items()
                    .get(idx as usize)
                    .map(|track| (idx, track.key.clone()))
            })
            .collect()
    };
    if snapshot.is_empty() {
        return;
    }
    let count = snapshot.len();
    QueueModel::global(cx).update(cx, |queue, cx| {
        for &(idx, _) in snapshot.iter().rev() {
            queue.remove(idx, cx);
        }
    });
    store::Notices::undo(
        t_with("removed_from_queue_many", &[("count", count.into())]),
        move |cx| {
            let restore = snapshot.clone();
            QueueModel::global(cx).update(cx, |queue, cx| {
                for (idx, key) in restore {
                    queue.insert(idx, vec![key], cx);
                }
            });
        },
        cx,
    );
}

/// Move one or more sorted queue indices to land at `insert_at`.
fn move_indices(indices: &[u32], insert_at: u32, count: u32, cx: &mut App) {
    if indices.is_empty() || count == 0 {
        return;
    }
    if indices.len() == 1 {
        if let Some(to) = move_target(indices[0], insert_at, count) {
            let from = indices[0];
            QueueModel::global(cx).update(cx, move |queue, cx| queue.move_item(from, to, cx));
        }
        return;
    }
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let before_target = sorted.iter().filter(|&&i| i < insert_at).count() as u32;
    let keys: Vec<String> = {
        let queue = QueueModel::global(cx).read(cx);
        sorted
            .iter()
            .filter_map(|&idx| queue.items().get(idx as usize).map(|t| t.key.clone()))
            .collect()
    };
    if keys.is_empty() {
        return;
    }
    let dest = insert_at.saturating_sub(before_target);
    QueueModel::global(cx).update(cx, |queue, cx| {
        for &idx in sorted.iter().rev() {
            queue.remove(idx, cx);
        }
        queue.insert(dest, keys, cx);
    });
}

/// An insertion point turned into the index `QueueEdit::Move` wants, or nothing when it is a no-op.
fn move_target(from: u32, insert_at: u32, count: u32) -> Option<u32> {
    if from >= count || insert_at > count {
        return None;
    }
    let to = if from < insert_at {
        insert_at.saturating_sub(1)
    } else {
        insert_at
    };
    (to < count && to != from).then_some(to)
}

fn insert_at(at: u32, keys: Vec<String>, cx: &mut App) {
    QueueModel::global(cx).update(cx, move |queue, cx| queue.insert(at, keys, cx));
}

#[derive(Debug, Default, PartialEq, Eq)]
struct DroppedMedia {
    playlists: Vec<PathBuf>,
    audio_files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
}

fn is_playlist_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "m3u" | "m3u8"))
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "flac" | "mp3" | "m4a" | "wav" | "ogg" | "opus" | "mp4" | "mka"
            )
        })
}

fn classify_external_paths(paths: &[PathBuf]) -> DroppedMedia {
    let mut out = DroppedMedia::default();
    for path in paths {
        if path.is_dir() {
            out.folders.push(path.clone());
        } else if is_playlist_file(path) {
            out.playlists.push(path.clone());
        } else if is_audio_file(path) {
            out.audio_files.push(path.clone());
        }
    }
    out
}

fn handle_external_drop(dropped: &ExternalPaths, at: u32, cx: &mut App) {
    let classified = classify_external_paths(dropped.paths());
    if !classified.audio_files.is_empty() {
        let keys: Vec<String> = classified
            .audio_files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let count = keys.len();
        insert_at(at, keys, cx);
        store::Notices::info(
            t_with("dropped_tracks_queued", &[("count", count.into())]),
            cx,
        );
    }

    for folder in classified.folders {
        let mut prefix = folder.to_string_lossy().into_owned();
        if !prefix.ends_with(std::path::MAIN_SEPARATOR) {
            prefix.push(std::path::MAIN_SEPARATOR);
        }
        let call = link::Link::global(cx)
            .call(move |api| async move { api.folder_tracks(prefix, store::all()).await });
        cx.spawn(async move |cx| match call.await {
            Ok(page) => {
                let keys: Vec<String> = page.items.into_iter().map(|t| t.key).collect();
                if !keys.is_empty() {
                    let count = keys.len();
                    cx.update(|cx| {
                        store::actions::append(keys, cx);
                        store::Notices::info(
                            t_with("dropped_tracks_queued", &[("count", count.into())]),
                            cx,
                        );
                    });
                }
            }
            Err(err) => {
                cx.update(|cx| store::Notices::failed(&err, cx));
            }
        })
        .detach();
    }

    for playlist_path in classified.playlists {
        let name = playlist_path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Imported Playlist")
            .to_string();
        let base_dir = playlist_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned());
        let link = link::Link::global(cx).clone();
        cx.spawn(async move |cx| {
            let bytes = cx
                .background_executor()
                .spawn(async move { std::fs::read(&playlist_path) })
                .await;
            let Ok(raw) = bytes else {
                return;
            };
            let m3u = String::from_utf8_lossy(&raw).into_owned();
            let import = link
                .call(move |api| async move { api.import_playlist(name, m3u, base_dir).await })
                .await;
            match import {
                Ok(imported) => {
                    let playlist_id = imported.id.clone();
                    let count = imported.matched;
                    if count > 0 {
                        let queued = link
                            .call(move |api| async move {
                                api.set_queue(api::SetQueueRequest {
                                    mode: api::QueueMode::Append,
                                    context: api::QueueContext::Playlist { id: playlist_id },
                                    start_index: None,
                                    shuffle: None,
                                })
                                .await
                            })
                            .await;
                        cx.update(|cx| match queued {
                            Ok(_) => store::Notices::info(
                                t_with("dropped_tracks_queued", &[("count", count.into())]),
                                cx,
                            ),
                            Err(err) => store::Notices::failed(&err, cx),
                        });
                    }
                }
                Err(err) => {
                    cx.update(|cx| store::Notices::failed(&err, cx));
                }
            }
        })
        .detach();
    }
}

/// The queue, with its history folded away and its upcoming rows under your hand.
pub struct QueueView {
    scroll: UniformListScrollHandle,
    lines: Vec<Line>,
    style: QueueStyle,
    auto_follow: bool,
    history_open: bool,
    followed: Option<u32>,
    /// Multi-selected queue indices (`Ctrl`/`Shift` click).
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    /// One tab stop for the rows; the arrows move the cursor over list slots.
    roving: Roving,
    /// The row the cursor should land on once the queue reports the move just asked for.
    cursor_to: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl QueueView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let queue = QueueModel::global(cx);
        let subscriptions = vec![
            cx.observe(&queue, |this, model, cx| {
                let position = model.read(cx).position();
                this.rebuild(cx);
                if position != this.followed {
                    this.followed = position;
                    this.follow();
                }
                cx.notify();
            }),
            cx.observe(&store::PlayerModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&LayoutModel::global(cx), |this, _, cx| {
                let style = store::layout(cx).sheet.queue;
                if style != this.style {
                    this.style = style;
                    this.rebuild(cx);
                    this.follow();
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            scroll: UniformListScrollHandle::new(),
            lines: Vec::new(),
            style: store::layout(cx).sheet.queue,
            auto_follow: true,
            history_open: false,
            followed: None,
            selected: BTreeSet::new(),
            anchor: None,
            roving: Roving::new(Axis::Column, cx),
            cursor_to: None,
            _subscriptions: subscriptions,
        };
        this.rebuild(cx);
        this
    }

    /// The section layout, recomputed where the queue changes rather than once a frame.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        self.build_lines(cx);
        let len = QueueModel::global(cx).read(cx).len();
        self.selected.retain(|&idx| idx < len);
        if self.anchor.is_some_and(|idx| idx >= len) {
            self.anchor = None;
        }
        self.roving.set_len(self.lines.len());
        if let Some(index) = self.cursor_to.take()
            && let Some(slot) = self.slot_of(index)
        {
            self.roving.set_cursor(slot);
            self.scroll.scroll_to_item(slot, ScrollStrategy::Nearest);
        }
        let cursor = self.roving.cursor();
        if !matches!(self.lines.get(cursor), Some(Line::Track(_)))
            && let Some(slot) = self
                .nearest_track(cursor, true)
                .or_else(|| self.nearest_track(cursor, false))
        {
            self.roving.set_cursor(slot);
        }
    }

    /// The list slot that holds the queue row at play-order `index`.
    fn slot_of(&self, index: usize) -> Option<usize> {
        self.lines
            .iter()
            .position(|line| *line == Line::Track(index))
    }

    /// The closest queue row at or beyond `from` in one direction; headings are not stops.
    fn nearest_track(&self, from: usize, forward: bool) -> Option<usize> {
        let track = |slot: &usize| matches!(self.lines.get(*slot), Some(Line::Track(_)));
        match forward {
            true => (from..self.lines.len()).find(track),
            false => (0..=from).rev().find(track),
        }
    }

    fn build_lines(&mut self, cx: &mut Context<Self>) {
        let queue = QueueModel::global(cx);
        let queue = queue.read(cx);
        let count = queue.len();
        let current = queue.position().map(|at| at as usize);
        self.lines.clear();
        let current = current.filter(|_| self.style == QueueStyle::Sections);
        let Some(current) = current else {
            self.lines.extend((0..count).map(Line::Track));
            return;
        };
        if current > 0 {
            self.lines.push(Line::History(current));
            if self.history_open {
                self.lines.extend((0..current).map(Line::Track));
            }
        }
        self.lines.push(Line::Now);
        self.lines.push(Line::Track(current));
        let upcoming = count.saturating_sub(current + 1);
        if upcoming > 0 {
            self.lines.push(Line::Next(upcoming));
            self.lines.extend((current + 1..count).map(Line::Track));
        }
    }

    fn follow(&self) {
        let Some(index) = self.followed else { return };
        if !self.auto_follow {
            return;
        }
        let (target, strategy) = match self.style {
            QueueStyle::Classic => (Line::Track(index as usize), ScrollStrategy::Center),
            // With history folded its heading is the top; opened, the top is the oldest song, so stop at "Now".
            QueueStyle::Sections if !self.history_open => {
                self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                return;
            }
            QueueStyle::Sections => (Line::Now, ScrollStrategy::Top),
        };
        if let Some(line) = self.lines.iter().position(|line| *line == target) {
            self.scroll.scroll_to_item_strict(line, strategy);
        }
    }

    fn rearm(&mut self, cx: &mut Context<Self>) {
        self.auto_follow = true;
        self.follow();
        cx.notify();
    }

    fn clear_upcoming(&mut self, cx: &mut Context<Self>) {
        let model = QueueModel::global(cx);
        let keys: Vec<String> = model
            .read(cx)
            .upcoming()
            .iter()
            .map(|track| track.key.clone())
            .collect();
        if keys.is_empty() {
            return;
        }
        let count = keys.len();
        model.update(cx, |queue, cx| queue.clear_upcoming(cx));
        store::Notices::undo(
            components::format::t_with("cleared_upcoming", &[("count", count.into())]),
            move |cx| {
                let keys = keys.clone();
                QueueModel::global(cx).update(cx, |queue, cx| queue.replace_upcoming(keys, cx));
            },
            cx,
        );
    }

    fn shuffle_upcoming(&mut self, cx: &mut Context<Self>) {
        QueueModel::global(cx).update(cx, |queue, cx| queue.shuffle_upcoming(cx));
    }

    fn save_as_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys: Vec<String> = QueueModel::global(cx)
            .read(cx)
            .items()
            .iter()
            .map(|track| track.key.clone())
            .collect();
        if keys.is_empty() {
            return;
        }
        dialogs::NamePrompt::create(
            t("save_queue_as_playlist"),
            t("up_next"),
            move |name, cx| {
                let keys = keys.clone();
                PlaylistsModel::global(cx)
                    .update(cx, |playlists, cx| playlists.create(name, keys, cx));
            },
        )
        .open(window, cx);
    }

    /// The row a list slot holds: a heading, or the queue row at that play-order index.
    fn line(&self, slot: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.lines.get(slot).copied() {
            Some(Line::Track(index)) => {
                let cursor = self.roving.is_active(slot, window);
                self.row(index, cursor, cx)
            }
            Some(Line::History(count)) => self.history_heading(count, window, cx),
            Some(Line::Now) => {
                heading("queue-now-heading", SectionHeading::new(t("queue_now"))).into_any_element()
            }
            Some(Line::Next(count)) => heading(
                "queue-next-heading",
                SectionHeading::new(t("queue_next_up")).count(count),
            )
            .into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn toggle_history(&mut self, cx: &mut Context<Self>) {
        self.history_open = !self.history_open;
        self.rebuild(cx);
        cx.notify();
    }

    fn history_heading(
        &self,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let glyph = if self.history_open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        let focus = focus::handle("queue-history-heading", window, cx);
        let ringed = focus::visible(focus.is_focused(window), cx);
        let heading = heading(
            "queue-history-heading",
            SectionHeading::new(t("queue_history")).count(count).beside(
                icons::icon(glyph)
                    .size(components::lead::GLYPH)
                    .text_color(style::slate_500(cx)),
            ),
        )
        .relative()
        .cursor_pointer()
        .on_click(cx.listener(|this, _, _, cx| this.toggle_history(cx)))
        .when(ringed, |heading| {
            heading.child(focus::ring(rems(0.375), cx))
        });
        focus::tab_stop(heading, &focus).into_any_element()
    }

    /// Arrows walk the rows, Enter plays one, Alt+arrows move it, Delete takes it out.
    fn key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.roving.is_focused(window) {
            cx.propagate();
            return;
        }
        let slot = self.roving.cursor();
        let held = match self.lines.get(slot) {
            Some(Line::Track(index)) => Some(*index),
            _ => None,
        };
        let keystroke = &event.keystroke;
        if keystroke.modifiers.alt {
            let count = QueueModel::global(cx).read(cx).len();
            let to = match (held, keystroke.key.as_str()) {
                (Some(at), "up") => at.checked_sub(1).map(|to| (at, to)),
                (Some(at), "down") => Some((at, at + 1)).filter(|(_, to)| *to < count),
                _ => None,
            };
            match to {
                Some((from, to)) => {
                    self.cursor_to = Some(to);
                    QueueModel::global(cx)
                        .update(cx, |queue, cx| queue.move_item(from as u32, to as u32, cx));
                }
                None => cx.propagate(),
            }
            return;
        }
        if keystroke.key == "escape" && !self.selected.is_empty() {
            self.selected.clear();
            self.anchor = None;
            cx.notify();
            return;
        }
        if matches!(keystroke.key.as_str(), "delete" | "backspace") {
            if !self.selected.is_empty() {
                let indices: Vec<u32> = self.selected.iter().map(|&i| i as u32).collect();
                self.selected.clear();
                self.anchor = None;
                remove_indices_with_undo(&indices, cx);
                cx.notify();
                return;
            }
            if let Some(index) = held {
                store::actions::queue_remove(index as u32, cx);
                return;
            }
        }
        match self.roving.walk(event) {
            Step::Moved(at) => {
                let forward = at > slot || at == 0;
                let landed = self
                    .nearest_track(at, forward)
                    .or_else(|| self.nearest_track(at, !forward))
                    .unwrap_or(slot);
                self.roving.set_cursor(landed);
                self.scroll.scroll_to_item(landed, ScrollStrategy::Nearest);
                cx.notify();
            }
            Step::Activate(at) => {
                if let Some(Line::Track(index)) = self.lines.get(at).copied() {
                    self.auto_follow = true;
                    QueueModel::global(cx).update(cx, |queue, cx| queue.jump(index as u32, cx));
                }
            }
            Step::Ignored => cx.propagate(),
        }
    }

    fn row(&self, index: usize, cursor: bool, cx: &mut Context<Self>) -> AnyElement {
        let model = QueueModel::global(cx);
        let queue = model.read(cx);
        let Some(track) = queue.items().get(index) else {
            return div().into_any_element();
        };
        let count = queue.len() as u32;
        let at = index as u32;
        let view = cx.entity().downgrade();
        let title = SharedString::from(track.title.clone());
        let drop_view = view.clone();
        let zones = ReorderDropZones::new(("queue-drop", index), style::media_row(), index)
            .split(DROP_SPLIT)
            .on_drop::<TrackDrag>(move |drag, at, _, cx| {
                insert_at(at as u32, drag.keys.to_vec(), cx)
            })
            .on_drop::<QueueRowDrag>(move |drag, to, _, cx| {
                move_indices(&drag.indices, to as u32, count, cx);
                drop_view
                    .update(cx, |this, cx| {
                        this.selected.clear();
                        this.anchor = None;
                        cx.notify();
                    })
                    .ok();
            });

        let is_selected = self.selected.contains(&index);
        let drag_indices: Vec<u32> = if is_selected && self.selected.len() > 1 {
            self.selected.iter().map(|&i| i as u32).collect()
        } else {
            vec![at]
        };
        let drag_label = if drag_indices.len() > 1 {
            t_with(
                "selected_tracks_count",
                &[("count", drag_indices.len().into())],
            )
        } else {
            title
        };
        let select_view = view.clone();
        let row = QueueRow::new(
            index,
            track.uid.clone(),
            track.title.clone(),
            track.artist.clone(),
        )
        .cover(
            track.artwork.clone(),
            ConfigModel::global(cx).read(cx).row_images(),
        )
        .cursor(cursor)
        .active(queue.position() == Some(at))
        .played(queue.position().is_some_and(|position| at < position))
        .last(at + 1 >= count)
        .set_size(count as usize)
        .menu(Target::QueueItem {
            index: at,
            key: SharedString::from(track.key.clone()),
        })
        .on_jump(move |_, cx| {
            // A song picked by hand is followed even out of a list scrolled away from the old one.
            view.update(cx, |this, _| {
                this.auto_follow = true;
                this.selected.clear();
                this.anchor = Some(index);
            })
            .ok();
            QueueModel::global(cx).update(cx, |queue, cx| queue.jump(at, cx));
        })
        .on_move_up(move |_, cx| {
            QueueModel::global(cx).update(cx, |queue, cx| {
                queue.move_item(at, at.saturating_sub(1), cx)
            });
        })
        .on_move_down(move |_, cx| {
            QueueModel::global(cx).update(cx, |queue, cx| queue.move_item(at, at + 1, cx));
        })
        .on_remove(move |_, cx| store::actions::queue_remove(at, cx))
        .drag(QueueRowDrag {
            indices: drag_indices,
            label: drag_label,
        })
        .drop_zones(zones);

        div()
            .w_full()
            .rounded(style::thumb_radius())
            .when(is_selected, |el| el.bg(cx.theme().primary.opacity(0.18)))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let mods = event.modifiers;
                if mods.shift {
                    cx.stop_propagation();
                    select_view
                        .update(cx, |this, cx| {
                            let start = this.anchor.unwrap_or(index);
                            let (lo, hi) = if start <= index {
                                (start, index)
                            } else {
                                (index, start)
                            };
                            if !mods.control && !mods.platform {
                                this.selected.clear();
                            }
                            for i in lo..=hi {
                                this.selected.insert(i);
                            }
                            if this.anchor.is_none() {
                                this.anchor = Some(index);
                            }
                            cx.notify();
                        })
                        .ok();
                } else if mods.control || mods.platform {
                    cx.stop_propagation();
                    select_view
                        .update(cx, |this, cx| {
                            if !this.selected.remove(&index) {
                                this.selected.insert(index);
                            }
                            this.anchor = Some(index);
                            cx.notify();
                        })
                        .ok();
                }
            })
            .child(row)
            .into_any_element()
    }

    /// "3/57 • 3:41:02", then everything that can be done to the rest of the queue.
    fn toolbar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let _ = window;
        let model = QueueModel::global(cx);
        let queue = model.read(cx);
        let radio = queue.current().is_some_and(|track| track.is_radio());
        let summary = queue.summary();
        let upcoming = queue.upcoming().len();
        let empty = queue.is_empty();
        let can_mix = SourcesModel::global(cx).read(cx).capabilities().mix_radio;
        let place = match summary.position {
            0 => summary.count.to_string(),
            at => format!("{at}/{}", summary.count),
        };
        let label = SharedString::from(match summary.total_ms {
            Some(total) => format!("{place} • {}", duration(total)),
            None => place,
        });

        let origin = crate::meta::playing_from(cx).filter(|_| !radio);
        let from = origin.is_some();

        v_flex()
            .id("queue-toolbar")
            .w_full()
            .flex_shrink_0()
            .gap_1()
            .px_2()
            .pt_1()
            .pb_2()
            .on_drop::<QueueRowDrag>(cx.listener(|this, drag: &QueueRowDrag, _, cx| {
                this.selected.clear();
                this.anchor = None;
                remove_indices_with_undo(&drag.indices, cx);
                cx.notify();
            }))
            .drag_over::<QueueRowDrag>(|bar, _, _, cx| {
                bar.rounded(style::thumb_radius())
                    .bg(cx.theme().danger.opacity(0.22))
            })
            .when(!radio, |bar| {
                bar.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .children(origin.map(|(name, route)| {
                            div().flex_1().min_w_0().child(
                                PlayingFromLink::new("queue-playing-from", name, route)
                                    .hero(true)
                                    .on_before_navigate(Some(Rc::new(crate::sheet::close_sheet))),
                            )
                        }))
                        .child(
                            Link::new("queue-summary")
                                .label(label)
                                .tone(Tone::Quiet)
                                .tooltip(Some(t("jump_to_current_song")))
                                .on_click(cx.listener(|this, _, _, cx| this.rearm(cx)))
                                .map(|link| match from {
                                    true => link.flex_shrink_0(),
                                    false => link.flex_1().min_w_0(),
                                })
                                .text_size(style::text_11()),
                        ),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        action("queue-shuffle-upcoming", icons::SHUFFLE, t("shuffle"), cx)
                            .tooltip(t("shuffle_upcoming"))
                            .disabled(upcoming < 2)
                            .on_click(cx.listener(|this, _, _, cx| this.shuffle_upcoming(cx))),
                    )
                    .child(
                        action("queue-save", SAVE, t("save"), cx)
                            .tooltip(t("save_queue_as_playlist"))
                            .disabled(empty)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.save_as_playlist(window, cx)
                                }),
                            ),
                    )
                    .child(
                        action("queue-clear-upcoming", CLEAR, t("clear"), cx)
                            .tooltip(t("clear_upcoming"))
                            .disabled(upcoming == 0)
                            .on_click(cx.listener(|this, _, _, cx| this.clear_upcoming(cx))),
                    )
                    .when(can_mix, |bar| {
                        bar.child(
                            div().ml_auto().child(
                                tool("queue-mix", icons::RADIO, cx)
                                    .tooltip(t("mix_from_queue"))
                                    .disabled(empty)
                                    .on_click(|_, _, cx| store::actions::start_queue_mix(cx)),
                            ),
                        )
                    }),
            )
    }
}

impl Render for QueueView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        components::scroll::smooth_list("queue-scroll", &self.scroll, window, cx);
        let count = QueueModel::global(cx).read(cx).len();
        if count == 0 {
            return v_flex()
                .size_full()
                .id("empty-queue")
                .on_drop::<TrackDrag>(|drag, _, cx| insert_at(0, drag.keys.to_vec(), cx))
                .on_drop::<ExternalPaths>(|dropped, _, cx| handle_external_drop(dropped, 0, cx))
                .child(EmptyState::new(t("no_more_songs")).icon(icons::LIST))
                .into_any_element();
        }
        let end = count as u32;
        let lines = self.lines.len();

        v_flex()
            .relative()
            .size_full()
            .child(self.toolbar(window, cx))
            .child(
                self.roving
                    .group(div().id("queue-list-group"), "QueueList")
                    .role(gpui_kit::Role::List)
                    .aria_size_of_set(end as usize)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        this.key(event, window, cx)
                    }))
                    .child(
                        uniform_list(
                            "queue-list",
                            lines,
                            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                                range.map(|slot| this.line(slot, window, cx)).collect()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .size_full()
                        .px_2()
                        .on_scroll_wheel(cx.listener(|this, _, _, cx| {
                            if this.auto_follow {
                                this.auto_follow = false;
                                cx.notify();
                            }
                        }))
                        .on_drop::<TrackDrag>(move |drag, _, cx| {
                            insert_at(end, drag.keys.to_vec(), cx)
                        })
                        .on_drop::<ExternalPaths>(move |dropped, _, cx| {
                            handle_external_drop(dropped, end, cx)
                        }),
                    )
                    .child(components::scroll::bar(
                        "queue-list-scrollbar",
                        &self.scroll,
                    )),
            )
            .when(!self.auto_follow, |panel| {
                panel.child(
                    components::FollowButton::new("queue-jump-to-current")
                        .on_click(cx.listener(|this, _, _, cx| this.rearm(cx))),
                )
            })
            .into_any_element()
    }
}

/// A section heading, drawn at row height so the whole list can stay one `uniform_list`.
fn heading(id: &'static str, heading: SectionHeading) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(style::media_row())
        .w_full()
        .items_end()
        .px_2()
        .pb_2()
        .child(heading.heading(Heading::Caption))
}

fn action(id: &'static str, glyph: &'static str, label: SharedString, cx: &App) -> Button {
    Button::new(id)
        .custom(style::quiet_button(style::slate_500(cx), cx))
        .xsmall()
        .icon(icons::icon(glyph))
        .label(label)
}

fn tool(id: &'static str, glyph: &'static str, cx: &App) -> Button {
    Button::new(id)
        .custom(style::quiet_button(style::slate_500(cx), cx))
        .with_size(TOOL_GLYPH * (4. / 3.))
        .size(style::chrome().tool_button)
        .rounded(style::chrome().tool_button / 2.)
        .icon(icons::icon(glyph))
}

#[cfg(test)]
mod tests {
    use super::move_target;

    #[test]
    fn an_insertion_point_below_the_row_loses_the_row_itself() {
        assert_eq!(move_target(0, 3, 5), Some(2));
        assert_eq!(move_target(4, 1, 5), Some(1));
    }

    #[test]
    fn dropping_a_row_back_where_it_was_moves_nothing() {
        assert_eq!(move_target(2, 2, 5), None);
        assert_eq!(move_target(2, 3, 5), None);
        assert_eq!(move_target(5, 1, 5), None);
    }

    #[test]
    fn external_drop_classifies_playlists_audio_and_ignores_other_files() {
        let classified = super::classify_external_paths(&[
            std::path::PathBuf::from("/music/mix.m3u8"),
            std::path::PathBuf::from("/music/01.flac"),
            std::path::PathBuf::from("/music/notes.txt"),
            std::path::PathBuf::from("/music/old.m3u"),
        ]);
        assert_eq!(classified.playlists.len(), 2);
        assert_eq!(classified.audio_files.len(), 1);
    }
}
