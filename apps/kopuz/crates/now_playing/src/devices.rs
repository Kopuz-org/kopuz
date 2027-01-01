//! Where the active source can play, when it plays somewhere other than this app.

use api::ExternalDevice;
use components::dialogs::{DialogSize, FormDialog, FormFooter};
use components::format::{t, t_with};
use components::{DeviceRow, FieldProblem, Loading, icons};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputContentType, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement as _, Render,
    SharedString, Styled, WeakEntity, Window, div, px,
};
use store::{Chrome, Link, Notices, PlayerModel, SourcesModel};

use crate::NowPlaying;
use crate::bar::utility;

const PANEL_WIDTH: gpui_kit::Pixels = px(280.);

/// The source whose devices the list asks for; the daemon adds the hub's and its own targets to any.
pub(crate) fn device_source(cx: &App) -> String {
    SourcesModel::global(cx)
        .read(cx)
        .active()
        .map(|source| source.id.clone())
        .unwrap_or_default()
}

impl NowPlaying {
    pub(crate) fn devices_button(
        &self,
        accent: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let elsewhere = PlayerModel::global(cx)
            .read(cx)
            .external()
            .is_some_and(|external| external.device.is_some());
        let devices = self.devices.clone();
        let failure = self.devices_error.clone();
        let loading = self.devices_loading;
        let selecting = self.selecting.clone();
        let owner = cx.entity().downgrade();
        let open = self.devices_open;
        let changed = cx.listener(|this, open: &bool, _, cx| this.set_devices_open(*open, cx));
        let mut button = utility("devices", icons::SPEAKER, self.scale(cx));
        if theme::mobile::is_compact(cx) {
            button = button.size(theme::mobile::TOUCH_TARGET).glyph(px(20.));
        }

        // The popover wants a `Selectable` trigger, so the button is handed to it inside its frame.
        button
            .toggled(elsewhere)
            .accent(accent)
            .tooltip(t("external_play_on"))
            .host(move |button| {
                Popover::new("external-devices")
                    .anchor(Anchor::BottomRight)
                    .open(open)
                    .on_open_change(changed)
                    .trigger(button)
                    .content(move |_, _, cx| {
                        device_list(
                            devices.clone(),
                            failure.clone(),
                            loading,
                            selecting.clone(),
                            owner.clone(),
                            cx,
                        )
                    })
                    .into_any_element()
            })
    }

