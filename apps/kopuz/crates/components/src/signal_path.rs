//! What the output popover and Playback settings both say about the audio's path to the device.

use api::{OutputMode, SignalPath};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Styled as _, div};

use crate::format::t;

/// The card's title, and a badge for how much of the source reaches the device untouched.
pub fn header(path: &SignalPath, cx: &App) -> impl IntoElement + use<> {
    let (label, color) = if path.bit_perfect {
        (t("signal_path_bit_perfect"), cx.theme().success)
    } else if path.is_lossless() {
        (t("signal_path_lossless"), cx.theme().primary)
    } else {
        (t("signal_path_processed"), cx.theme().muted_foreground)
    };
    h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .text_xs()
        .font_semibold()
        .child(
            div()
                .text_color(cx.theme().foreground)
                .child(t("signal_path")),
        )
        .child(
            div()
                .px_2()
                .py_0p5()
                .rounded_md()
                .bg(color.opacity(0.16))
                .text_color(color)
                .child(label),
        )
}

pub fn output_mode_label(mode: OutputMode) -> SharedString {
    t(match mode {
        OutputMode::Shared => "output_mode_shared",
        OutputMode::WasapiExclusive => "output_mode_wasapi_exclusive",
        OutputMode::CoreAudioHog => "output_mode_coreaudio_hog",
        OutputMode::AlsaHardware => "output_mode_alsa_hardware",
    })
}
