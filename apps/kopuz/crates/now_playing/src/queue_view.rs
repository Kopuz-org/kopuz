//! The queue: what has been played, what is playing, and what is next, in one list.

use std::rc::Rc;

use components::format::{duration, t, t_with};
use components::{
    Axis, EmptyState, Heading, IconButton, Link, PlayingFromLink, QueueRow, ReorderDropZones,
    Roving, SectionHeading, Step, Tone, TrackDrag, dialogs, focus, icons, style,
};
use config::{PlaybackEdit, SettingsEdit};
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

use crate::queue_drop::queue_files;
use crate::queue_selection::{Selection, Uids, follow};

gpui_kit::actions!(kopuz, [ClearQueueSelection]);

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
    rows: Vec<u32>,
    /// The queue those rows were counted in, which can change before the drop.
    uids: Uids,
    label: SharedString,
}

impl QueueRowDrag {
    /// Where the rows held are by now.
    fn rows_now(&self, cx: &App) -> Vec<u32> {
        let now: Vec<String> = queue_uids(cx).map(String::from).collect();
        let held = self.rows.iter().map(|&row| row as usize);
        follow(&self.uids, held, &now)
            .map(|row| row as u32)
            .collect()
    }
}

fn queue_uids(cx: &App) -> impl Iterator<Item = &str> + Clone {
    let queue = QueueModel::global(cx).read(cx);
    queue.items().iter().map(|track| track.uid.as_str())
}

impl Render for QueueRowDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        components::DragChip::new(self.label.clone())
    }
}

fn insert_at(at: u32, keys: Vec<String>, cx: &mut App) {
    QueueModel::global(cx).update(cx, move |queue, cx| queue.insert(at, keys, cx));
}

