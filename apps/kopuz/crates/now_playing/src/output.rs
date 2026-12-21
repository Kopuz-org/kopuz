//! Where this app's audio goes: the daemon's current output route and the outputs it can switch to.

use api::{OutputDevice, OutputKind, OutputMode, OutputRoute, SignalPath};
use components::format::{t, t_with};
use components::{DeviceRow, Loading, icons};
use config::{PlaybackEdit, SettingsEdit};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled, WeakEntity, Window, div, px,
};
use store::{Chrome, ConfigModel, Link, PlayerModel};

use crate::NowPlaying;
use crate::bar::utility;

const PANEL_WIDTH: gpui_kit::Pixels = px(280.);
/// The share of the window the popover may take before it scrolls.
const PANEL_SHARE: f32 = 0.6;

/// The glyph for a kind of output, shared by the bar button and the list.
pub(crate) fn output_glyph(kind: OutputKind) -> &'static str {
    match kind {
        OutputKind::AirPlay => icons::AIRPLAY,
        OutputKind::Cast => icons::CAST,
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
        OutputKind::AirPlay | OutputKind::Bluetooth | OutputKind::Network | OutputKind::Cast
    )
}

/// What the output button shows.
#[derive(Debug, PartialEq)]
struct Face {
    glyph: &'static str,
    playing_on: Option<String>,
    lit: bool,
}

/// An integration playing on a device of its own outranks the route, which then carries no audio.
fn face(route: Option<&OutputRoute>, elsewhere: Option<&str>) -> Face {
    match (elsewhere, route) {
        (Some(device), _) => Face {
            glyph: icons::SPEAKER,
            playing_on: Some(device.to_string()),
            lit: true,
        },
        (None, Some(route)) => Face {
            glyph: output_glyph(route.kind),
            playing_on: Some(route.name.clone()),
            lit: leaves_the_computer(route.kind),
        },
        (None, None) => Face {
            glyph: icons::SPEAKER,
            playing_on: None,
            lit: false,
        },
    }
}

impl NowPlaying {
    pub(crate) fn output_button(
        &self,
        accent: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let player = PlayerModel::global(cx).read(cx);
        let route = player.state().output.clone();
        let signal_path = player.state().signal_path.clone();
        let elsewhere = player
            .external()
            .and_then(|external| external.device.clone());
        let chosen = ConfigModel::global(cx)
            .read(cx)
            .config()
            .playback
            .output_device
            .clone();
        let outputs = self.outputs.clone();
        let failure = self.outputs_error.clone();
        let loading = self.outputs_loading;
        let devices = self.devices.clone();
        let devices_failure = self.devices_error.clone();
        let devices_loading = self.devices_loading;
        let selecting = self.selecting.clone();
        let owner = cx.entity().downgrade();
        let open = self.outputs_open;
        let changed = cx.listener(|this, open: &bool, _, cx| this.set_outputs_open(*open, cx));
        let face = face(route.as_ref(), elsewhere.as_deref());
        let tooltip = match face.playing_on {
            Some(device) => t_with("output_route_playing_on", &[("device", device.into())]),
            None => t("output_device"),
        };

        utility("output-route", face.glyph, self.scale(cx))
            .toggled(face.lit)
            .accent(accent)
            .tooltip(tooltip)
            .host(move |button| {
                Popover::new("output-route")
                    .anchor(Anchor::BottomRight)
                    .open(open)
                    .on_open_change(changed)
                    .trigger(button)
                    .content(move |_, window, cx| {
                        v_flex()
                            .id("output-route-lists")
                            .max_h(window.viewport_size().height * PANEL_SHARE)
                            .overflow_y_scroll()
                            .gap_3()
                            .when_some(signal_path.clone(), |list, path| {
                                list.child(signal_path_badge(&path, cx))
                            })
                            .child(output_list(
                                route.as_ref(),
                                chosen.clone(),
                                outputs.clone(),
                                failure.clone(),
                                loading,
                                // Choosing an output here leaves the target the devices list shows active or connecting.
                                devices.iter().any(|device| {
                                    device.output.is_some()
                                        && (device.active
                                            || selecting.as_ref().is_some_and(|pick| {
                                                pick.as_ref() == Some(&device.id)
                                            }))
                                }),
                                owner.clone(),
                                cx,
                            ))
                            .child(crate::devices::device_list(
                                devices.clone(),
                                devices_failure.clone(),
                                devices_loading,
                                selecting.clone(),
                                owner.clone(),
                                cx,
                            ))
                    })
                    .into_any_element()
            })
    }

