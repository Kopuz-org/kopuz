//! Where this app's audio goes: the daemon's current output route and the outputs it can switch to.

use api::{OutputDevice, OutputKind, OutputRoute};
use components::format::{t, t_with};
use components::{DeviceRow, Loading, icons};
use config::{PlaybackEdit, SettingsEdit};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Context, Hsla, IntoElement, ParentElement as _, SharedString, Styled, WeakEntity,
    Window, div, px,
};
use store::{Chrome, ConfigModel, Link, PlayerModel};

use crate::NowPlaying;
use crate::bar::utility;

const PANEL_WIDTH: gpui_kit::Pixels = px(280.);

/// The glyph for a kind of output, shared by the bar button and the list.
pub(crate) fn output_glyph(kind: OutputKind) -> &'static str {
    match kind {
        OutputKind::AirPlay => icons::AIRPLAY,
        OutputKind::Bluetooth => icons::BLUETOOTH,
        OutputKind::Wired => icons::CABLE,
        OutputKind::Display => icons::MONITOR_SPEAKER,
        OutputKind::Network => icons::WIFI,
        OutputKind::Virtual | OutputKind::Aggregate => icons::AUDIO_LINES,
        OutputKind::BuiltIn | OutputKind::Unknown => icons::SPEAKER,
    }
}

/// Audio leaves the computer, so the button is lit the way a remote device lights the devices button.
fn leaves_the_computer(kind: OutputKind) -> bool {
    matches!(
        kind,
        OutputKind::AirPlay | OutputKind::Bluetooth | OutputKind::Network
    )
}

impl NowPlaying {
    pub(crate) fn output_button(
        &self,
        accent: Hsla,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let route = PlayerModel::global(cx).read(cx).state().output.clone()?;
        let chosen = ConfigModel::global(cx)
            .read(cx)
            .config()
            .playback
            .output_device
            .clone();
        let outputs = self.outputs.clone();
        let failure = self.outputs_error.clone();
        let loading = self.outputs_loading;
        let owner = cx.entity().downgrade();
        let open = self.outputs_open;
        let changed = cx.listener(|this, open: &bool, _, cx| this.set_outputs_open(*open, cx));
        let glyph = output_glyph(route.kind);
        let tooltip = t_with(
            "output_route_playing_on",
            &[("device", route.name.clone().into())],
        );

        Some(
            utility("output-route", glyph, self.scale(cx))
                .toggled(leaves_the_computer(route.kind))
                .accent(accent)
                .tooltip(tooltip)
                .host(move |button| {
                    Popover::new("output-route")
                        .anchor(Anchor::BottomRight)
                        .open(open)
                        .on_open_change(changed)
                        .trigger(button)
                        .content(move |_, _, cx| {
                            output_list(
                                &route,
                                chosen.clone(),
                                outputs.clone(),
                                failure.clone(),
                                loading,
                                owner.clone(),
                                cx,
                            )
                        })
                        .into_any_element()
                }),
        )
    }

    fn set_outputs_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.outputs_open = open;
        if open {
            Chrome::global(cx).update(cx, |chrome, cx| chrome.set_panel(None, cx));
            self.refresh_outputs(cx);
        }
        cx.notify();
    }

    fn refresh_outputs(&mut self, cx: &mut Context<Self>) {
        self.outputs_loading = true;
        cx.notify();
        let call = Link::global(cx).call(|api| async move { api.output_devices().await });
        self._outputs_fetch = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.outputs_loading = false;
                match result {
                    Ok(outputs) => {
                        this.outputs = outputs;
                        this.outputs_error = None;
                    }
                    Err(error) => {
                        this.outputs.clear();
                        this.outputs_error = Some(store::human(&error));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

fn output_list(
    route: &OutputRoute,
    chosen: Option<String>,
    outputs: Vec<OutputDevice>,
    failure: Option<SharedString>,
    loading: bool,
    owner: WeakEntity<NowPlaying>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let pick = |target: Option<String>| {
        let owner = owner.clone();
        move |_: &mut Window, cx: &mut App| {
            ConfigModel::edit(
                cx,
                SettingsEdit::Playback(PlaybackEdit::OutputDevice(target.clone())),
            );
            owner
                .update(cx, |this, cx| {
                    this.outputs_open = false;
                    cx.notify();
                })
                .ok();
        }
    };
    let system = match route.system_default {
        true => DeviceRow::new("output-system-default", t("output_device_system_default"))
            .glyph(output_glyph(route.kind))
            .subtitle(Some(route.name.clone().into())),
        false => DeviceRow::new("output-system-default", t("output_device_system_default"))
            .glyph(icons::SPEAKER),
    };
    let rows: Vec<_> = outputs
        .iter()
        .map(|output| {
            DeviceRow::new(output.id.clone(), output.name.clone())
                .glyph(output_glyph(output.kind))
                .chosen(chosen.as_deref() == Some(output.id.as_str()))
                .on_select(pick(Some(output.id.clone())))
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
                .child(t("output_device")),
        )
        .child(system.chosen(chosen.is_none()).on_select(pick(None)))
        .children(rows)
        .when(loading, |list| list.child(Loading::new().compact()))
        .children(failure.map(|reason| {
            div()
                .px_2()
                .pt_1()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(reason)
        }))
        .when(cfg!(target_os = "macos"), |list| {
            // macOS picks AirPlay speakers for the whole system, so the daemon follows them as the default output.
            list.child(
                DeviceRow::new("output-sound-settings", t("output_route_sound_settings"))
                    .glyph(icons::AIRPLAY)
                    .on_select(|_, cx| {
                        cx.open_url("x-apple.systempreferences:com.apple.Sound-Settings.extension")
                    }),
            )
        })
}
