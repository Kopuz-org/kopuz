//! The loading spinner, under the frame cap and the battery saver that gpui-component's own knows nothing of.

use std::time::Duration;

use gpui_kit::component::{Icon, IconName, Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, App, Hsla, IntoElement, RenderOnce, Styled as _, Transformation, Window,
    ease_in_out, percentage,
};

use crate::motion::MotionExt as _;

const TURN: Duration = Duration::from_millis(800);

#[derive(IntoElement, Default)]
pub struct Spinner {
    size: Size,
    color: Option<Hsla>,
}

impl Spinner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl Sizable for Spinner {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Icon::new(IconName::Loader)
            .with_size(self.size)
            .when_some(self.color, |icon, color| icon.text_color(color))
            .with_motion(
                "spinner",
                Animation::new(TURN).repeat().with_easing(ease_in_out),
                |icon, delta| icon.transform(Transformation::rotate(percentage(delta))),
            )
    }
}