    fn set_outputs_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.outputs_open = open;
        if open {
            Chrome::global(cx).update(cx, |chrome, cx| chrome.set_panel(None, cx));
            self.refresh_outputs(cx);
            self.refresh_devices(cx);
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

/// The route is not one of this machine's outputs: a target, even one discovery no longer lists.
fn route_off_this_machine(route: Option<&OutputRoute>, outputs: &[OutputDevice]) -> bool {
    route.is_some_and(|route| {
        !route.system_default && !outputs.iter().any(|output| output.id == route.id)
    })
}

/// An unchanged setting reaches no one, so a target is left by name instead.
fn leaves_by_name(changed: bool, elsewhere: bool) -> bool {
    elsewhere && !changed
}

fn is_lossless_codec(codec: &str) -> bool {
    matches!(
        codec.to_ascii_uppercase().as_str(),
        "FLAC" | "ALAC" | "PCM" | "WAV" | "AIFF" | "DSD" | "WAVPACK" | "APE"
    )
}

fn signal_path_badge(path: &SignalPath, cx: &App) -> impl IntoElement {
    let fg = cx.theme().foreground;
    let muted = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let surface = cx.theme().muted;
    let lossless = is_lossless_codec(&path.source_codec)
        && path.resampled_to.is_none()
        && !path.eq_active
        && path.replay_gain_db.is_none()
        && path.channel_mode == config::ChannelMode::Stereo
        && (path.speed - 1.0).abs() < 1e-3;
    let badge_color = if path.bit_perfect {
        cx.theme().success
    } else if lossless {
        cx.theme().primary
    } else {
        muted
    };
    let badge = if path.bit_perfect {
        t("signal_path_bit_perfect")
    } else if lossless {
        t("signal_path_lossless")
    } else {
        t("signal_path_processed")
    };
    let mode = t(match path.output_mode {
        OutputMode::Shared => "output_mode_shared",
        OutputMode::WasapiExclusive => "output_mode_wasapi_exclusive",
        OutputMode::CoreAudioHog => "output_mode_coreaudio_hog",
        OutputMode::AlsaHardware => "output_mode_alsa_hardware",
        OutputMode::AndroidExclusive => "output_mode_android_exclusive",
    });
    let fmt_rate = |rate: u32| {
        if rate.is_multiple_of(1_000) {
            format!("{} kHz", rate / 1_000)
        } else {
            format!("{:.1} kHz", f64::from(rate) / 1_000.0)
        }
    };
    let src = match path.source_bit_depth {
        Some(bits) => format!(
            "{} {bits}-bit/{}",
            path.source_codec,
            fmt_rate(path.source_sample_rate)
        ),
        None => format!(
            "{} {}",
            path.source_codec,
            fmt_rate(path.source_sample_rate)
        ),
    };
    let dst = format!(
        "{mode} · {} · {}",
        path.output_format,
        fmt_rate(path.output_sample_rate)
    );

    v_flex()
        .w(PANEL_WIDTH)
        .gap_1()
        .p_2p5()
        .rounded_md()
        .bg(surface.opacity(0.45))
        .border_1()
        .border_color(border)
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .child(t("signal_path")),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(badge_color.opacity(0.16))
                        .text_xs()
                        .font_semibold()
                        .text_color(badge_color)
                        .child(badge),
                ),
        )
        .child(div().text_xs().text_color(fg).truncate().child(src))
        .child(div().text_xs().text_color(muted).truncate().child(dst))
}

#[allow(clippy::too_many_arguments)]
fn output_list(
    route: Option<&OutputRoute>,
    chosen: Option<String>,
    outputs: Vec<OutputDevice>,
    failure: Option<SharedString>,
    loading: bool,
    away: bool,
    owner: WeakEntity<NowPlaying>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let elsewhere = away || route_off_this_machine(route, &outputs);
    let pick = |target: Option<String>| {
        let owner = owner.clone();
        let changed = target != chosen;
        move |_: &mut Window, cx: &mut App| {
            // A new output brings playback home on it once the edit lands;
            // leaving by name first would play through the old output meanwhile.
            if changed {
                ConfigModel::edit(
                    cx,
                    SettingsEdit::Playback(PlaybackEdit::OutputDevice(target.clone())),
                );
            }
            owner
                .update(cx, |this, cx| {
                    if leaves_by_name(changed, elsewhere) {
                        this.select_device(None, cx);
                    }
                    this.outputs_open = false;
                    cx.notify();
                })
                .ok();
        }
    };
    let system = match route.filter(|route| route.system_default) {
        Some(route) => DeviceRow::new("output-system-default", t("output_device_system_default"))
            .glyph(output_glyph(route.kind))
            .subtitle(Some(route.name.clone().into())),
        None => DeviceRow::new("output-system-default", t("output_device_system_default"))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn route(kind: OutputKind) -> OutputRoute {
        OutputRoute {
            id: "cast:tv".into(),
            name: "Living Room TV".into(),
            kind,
            system_default: false,
        }
    }

    #[test]
    fn a_target_discovery_lost_still_counts_as_elsewhere() {
        let headphones = OutputDevice {
            id: "coreaudio:headphones".into(),
            name: "Headphones".into(),
            ..Default::default()
        };
        assert!(route_off_this_machine(
            Some(&route(OutputKind::Cast)),
            std::slice::from_ref(&headphones)
        ));
        let here = OutputRoute {
            id: headphones.id.clone(),
            ..route(OutputKind::Wired)
        };
        assert!(!route_off_this_machine(Some(&here), &[headphones]));
        assert!(!route_off_this_machine(None, &[]));
    }

    #[test]
    fn a_new_output_leaves_through_the_setting_alone() {
        assert!(
            !leaves_by_name(true, true),
            "the setting brings it home there"
        );
        assert!(leaves_by_name(false, true));
        assert!(!leaves_by_name(false, false));
    }

    #[test]
    fn the_button_names_the_route() {
        let face = face(Some(&route(OutputKind::Cast)), None);
        assert_eq!(face.glyph, icons::CAST);
        assert_eq!(face.playing_on.as_deref(), Some("Living Room TV"));
        assert!(face.lit);
    }

    #[test]
    fn the_button_stays_while_an_integration_plays_elsewhere() {
        let face = face(None, Some("Kitchen"));
        assert_eq!(face.playing_on.as_deref(), Some("Kitchen"));
        assert!(face.lit);
    }

    #[test]
    fn the_button_stays_without_a_route() {
        assert_eq!(
            face(None, None),
            Face {
                glyph: icons::SPEAKER,
                playing_on: None,
                lit: false,
            }
        );
    }
}
