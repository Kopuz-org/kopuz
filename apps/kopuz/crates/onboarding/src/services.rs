//! The services Kopuz can tell what you play, as the daemon lists them: Discord, scrobblers and the like.

use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement as _, Styled};

use crate::FirstRun;

impl FirstRun {
    pub(crate) fn services_step(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.integrations.update(cx, |integrations, _| {
            integrations.set_heading("settings_group_services");
            integrations.set_collapsed(true);
        });
        v_flex()
            .w_full()
            .child(self.integrations.clone())
            .into_any_element()
    }
}
