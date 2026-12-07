//! The ✕ on a banner or card: a named, keyboard-reachable target rather than a bare glyph.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, IntoElement, RenderOnce, SharedString, Window, px};

use crate::format::t;
use crate::icon_button::{IconButton, IconTone};
use crate::icons;

type OnDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// A 24 px close button with a ring, Enter and Space, and the name "Close".
#[derive(IntoElement)]
pub struct DismissButton {
    id: SharedString,
    on_dismiss: Option<OnDismiss>,
}

impl DismissButton {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            on_dismiss: None,
        }
    }

    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for DismissButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let touch = crate::phone::is_touch(cx);
        IconButton::new(self.id, icons::CLOSE)
            .size(if touch {
                crate::phone::TOUCH_TARGET
            } else {
                px(24.)
            })
            .glyph(if touch { px(18.) } else { px(14.) })
            .tone(IconTone::Quiet)
            .tooltip(t("close"))
            .stop_propagation(true)
            .when_some(self.on_dismiss, |button, dismiss| {
                button.on_click(move |_, window, cx| dismiss(window, cx))
            })
    }
}
