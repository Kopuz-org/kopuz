//! Where the active source can play, when it plays somewhere other than this app.

use api::ExternalDevice;
use components::format::t;
use components::{DeviceRow, Loading, icons};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Context, Hsla, IntoElement, ParentElement as _, SharedString, Styled, WeakEntity,
    Window, div, px,
};
use store::{Chrome, ConfigModel, HubModel, Link, Notices, PlayerModel, SourcesModel};

use crate::NowPlaying;
use crate::bar::utility;

const PANEL_WIDTH: gpui_kit::Pixels = px(280.);

/// The active source's id whenever either the active source has external devices
/// of its own (and is signed in) or Kopuzer hub remote control is active.
pub(crate) fn device_source(cx: &App) -> Option<String> {
    let sources = SourcesModel::global(cx);
    let active = sources.read(cx).active().cloned();
    if let Some(source) = active.as_ref()
        && source.capabilities.external_devices
        && source.authenticated
    {
        return Some(source.id.clone());
    }
    let hub_ready = HubModel::global(cx).read(cx).signed_in()
        && ConfigModel::global(cx)
            .read(cx)
            .config()
            .hub
            .hub_remote_control_enabled;
    if hub_ready {
        return Some(active.map(|s| s.id).unwrap_or_else(|| "hub".to_string()));
    }
    None
}

impl NowPlaying {
    pub(crate) fn devices_button(
        &self,
        accent: Hsla,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        device_source(cx)?;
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
        Some(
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
                }),
        )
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

    /// A source switch invalidates the list; keep it only while the new source still offers one.
    pub(crate) fn forget_devices(&mut self, cx: &mut Context<Self>) {
        if device_source(cx).is_none() {
            self.devices_open = false;
            self.devices.clear();
            self.devices_error = None;
            self.devices_loading = false;
            self.selecting = None;
        } else if self.devices_open {
            self.refresh_devices(cx);
        }
    }

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let Some(source) = device_source(cx) else {
            self.devices.clear();
            self.devices_error = None;
            self.devices_loading = false;
            return;
        };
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

    fn select_device(&mut self, device_id: Option<String>, cx: &mut Context<Self>) {
        let Some(source) = device_source(cx) else {
            return;
        };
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

fn device_list(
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
    let pick = |target: Option<String>| {
        let owner = owner.clone();
        move |_: &mut Window, cx: &mut App| {
            owner
                .update(cx, |this, cx| this.select_device(target.clone(), cx))
                .ok();
        }
    };
    let rows: Vec<_> = devices
        .iter()
        .map(|device| {
            DeviceRow::new(device.id.clone(), device.name.clone())
                .subtitle((!device.kind.is_empty()).then(|| device.kind.clone().into()))
                .chosen(chosen.as_deref() == Some(device.id.as_str()))
                .on_select(pick(Some(device.id.clone())))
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