/// The queue, with its history folded away and its upcoming rows under your hand.
pub struct QueueView {
    scroll: UniformListScrollHandle,
    lines: Vec<Line>,
    style: QueueStyle,
    auto_follow: bool,
    history_open: bool,
    followed: Option<u32>,
    /// The rows picked with `Ctrl` or `Shift` held.
    selection: Selection,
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
            selection: Selection::default(),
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
        self.selection.sync(queue_uids(cx));
        let first = self.lines.iter().find_map(|line| match line {
            Line::Track(index) => Some(*index),
            _ => None,
        });
        self.selection.fold(first.unwrap_or_default());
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
        if matches!(keystroke.key.as_str(), "delete" | "backspace") {
            if !self.selection.is_empty() {
                let rows = self.selection.rows();
                self.selection.clear();
                store::actions::queue_remove_rows(&rows, cx);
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
            .on_drop::<ExternalPaths>(move |dropped, at, _, cx| queue_files(dropped, at as u32, cx))
            .on_drop::<QueueRowDrag>(move |drag, to, _, cx| {
                let rows = drag.rows_now(cx);
                QueueModel::global(cx)
                    .update(cx, |queue, cx| queue.move_rows(&rows, to as u32, cx));
                drop_view
                    .update(cx, |this, cx| {
                        this.selection.clear();
                        cx.notify();
                    })
                    .ok();
            });

        let is_selected = self.selection.contains(index);
        let drag_rows = match is_selected {
            true => self.selection.rows(),
            false => vec![at],
        };
        let menu_rows = drag_rows
            .iter()
            .filter_map(|&row| Some((row, queue.items().get(row as usize)?.key.clone().into())))
            .collect();
        let drag_label = if drag_rows.len() > 1 {
            t_with("track_count", &[("count", drag_rows.len().into())])
        } else {
            title
        };
        let remove_rows = drag_rows.clone();
        let select_view = view.clone();
        let row = QueueRow::new(index, track.title.clone(), track.artist.clone())
            .cover(
                track.artwork.clone(),
                ConfigModel::global(cx).read(cx).row_images(),
            )
            .cursor(cursor)
            .active(queue.position() == Some(at))
            .selected(is_selected)
            .played(queue.position().is_some_and(|position| at < position))
            .last(at + 1 >= count)
            .set_size(count as usize)
            .menu(Target::QueueItems(menu_rows))
            .on_jump(move |_, cx| {
                view.update(cx, |this, _| {
                    this.auto_follow = true;
                    this.selection.restart(index);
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
            .on_remove(move |_, cx| store::actions::queue_remove_rows(&remove_rows, cx))
            .drag(QueueRowDrag {
                rows: drag_rows,
                uids: self.selection.uids().clone(),
                label: drag_label,
            })
            .drop_zones(zones);

        div()
            .w_full()
            .rounded(style::thumb_radius())
            .when(is_selected, |el| el.bg(cx.theme().primary.opacity(0.18)))
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let mods = event.modifiers;
                let toggles = mods.control || mods.platform;
                if !mods.shift && !toggles {
                    return;
                }
                cx.stop_propagation();
                select_view
                    .update(cx, |this, cx| {
                        match mods.shift {
                            true => this.selection.extend(index, toggles),
                            false => this.selection.toggle(index),
                        }
                        if let Some(slot) = this.slot_of(index) {
                            this.roving.set_cursor(slot);
                        }
                        this.roving.focus_handle().clone().focus(window, cx);
                        cx.notify();
                    })
                    .ok();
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
        let (autoplay, autoplay_locked) = {
            let config = ConfigModel::global(cx).read(cx);
            (
                config.config().playback.autoplay_radio,
                config.is_locked("autoplay_radio"),
            )
        };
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
                this.selection.clear();
                store::actions::queue_remove_rows(&drag.rows_now(cx), cx);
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
                    .child(
                        h_flex()
                            .ml_auto()
                            .items_center()
                            .gap_1()
                            .child(
                                IconButton::new("queue-autoplay", icons::INFINITY)
                                    .size(style::chrome().tool_button)
                                    .glyph(TOOL_GLYPH)
                                    .toggled(autoplay)
                                    .disabled(autoplay_locked)
                                    .tooltip(t("autoplay_radio"))
                                    .on_click(move |_, _, cx| {
                                        ConfigModel::edit(
                                            cx,
                                            SettingsEdit::Playback(PlaybackEdit::AutoplayRadio(
                                                !autoplay,
                                            )),
                                        );
                                    }),
                            )
                            .when(can_mix, |bar| {
                                bar.child(
                                    tool("queue-mix", icons::RADIO, cx)
                                        .tooltip(t("mix_from_queue"))
                                        .disabled(empty)
                                        .on_click(|_, _, cx| store::actions::start_queue_mix(cx)),
                                )
                            }),
                    ),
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
                .on_drop::<ExternalPaths>(|dropped, _, cx| queue_files(dropped, 0, cx))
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
                    .on_action(cx.listener(|this, _: &ClearQueueSelection, _, cx| {
                        if this.selection.is_empty() {
                            cx.propagate();
                            return;
                        }
                        this.selection.clear();
                        cx.notify();
                    }))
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
                            queue_files(dropped, end, cx)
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
    use std::time::Duration;

    use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

    use super::*;

    /// The queue `keys`, with the rows `picked` clicked while `Ctrl` is held.
    fn picked<'a>(
        keys: &str,
        picked: &[usize],
        cx: &'a mut TestAppContext,
    ) -> (Entity<QueueView>, &'a mut VisualTestContext) {
        crate::playhead_tests::boot(cx);
        let (view, cx) = cx.add_window_view(QueueView::new);
        let keys = keys.chars().map(String::from).collect();
        cx.update(|_, cx| insert_at(0, keys, cx));
        cx.run_until_parked();
        let list = view.read_with(cx, |view, _| view.scroll.0.borrow().base_handle.bounds());
        for &row in picked {
            let middle = style::media_row() * (row as f32 + 0.5);
            let at = point(list.left() + px(60.), list.top() + middle);
            cx.simulate_click(at, Modifiers::control());
        }
        (view, cx)
    }

    fn rows(view: &Entity<QueueView>, cx: &VisualTestContext) -> Vec<u32> {
        view.read_with(cx, |view, _| view.selection.rows())
    }

    #[gpui_kit::test]
    fn delete_takes_out_the_rows_picked_with_the_pointer(cx: &mut TestAppContext) {
        let (view, cx) = picked("abcd", &[1, 3], cx);
        assert_eq!(rows(&view, cx), [1, 3]);
        cx.simulate_keystrokes("delete");
        let left: String = cx.update(|_, cx| queue_uids(cx).collect());
        assert_eq!(left, "ac");
        assert!(rows(&view, cx).is_empty());
    }

    #[gpui_kit::test]
    fn the_cross_on_a_picked_row_takes_out_every_picked_row(cx: &mut TestAppContext) {
        let (view, cx) = picked("abcd", &[1, 3], cx);
        let list = view.read_with(cx, |view, _| view.scroll.0.borrow().base_handle.bounds());
        let cross = point(
            list.right() - px(16.),
            list.top() + style::media_row() * 1.5,
        );
        cx.simulate_mouse_move(cross, None, Modifiers::none());
        cx.simulate_click(cross, Modifiers::none());
        let left: String = cx.update(|_, cx| queue_uids(cx).collect());
        assert_eq!(left, "ac");
    }

    #[gpui_kit::test]
    fn a_queue_holding_the_playing_track_twice_comes_to_rest(cx: &mut TestAppContext) {
        let (_, cx) = picked("aba", &[], cx);
        cx.update(|_, cx| {
            let queue = QueueModel::global(cx);
            queue.update(cx, |queue, cx| queue.jump(0, cx));
        });
        for _ in 0..40 {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0);
    }

    #[gpui_kit::test]
    fn the_clear_action_reaches_the_list_after_a_pick(cx: &mut TestAppContext) {
        let (view, cx) = picked("abcd", &[1, 3], cx);
        cx.dispatch_action(ClearQueueSelection);
        assert!(rows(&view, cx).is_empty());
    }

    #[gpui_kit::test]
    fn rows_folded_into_the_history_are_no_longer_picked(cx: &mut TestAppContext) {
        let (view, cx) = picked("abcd", &[1, 3], cx);
        cx.update(|_, cx| {
            let queue = QueueModel::global(cx);
            queue.update(cx, |queue, cx| queue.jump(2, cx));
        });
        cx.run_until_parked();
        assert_eq!(rows(&view, cx), [3]);
    }
}