    fn set_devices_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.devices_open = open;
        if open {
            // The devices popover and the docked panel both want the right edge, so only one holds it.
            Chrome::global(cx).update(cx, |chrome, cx| chrome.set_panel(None, cx));
            self.refresh_devices(cx);
        }
        cx.notify();
    }

    /// A source switch invalidates the list, which holds that source's own devices.
    pub(crate) fn forget_devices(&mut self, cx: &mut Context<Self>) {
        if self.devices_open || self.outputs_open {
            self.refresh_devices(cx);
        } else {
            self.devices.clear();
            self.devices_error = None;
            self.selecting = None;
        }
    }

    pub(crate) fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let source = device_source(cx);
        self.devices_loading = true;
        cx.notify();
        let call =
            Link::global(cx).call(move |api| async move { api.external_devices(source).await });
        self._devices_fetch = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.devices_loading = false;
                this.selecting = None;
                match result {
                    Ok(devices) => {
                        this.devices = devices;
                        this.devices_error = None;
                    }
                    Err(error) => {
                        this.devices.clear();
                        this.devices_error = Some(store::human(&error));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(crate) fn select_device(&mut self, device_id: Option<String>, cx: &mut Context<Self>) {
        let source = device_source(cx);
        self.selecting = Some(device_id.clone());
        cx.notify();
        let call = Link::global(cx)
            .call(move |api| async move { api.select_external_device(source, device_id).await });
        cx.spawn(async move |this, cx| {
            if let Err(error) = call.await {
                cx.update(|cx| Notices::failed(&error, cx));
            }
            this.update(cx, |this, cx| this.refresh_devices(cx)).ok();
        })
        .detach();
    }
}

pub(crate) fn device_list(
    devices: Vec<ExternalDevice>,
    failure: Option<SharedString>,
    loading: bool,
    selecting: Option<Option<String>>,
    owner: WeakEntity<NowPlaying>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let chosen = selecting.unwrap_or_else(|| {
        devices
            .iter()
            .find(|device| device.active)
            .map(|device| device.id.clone())
    });
    let retry = owner.clone();
    let pick = |target: Option<ExternalDevice>| {
        let owner = owner.clone();
        move |window: &mut Window, cx: &mut App| {
            if let Some(device) = target.as_ref().filter(|device| device.pairing) {
                owner
                    .update(cx, |this, cx| {
                        this.outputs_open = false;
                        this.devices_open = false;
                        cx.notify();
                    })
                    .ok();
                PairPrompt::open(device, owner.clone(), window, cx);
            } else {
                owner
                    .update(cx, |this, cx| {
                        this.select_device(target.as_ref().map(|device| device.id.clone()), cx);
                    })
                    .ok();
            }
        }
    };
    let rows: Vec<_> = devices
        .iter()
        .map(|device| {
            DeviceRow::new(device.id.clone(), device.name.clone())
                .glyph(
                    device
                        .output
                        .map_or(icons::SPEAKER, crate::output::output_glyph),
                )
                .subtitle(if device.pairing {
                    Some(t("output_pair_required"))
                } else {
                    (!device.kind.is_empty()).then(|| device.kind.clone().into())
                })
                .chosen(chosen.as_deref() == Some(device.id.as_str()))
                .on_select(pick(Some(device.clone())))
        })
        .collect();

    v_flex()
        .w(PANEL_WIDTH)
        .gap_0p5()
        .child(
            div()
                .px_2()
                .pb_1()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(t("external_play_on")),
        )
        .child(
            DeviceRow::new("external-this-app", t("external_this_app"))
                .glyph(icons::MUSIC)
                .chosen(chosen.is_none())
                .on_select(pick(None)),
        )
        .children(rows)
        .when(loading, |list| list.child(Loading::new().compact()))
        .children(failure.map(|reason| {
            v_flex()
                .px_2()
                .pt_1()
                .gap_1()
                .items_start()
                .child(div().text_xs().text_color(cx.theme().danger).child(reason))
                .child(components::phone::touch_height(
                    Button::new("external-devices-retry")
                        .ghost()
                        .xsmall()
                        .label(t("retry"))
                        .on_click(move |_, _, cx| {
                            retry.update(cx, |this, cx| this.refresh_devices(cx)).ok();
                        }),
                    cx,
                ))
        }))
}

struct PairPrompt {
    owner: WeakEntity<NowPlaying>,
    source: String,
    id: String,
    prompt: SharedString,
    field: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
}

impl PairPrompt {
    fn new(
        device: &ExternalDevice,
        owner: WeakEntity<NowPlaying>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            InputState::new(window, cx).validate(|text, _| text.bytes().all(|b| b.is_ascii_digit()))
        });
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        Self {
            owner,
            source: device_source(cx),
            id: device.id.clone(),
            prompt: t_with(
                "output_pair_prompt",
                &[("device", device.name.clone().into())],
            ),
            field,
            busy: false,
            error: None,
        }
    }

    fn open(
        device: &ExternalDevice,
        owner: WeakEntity<NowPlaying>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let prompt = cx.new(|cx| Self::new(device, owner, window, cx));
        let submit = prompt.clone();
        FormDialog::new(t("output_pair_required"))
            .size(DialogSize::Prompt)
            .footer(FormFooter::None)
            .on_submit(move |window, cx| submit.update(cx, |this, cx| this.submit(window, cx)))
            .open(prompt.clone(), window, cx);
        prompt.update(cx, |this, cx| this.pair(None, window, cx));
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let code = self.field.read(cx).value();
        if self.error.is_some() {
            self.pair(None, window, cx);
        } else if !code.is_empty() {
            self.pair(Some(code.to_string()), window, cx);
        }
    }

    fn pair(&mut self, code: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if device_source(cx) != self.source {
            window.close_dialog(cx);
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let id = self.id.clone();
        let finishing = code.is_some();
        let call = Link::global(cx)
            .call(move |api| async move { api.pair_external_device(id, code).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            this.update_in(cx, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(()) if finishing => {
                        window.close_dialog(cx);
                        if device_source(cx) == this.source {
                            this.owner
                                .update(cx, |owner, cx| {
                                    owner.select_device(Some(this.id.clone()), cx)
                                })
                                .ok();
                        }
                    }
                    Ok(()) => this.field.update(cx, |field, cx| {
                        field.set_value("", window, cx);
                        field.focus(window, cx);
                    }),
                    Err(error) => this.error = Some(store::human(&error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for PairPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let retry = self.error.is_some();
        let action = Button::new("pair")
            .primary()
            .label(if retry {
                t("output_pair_new_code")
            } else {
                t("output_pair")
            })
            .loading(self.busy)
            .disabled(self.busy || (!retry && self.field.read(cx).value().is_empty()))
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        v_flex()
            .gap_3()
            .child(self.prompt.clone())
            .children(self.error.clone().map(FieldProblem::new))
            .when(!retry, |body| {
                body.child(
                    Input::new(&self.field)
                        .aria_label(self.prompt.clone())
                        .content_type(InputContentType::OneTimeCode)
                        .disabled(self.busy),
                )
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(components::phone::touch_height(
                        Button::new("cancel")
                            .label(t("cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        cx,
                    ))
                    .child(components::phone::touch_height(action, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn pairing_field_preserves_leading_zeros_and_rejects_letters(cx: &mut TestAppContext) {
        crate::playhead_tests::boot(cx);
        let device = ExternalDevice {
            id: "tv".into(),
            name: "Den".into(),
            pairing: true,
            ..Default::default()
        };
        let (prompt, cx) = cx.add_window_view(|window, cx| {
            PairPrompt::new(&device, WeakEntity::new_invalid(), window, cx)
        });
        let field = prompt.read_with(cx, |prompt, _| prompt.field.clone());
        field.update_in(cx, |field, window, cx| field.focus(window, cx));
        cx.simulate_input("0042");
        cx.simulate_input("x");
        assert_eq!(
            field.read_with(cx, |field, _| field.value()).as_ref(),
            "0042"
        );
    }
}
