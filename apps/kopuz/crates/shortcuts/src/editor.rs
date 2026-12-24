//! Settings → Interface → Shortcuts: rebind a key, see what it would collide with, put it back.

use components::focus::{Axis, Roving, Step};
use components::format::{t, t_with};
use components::shortcut::{KeyRecorder, Recorded, ShortcutRow};
use components::style;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString, Styled, Subscription,
    Window, div,
};

/// One listed command, flattened out of its group so the arrows walk the whole panel.
struct Row {
    id: &'static str,
    label: SharedString,
    group: &'static str,
}

/// A keystroke that another command already holds, shown under the row that tried to take it.
struct Refused {
    index: usize,
    written: String,
    held: &'static str,
    said: SharedString,
}

pub(crate) struct Shortcuts {
    rows: Vec<Row>,
    /// Indices into `rows` that pass the settings search, in order; the arrows walk only these.
    shown: Vec<usize>,
    roving: Roving,
    /// Tracked by the row under the cursor, so focus on its Clear still counts as being on that row.
    cursor_line: FocusHandle,
    recording: Option<usize>,
    refused: Option<Refused>,
    recorder: Entity<KeyRecorder>,
    _recorded: Subscription,
}

impl Shortcuts {
    pub(crate) fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut rows = Vec::new();
        for (title, entries) in crate::groups(cx) {
            for entry in entries {
                rows.push(Row {
                    id: entry.id,
                    label: entry.label,
                    group: title,
                });
            }
        }
        let mut roving = Roving::new(Axis::Column, cx);
        roving.set_len(rows.len());
        let recorder = cx.new(|_| KeyRecorder::new());
        let recorded = cx.subscribe(&recorder, |this, _, event: &Recorded, cx| match event {
            Recorded::Pressed(keystroke) => this.pressed(commands::written(keystroke), cx),
            Recorded::Cancelled => this.stop(cx),
        });
        Self {
            shown: (0..rows.len()).collect(),
            rows,
            roving,
            cursor_line: cx.focus_handle(),
            recording: None,
            refused: None,
            recorder,
            _recorded: recorded,
        }
    }

    /// Take the next keystroke for `index`.
    fn record(&mut self, index: usize, cx: &mut Context<Self>) {
        self.recording = Some(index);
        self.refused = None;
        self.recorder.update(cx, |recorder, cx| recorder.start(cx));
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        self.recorder.update(cx, |recorder, cx| recorder.stop(cx));
        cx.notify();
    }

    /// What a recorded keystroke does: a collision is refused, anything else binds.
    fn pressed(&mut self, written: String, cx: &mut Context<Self>) {
        let Some(index) = self.recording else {
            return;
        };
        let Some(id) = self.rows.get(index).map(|row| row.id) else {
            self.stop(cx);
            return;
        };
        if let Some(held) = commands::conflict(id, &written, cx) {
            let label = held.label(&store::Target::None, cx);
            let said = t_with(
                "shortcuts_conflict",
                &[
                    (
                        "key",
                        components::keycap::written(&written).to_string().into(),
                    ),
                    ("command", label.to_string().into()),
                ],
            );
            self.refused = Some(Refused {
                index,
                written,
                held: held.id,
                said,
            });
            self.stop(cx);
            return;
        }
        commands::rebind(id, Some(written), cx);
        self.stop(cx);
    }

    /// Take the key from the command that holds it and give it to the refused row.
    fn reassign(&mut self, cx: &mut Context<Self>) {
        let Some(refused) = self.refused.take() else {
            return;
        };
        if let Some(id) = self.rows.get(refused.index).map(|row| row.id) {
            commands::unbind(refused.held, cx);
            commands::rebind(id, Some(refused.written), cx);
        }
        cx.notify();
    }

    fn clear(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(cx);
        if let Some(id) = self.rows.get(index).map(|row| row.id) {
            commands::unbind(id, cx);
        }
        self.refused = None;
        // The button goes with the binding, so the list takes focus back rather than losing it.
        self.roving.focus_handle().focus(window, cx);
        cx.notify();
    }

    fn reset(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.rows.get(index).map(|row| row.id) {
            commands::rebind(id, None, cx);
        }
        self.refused = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            return;
        }
        match self.roving.walk(event) {
            Step::Moved(_) => cx.notify(),
            Step::Activate(at) => {
                if let Some(&index) = self.shown.get(at) {
                    self.record(index, cx);
                }
            }
            Step::Ignored => cx.propagate(),
        }
    }

    fn row(
        &self,
        position: usize,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let row = self.rows.get(index)?;
        let keystroke = commands::keystroke_for(row.id, cx);
        let ringed = self.roving.is_active(position, window);
        let at_cursor = position == self.roving.cursor();
        // Clear sits beside the row the arrows are on, so the list stays as plain as it was.
        let within = at_cursor
            && (self.roving.is_focused(window) || self.cursor_line.contains_focused(window, cx));
        let clearable = within && keystroke.is_some();
        let shortcut = ShortcutRow::new(row.id, row.label.clone())
            .keystroke(keystroke)
            .recording(self.recording == Some(index))
            .changed(store::layout(cx).shortcuts.contains_key(row.id))
            .ringed(ringed)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.roving.set_cursor(position);
                match this.recording == Some(index) {
                    true => this.stop(cx),
                    false => this.record(index, cx),
                }
            }))
            .on_reset(cx.listener(move |this, _, _, cx| this.reset(index, cx)));
        Some(
            h_flex()
                .w_full()
                .gap_1()
                .items_center()
                .when(at_cursor, |line| line.track_focus(&self.cursor_line))
                .child(div().flex_1().min_w_0().child(shortcut))
                .when(clearable, |line| {
                    line.child(
                        Button::new(("shortcut-clear", index))
                            .ghost()
                            .xsmall()
                            .label(t("clear"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.clear(index, window, cx)
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    /// The refusal for `index`, with the way to take the key anyway.
    fn conflict(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let refused = self
            .refused
            .as_ref()
            .filter(|refused| refused.index == index)?;
        Some(
            h_flex()
                .w_full()
                .px_3()
                .gap_2()
                .items_center()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(div().flex_1().min_w_0().child(refused.said.clone()))
                .child(
                    Button::new("shortcut-reassign")
                        .ghost()
                        .xsmall()
                        .label(t("shortcuts_reassign"))
                        .on_click(cx.listener(|this, _, _, cx| this.reassign(cx))),
                )
                .into_any_element(),
        )
    }
}

impl Render for Shortcuts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = crate::title();
        self.shown = (0..self.rows.len())
            .filter(|&index| {
                components::settings::finds(&[self.rows[index].label.clone(), title.clone()], cx)
            })
            .collect();
        self.roving.set_len(self.shown.len());
        let mut blocks: Vec<AnyElement> = Vec::new();
        let mut last_group = None;
        for (position, &index) in self.shown.iter().enumerate() {
            let Some(rendered) = self.row(position, index, window, cx) else {
                continue;
            };
            let title = self.rows[index].group;
            if last_group.replace(title) != Some(title) {
                blocks.push(
                    div()
                        .w_full()
                        .pt_2()
                        .px_3()
                        .text_xs()
                        .font_semibold()
                        .text_color(style::white(style::TEXT_MUTED, cx))
                        .child(t(title))
                        .into_any_element(),
                );
            }
            blocks.push(rendered);
            blocks.extend(self.conflict(index, cx));
        }
        let list = self
            .roving
            .group(v_flex().id("shortcut-list"), "ShortcutList")
            .w_full()
            .gap_0p5()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.key(event, cx)))
            .children(blocks);
        if self.shown.is_empty() {
            return components::settings::section(title);
        }
        components::settings::section(title)
            .child(
                div()
                    .w_full()
                    .px_3()
                    .pb_1()
                    .text_xs()
                    .text_color(style::white(style::TEXT_SUBTLE, cx))
                    .child(t("shortcuts_editor_hint")),
            )
            .child(list)
    }
}
