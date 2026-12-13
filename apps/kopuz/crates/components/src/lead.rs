//! A row's lead: its number, which steps aside for a play glyph while the row is under the pointer.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};

use crate::format::t;
use crate::icons;

/// The lead's glyph, playing or play.
pub const GLYPH: Pixels = px(12.);

/// What a lead's play glyph does when clicked.
pub type OnPlay = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a lead cell holds: the playing glyph, else its number; the cell has to be `relative`.
pub fn lead(
    group: &'static str,
    playing: bool,
    number: Option<SharedString>,
    ink: Hsla,
) -> Vec<AnyElement> {
    match (playing, number) {
        (true, _) => vec![
            icons::icon(icons::VOLUME)
                .size(GLYPH)
                .text_color(ink)
                .into_any_element(),
        ],
        (false, Some(number)) => number_or_play(group, number, ink).into(),
        (false, None) => Vec::new(),
    }
}

/// `lead` whose hover glyph is a button: a click plays the row and stops there, so the row only selects.
pub fn lead_or_play(
    id: impl Into<ElementId>,
    group: &'static str,
    playing: bool,
    number: Option<SharedString>,
    ink: Hsla,
    play: Option<OnPlay>,
) -> Vec<AnyElement> {
    if playing {
        return lead(group, true, number, ink);
    }
    if number.is_none() && play.is_none() {
        return Vec::new();
    }
    let glyph = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .invisible()
        .group_hover(group, |play| play.visible())
        .child(icons::icon(icons::PLAY).size(GLYPH).text_color(ink));
    let glyph = match play {
        Some(play) => glyph
            .id(id)
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(t("play"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                play(window, cx)
            })
            .into_any_element(),
        None => glyph.into_any_element(),
    };
    let mut parts = Vec::with_capacity(2);
    if let Some(number) = number {
        parts.push(
            div()
                .text_xs()
                .text_color(ink)
                .group_hover(group, |number| number.invisible())
                .child(number)
                .into_any_element(),
        );
    }
    parts.push(glyph);
    parts
}

/// The number and the glyph that replaces it on hover.
fn number_or_play(group: &'static str, number: SharedString, color: Hsla) -> [AnyElement; 2] {
    [
        div()
            .text_xs()
            .text_color(color)
            .group_hover(group, |number| number.invisible())
            .child(number)
            .into_any_element(),
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .invisible()
            .group_hover(group, |play| play.visible())
            .child(icons::icon(icons::PLAY).size(GLYPH).text_color(color))
            .into_any_element(),
    ]
}
