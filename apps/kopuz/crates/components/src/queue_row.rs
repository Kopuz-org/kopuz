//! One row of the play queue: its number, cover and title, with the reorder buttons a hover brings out.

use std::rc::Rc;

use api::ArtworkRef;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, RenderOnce,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
    linear_color_stop, linear_gradient, px,
};
use store::{Pictured, Target};

use crate::cards::spoken_name;
use crate::drag::carry;
use crate::format::t;
use crate::menus::{Picture, WithContextMenu as _};
use crate::reorder::ReorderDropZones;
use crate::{focus, icons, lead, menus, motion, phone, style, track_row};

const LEAD_WIDTH: Pixels = px(16.);
const REORDER_GLYPH: Pixels = px(14.);
const ROW_SUBTITLE: f32 = 0.65;
const ROW_GROUP: &str = "queue-row";

type Press = Rc<dyn Fn(&mut Window, &mut App)>;
type Wire = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

/// A queue row: playing or played or still to come, jumpable, draggable, and reorderable by button.
#[derive(IntoElement)]
pub struct QueueRow {
    index: usize,
    title: SharedString,
    artist: SharedString,
    artwork: Option<ArtworkRef>,
    covers: bool,
    active: bool,
    selected: bool,
    played: bool,
    last: bool,
    set_size: Option<usize>,
    target: Option<Target>,
    jump: Option<Press>,
    up: Option<Press>,
    down: Option<Press>,
    remove: Option<Press>,
    drag: Option<Wire>,
    zones: Option<ReorderDropZones>,
    cursor: bool,
}

impl QueueRow {
    /// The row at play-order `index`, which keys its colours: one track can be queued twice.
    pub fn new(
        index: usize,
        title: impl Into<SharedString>,
        artist: impl Into<SharedString>,
    ) -> Self {
        Self {
            index,
            title: title.into(),
            artist: artist.into(),
            artwork: None,
            covers: false,
            active: false,
            selected: false,
            played: false,
            last: false,
            set_size: None,
            target: None,
            jump: None,
            up: None,
            down: None,
            remove: None,
            drag: None,
            zones: None,
            cursor: false,
        }
    }

    /// The keyboard is on this row: it wears the ring and shows its buttons.
    pub fn cursor(mut self, cursor: bool) -> Self {
        self.cursor = cursor;
        self
    }

    /// The cover, drawn when the preference asks for row images.
    pub fn cover(mut self, artwork: Option<ArtworkRef>, shown: bool) -> Self {
        self.artwork = artwork;
        self.covers = shown;
        self
    }

    /// The track playing now.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Picked, to be moved or removed with the others picked.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Already played, so dimmed.
    pub fn played(mut self, played: bool) -> Self {
        self.played = played;
        self
    }

    /// The last row, which cannot move down.
    pub fn last(mut self, last: bool) -> Self {
        self.last = last;
        self
    }

    pub fn set_size(mut self, size: usize) -> Self {
        self.set_size = Some(size);
        self
    }

    /// What the row's right-click menu is built for.
    pub fn menu(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    pub fn on_jump(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.jump = Some(Rc::new(press));
        self
    }

    pub fn on_move_up(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.up = Some(Rc::new(press));
        self
    }

    pub fn on_move_down(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.down = Some(Rc::new(press));
        self
    }

    pub fn on_remove(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.remove = Some(Rc::new(press));
        self
    }

    /// Carry `payload` when the row is dragged, for the drop strips of another row to take.
    pub fn drag<D: Clone + Render + 'static>(mut self, payload: D) -> Self {
        self.drag = Some(Box::new(move |row| {
            row.on_drag(payload, |drag, grabbed, _, cx| {
                cx.stop_propagation();
                carry(drag, grabbed, cx)
            })
        }));
        self
    }

    pub fn drop_zones(mut self, zones: ReorderDropZones) -> Self {
        self.zones = Some(zones);
        self
    }

    /// The bare row, named and placed in its queue for assistive technology.
    pub(crate) fn spoken(&self) -> Stateful<Div> {
        div()
            .id(("queue-row", self.index))
            .role(gpui_kit::Role::ListItem)
            .aria_label(spoken_name(&self.title, &self.artist))
            .aria_selected(self.selected)
            .when(self.active, |row| row.aria_description(t("now_playing")))
            .aria_position_in_set(self.index + 1)
            .when_some(self.set_size, |row, size| row.aria_size_of_set(size))
    }
}

fn reorder_button(
    id: (&'static str, usize),
    glyph: &'static str,
    name: SharedString,
    cx: &App,
) -> Button {
    Button::new(id)
        .custom(style::quiet_button(style::slate_500(cx), cx))
        .with_size(REORDER_GLYPH * (4. / 3.))
        .size(style::chrome().tool_button)
        .tab_stop(false)
        .icon(icons::icon(glyph))
        .tooltip(name.clone())
        .accessibility_label(name)
}

fn stopped(
    press: Option<Press>,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        cx.stop_propagation();
        if let Some(press) = &press {
            press(window, cx);
        }
    }
}

