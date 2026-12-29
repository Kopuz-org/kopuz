use components::format::{t, t_with};
use components::settings::Choice;
use components::{Lockable as _, style};
use config::{EQ_DEVICE_FALLBACK_KEY, EqProfile, EqualizerSettings};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Context, IntoElement, ParentElement as _, SharedString, Styled, div};
use store::Notices;

use super::{Equalizer, GRAPH_BORDER};

pub(super) fn profiles_and_device_rules(
    settings: &EqualizerSettings,
    route: Option<&api::OutputRoute>,
    locked: bool,
    cx: &Context<Equalizer>,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let fg = cx.theme().foreground;
    let mut profile_choices: Vec<(Option<String>, SharedString)> =
        vec![(None, t("eq_profile_none"))];
    for profile in &settings.profiles {
        profile_choices.push((
            Some(profile.name.clone()),
            SharedString::from(profile.name.clone()),
        ));
    }

    let route_id = route.map(|r| r.id.clone());
    let mut active_choices = profile_choices.clone();
    if settings.rule_profile(route_id.as_deref()).is_some() {
        active_choices.remove(0);
    }
    let route_name = route
        .map(|r| r.name.clone())
        .unwrap_or_else(|| t("eq_current_device").to_string());
    let shares_rule = route.is_some_and(|r| r.system_default && r.id == "alsa:default");
    let bound_device = route_id
        .as_deref()
        .and_then(|id| settings.device_profiles.get(id))
        .cloned();
    let fallback_profile = settings
        .device_profiles
        .get(EQ_DEVICE_FALLBACK_KEY)
        .cloned();

    v_flex()
        .w_full()
        .gap_2()
        .p_3()
        .rounded(style::radius_lg())
        .border_1()
        .border_color(style::white(GRAPH_BORDER, cx))
        .bg(style::white(style::RAISED, cx))
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .flex_wrap()
                .child(div().text_xs().text_color(muted).child(t("eq_profiles")))
                .child(
                    Choice::new(
                        "eq-active-profile",
                        settings.active_profile.clone(),
                        active_choices,
                    )
                    .on_change(Equalizer::edits(cx, pick_profile))
                    .lock(locked),
                )
                .child(
                    Button::new("eq-save-profile")
                        .custom(style::soft_button(fg, cx))
                        .small()
                        .disabled(locked)
                        .label(t("eq_save_profile"))
                        .on_click(cx.listener(|this, _, window, cx| this.ask_save(window, cx))),
                )
                .when_some(settings.active_profile.clone(), |row, active| {
                    let renamed = active.clone();
                    row.child(
                        Button::new("eq-rename-profile")
                            .ghost()
                            .small()
                            .disabled(locked)
                            .label(t("eq_rename_profile"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.ask_rename(renamed.clone(), window, cx);
                            })),
                    )
                    .child(
                        Button::new("eq-delete-profile")
                            .ghost()
                            .small()
                            .disabled(locked)
                            .label(t("eq_delete_profile"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |eq| delete_profile(eq, &active));
                            })),
                    )
                }),
        )
        .when(!settings.profiles.is_empty(), |panel| {
            panel
                .when_some(route_id, |panel, device| {
                    panel.child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(div().text_xs().text_color(muted).child(t_with(
                                "eq_device_rule_for",
                                &[("device", route_name.into())],
                            )))
                            .child(
                                Choice::new(
                                    "eq-device-rule-current",
                                    bound_device,
                                    profile_choices.clone(),
                                )
                                .on_change(Equalizer::rule_setter(cx, device))
                                .lock(locked),
                            ),
                    )
                })
                .when(shares_rule, |panel| {
                    panel.child(
                        div()
                            .text_xs()
                            .text_color(style::slate_500(cx))
                            .child(t("eq_device_rule_default")),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(t("eq_device_rule_fallback")),
                        )
                        .child(
                            Choice::new(
                                "eq-device-rule-fallback",
                                fallback_profile,
                                profile_choices,
                            )
                            .on_change(Equalizer::rule_setter(
                                cx,
                                EQ_DEVICE_FALLBACK_KEY.to_string(),
                            ))
                            .lock(locked),
                        ),
                )
        })
}

pub(super) fn pick_profile(settings: &mut EqualizerSettings, picked: Option<String>) {
    let profile = settings
        .profiles
        .iter()
        .find(|profile| Some(&profile.name) == picked.as_ref())
        .cloned();
    match profile {
        Some(profile) => settings.apply_profile(&profile),
        None => settings.active_profile = None,
    }
}

pub(super) fn save_profile(settings: &mut EqualizerSettings, name: &str) -> bool {
    if settings.active_profile.as_deref() != Some(name) && has_profile(settings, name) {
        return false;
    }
    let profile = EqProfile {
        name: name.to_string(),
        preamp_db: settings.preamp_db,
        bands: settings.curve_bands(),
        auto_preamp: settings.auto_preamp,
        bass_db: Some(settings.bass_db),
        treble_db: Some(settings.treble_db),
    };
    upsert_profile(&mut settings.profiles, profile);
    settings.active_profile = Some(name.to_string());
    true
}

pub(super) fn rename_profile(settings: &mut EqualizerSettings, from: &str, to: &str) -> bool {
    if from != to && has_profile(settings, to) {
        return false;
    }
    settings
        .profiles
        .iter_mut()
        .map(|profile| &mut profile.name)
        .chain(settings.device_profiles.values_mut())
        .chain(&mut settings.active_profile)
        .filter(|name| *name == from)
        .for_each(|name| *name = to.to_string());
    true
}

pub(super) fn has_profile(settings: &EqualizerSettings, name: &str) -> bool {
    settings.profiles.iter().any(|held| held.name == name)
}

pub(super) fn name_taken(name: &str, cx: &mut App) {
    let name = profile_name(name).to_string().into();
    Notices::error(t_with("eq_profile_name_taken", &[("name", name)]), cx);
}

pub(super) fn delete_profile(settings: &mut EqualizerSettings, name: &str) {
    settings.profiles.retain(|profile| profile.name != name);
    settings.device_profiles.retain(|_, rule| rule != name);
    settings.active_profile = None;
}

pub(super) fn upsert_profile(profiles: &mut Vec<EqProfile>, profile: EqProfile) {
    if let Some(existing) = profiles.iter_mut().find(|p| p.name == profile.name) {
        *existing = profile;
    } else {
        profiles.push(profile);
    }
}

pub(super) fn profile_name(name: &str) -> &str {
    let name = name.trim();
    name[..name.floor_char_boundary(80)].trim_end()
}

pub(super) fn next_profile_name(profiles: &[EqProfile]) -> String {
    (1..=profiles.len() + 1)
        .map(|n| t_with("eq_profile_numbered", &[("number", n.into())]).to_string())
        .find(|name| profiles.iter().all(|profile| profile.name != *name))
        .unwrap_or_default()
}