impl RenderOnce for QueueRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let index = self.index;
        let active = self.active;
        let raised = style::white(style::RAISED, cx);
        let accent = motion::accent(theme::Surface::Sheet, cx.theme().primary, window, cx);
        let readable = theme::readable_on(accent, cx.theme().background);
        let wash_target = if active {
            accent.opacity(style::PLAYING)
        } else {
            cx.theme().transparent
        };
        let lit_target = if active {
            readable
        } else if self.played {
            style::white(style::TEXT_MUTED, cx)
        } else {
            cx.theme().foreground
        };
        let lead_target = if active {
            readable
        } else {
            style::white(style::TEXT_SECONDARY, cx)
        };
        let wash = motion::color(
            motion::row_id("queue-row-wash", index),
            wash_target,
            window,
            cx,
        );
        let lit = motion::color(
            motion::row_id("queue-row-title", index),
            lit_target,
            window,
            cx,
        );
        let lead = motion::color(
            motion::row_id("queue-row-lead", index),
            lead_target,
            window,
            cx,
        );
        let row = self.spoken();
        let jump = self.jump;
        let cursor = self.cursor;
        let compact = phone::is_compact(cx);

        let row = row
            .group(ROW_GROUP)
            .relative()
            .h(style::media_row())
            .when(compact, |row| row.min_h(phone::TOUCH_TARGET))
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .rounded(style::radius_lg())
            .bg(wash)
            .hover(move |row| row.bg(raised))
            .on_click(move |event, window, cx| {
                let mods = event.modifiers();
                if mods.shift || mods.control || mods.platform {
                    return;
                }
                if let Some(jump) = &jump {
                    jump(window, cx);
                }
            });
        let row = match self.drag {
            Some(drag) => drag(row),
            None => row,
        };

        let picture = Picture::new(
            self.artwork.as_ref().filter(|_| self.covers),
            Pictured::Track {
                artist: self.artist.clone(),
                title: self.title.clone(),
            },
        );
        let spot = picture.as_ref().map(Picture::spot);
        let body = row
            .child(
                div()
                    .relative()
                    .w(LEAD_WIDTH)
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .items_end()
                    .text_xs()
                    .text_color(lead)
                    .children(lead::lead(
                        ROW_GROUP,
                        active,
                        Some((index + 1).to_string().into()),
                        lead,
                    )),
            )
            .when(self.covers, |row| {
                row.child(track_row::thumb(
                    self.artwork.as_ref(),
                    spot,
                    None,
                    window,
                    cx,
                ))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap_0p5()
                    .child(track_row::title(("queue-title", index), self.title, lit))
                    .child(
                        div()
                            .truncate()
                            .map(|line| match compact {
                                true => line.text_size(phone::BODY),
                                false => line.text_xs(),
                            })
                            .text_color(style::white(ROW_SUBTITLE, cx))
                            .child(self.artist),
                    ),
            )
            .when(compact, |row| {
                row.child(
                    Button::new(("queue-remove", index))
                        .custom(style::quiet_button(style::slate_500(cx), cx))
                        .size(phone::TOUCH_TARGET)
                        .flex_shrink_0()
                        .icon(icons::icon(icons::CLOSE))
                        .accessibility_label(t("remove"))
                        .on_click(stopped(self.remove.clone())),
                )
            })
            .when(!compact, |row| {
                let surface = cx.theme().background;
                row.child(
                    h_flex()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .items_center()
                        .when(!cursor, |overlay| {
                            overlay
                                .invisible()
                                .group_hover(ROW_GROUP, |overlay| overlay.visible())
                        })
                        .child(div().w(px(24.)).h_full().bg(linear_gradient(
                            90.,
                            linear_color_stop(surface.opacity(0.), 0.),
                            linear_color_stop(surface.opacity(0.92), 1.),
                        )))
                        .child(
                            h_flex()
                                .h_full()
                                .items_center()
                                .pr_1()
                                .rounded_r(style::radius_lg())
                                .bg(surface.opacity(0.92))
                                .child(
                                    reorder_button(
                                        ("queue-up", index),
                                        icons::CHEVRON_UP,
                                        t("move_up"),
                                        cx,
                                    )
                                    .disabled(index == 0)
                                    .on_click(stopped(self.up)),
                                )
                                .child(
                                    reorder_button(
                                        ("queue-down", index),
                                        icons::CHEVRON_DOWN,
                                        t("move_down"),
                                        cx,
                                    )
                                    .disabled(self.last)
                                    .on_click(stopped(self.down)),
                                )
                                .child(
                                    reorder_button(
                                        ("queue-remove", index),
                                        icons::CLOSE,
                                        t("remove"),
                                        cx,
                                    )
                                    .on_click(stopped(self.remove)),
                                ),
                        ),
                )
            })
            .when(cursor, |row| row.child(focus::ring(style::radius_lg(), cx)))
            .children(self.zones);

        body.with_context_menu(menus::pictured(self.target.map(menus::menu_for), picture))
    }
}
