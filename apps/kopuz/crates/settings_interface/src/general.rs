//! The knobs that belong to no single package: motion, accent and how big everything is drawn.

use components::format::{t, t_with};
use components::settings::{SettingRow, choice, nearest, section, select_width, toggle_row};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled, Subscription, Window, div,
};
use store::layout::{
    Accent, Ambient, FrameCap, IconPack, Motion, PageWidth, PanelSlot, Section as Group,
    TrafficLights, WindowBackdrop, WindowCorners,
};
use store::{ConfigModel, LayoutModel};

/// The scale steps the size setting offers, inside `layout::SCALE_RANGE`.
const STEPS: &[f32] = &[0.8, 0.9, 1.0, 1.1, 1.25, 1.4];

pub fn register(cx: &mut App) {
    crate::register(
        "general",
        "interface_general",
        0,
        Some(Group::Interface),
        |window, cx| cx.new(|cx| General::new(window, cx)).into(),
        cx,
    );
}

struct General {
    font: Entity<InputState>,
    /// The typed family when the system has no such font, which draws in the theme's instead.
    missing: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl General {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let held = store::layout(cx).interface.font.clone().unwrap_or_default();
        let font = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("interface_font_placeholder"))
                .default_value(held)
        });
        let missing = unknown_font(store::layout(cx).interface.font.as_deref(), cx);
        let subscription = cx.subscribe(&font, |this: &mut Self, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                let typed = state.read(cx).value().trim().to_string();
                let family = (!typed.is_empty()).then_some(typed);
                this.missing = unknown_font(family.as_deref(), cx);
                LayoutModel::edit(cx, |layout| layout.interface.font = family);
            }
        });
        let layout_subscription = cx.observe_in(
            &LayoutModel::global(cx),
            window,
            |this: &mut Self, _, window, cx| {
                let family = store::layout(cx).interface.font.clone().unwrap_or_default();
                if this.font.read(cx).value().as_str() != family {
                    this.font
                        .update(cx, |font, cx| font.set_value(family, window, cx));
                }
                cx.notify();
            },
        );
        Self {
            font,
            missing,
            _subscriptions: vec![
                subscription,
                layout_subscription,
                cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify()),
            ],
        }
    }
}

impl Render for General {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = store::layout(cx);
        let motion = layout.motion;
        let accent = layout.accent;
        let ambient = layout.ambient;
        let scale = layout.interface.scale;
        let page_width = layout.interface.page_width;
        let similar_artists = layout.interface.similar_artists;
        let window_backdrop = layout.interface.window_backdrop;
        let window_corners = layout.interface.window_corners;
        let traffic_lights = layout.interface.traffic_lights;
        let frame_cap = layout.interface.frame_cap;
        let battery_saver = layout.interface.battery_saver;
        let icon_pack = layout.interface.icon_pack;
        let compact_folding = layout.interface.compact_folding_headers;
        let panel_slots = if layout.interface.panel_slots.is_empty() {
            PanelSlot::default_order()
        } else {
            layout.interface.panel_slots.clone()
        };
        let typed_family = layout.interface.font.is_some();
        let (reduced, font_file) = {
            let ui = &ConfigModel::global(cx).read(cx).config().ui;
            (ui.reduce_animations, !ui.custom_font_path.is_empty())
        };
        v_flex()
            .w_full()
            .child(
                section(t("interface_general"))
                    .children(
                        SettingRow::new(t("interface_motion"))
                            .description(match reduced {
                                true => t("interface_motion_overridden"),
                                false => t("interface_motion_description"),
                            })
                            .control(choice(
                                "interface-motion",
                                &motion,
                                vec![
                                    (Motion::Full, t("interface_motion_full")),
                                    (Motion::Reduced, t("interface_motion_reduced")),
                                    (Motion::Off, t("interface_motion_off")),
                                ],
                                |value, cx| LayoutModel::edit(cx, |layout| layout.motion = value),
                            ))
                            .shown(cx),
                    )
                    .children(
                        SettingRow::new(t("interface_accent"))
                            .description(t("interface_accent_description"))
                            .control(choice(
                                "interface-accent",
                                &accent,
                                vec![
                                    (Accent::On, t("interface_accent_on")),
                                    (Accent::SheetOnly, t("interface_accent_sheet")),
                                    (Accent::Off, t("interface_accent_off")),
                                ],
                                |value, cx| LayoutModel::edit(cx, |layout| layout.accent = value),
                            ))
                            .shown(cx),
                    )
                    // The light is the accent carried furthest, so it is only offered where it reaches.
                    .children(
                        (accent == Accent::On)
                            .then(|| {
                                SettingRow::new(t("interface_ambient"))
                                    .description(t("interface_ambient_description"))
                                    .control(choice(
                                        "interface-ambient",
                                        &ambient,
                                        vec![
                                            (Ambient::Glow, t("interface_ambient_glow")),
                                            (Ambient::Full, t("interface_ambient_full")),
                                            (Ambient::Off, t("interface_ambient_off")),
                                        ],
                                        |value, cx| {
                                            LayoutModel::edit(cx, |layout| layout.ambient = value)
                                        },
                                    ))
                                    .shown(cx)
                            })
                            .flatten(),
                    )
                    .children(
                        SettingRow::new(t("interface_scale"))
                            .description(t("interface_scale_description"))
                            .control(choice(
                                "interface-scale",
                                &nearest(STEPS, scale).unwrap_or(1.),
                                STEPS.iter().map(|step| (*step, percent(*step))).collect(),
                                |value, cx| {
                                    LayoutModel::edit(cx, |layout| layout.interface.scale = value)
                                },
                            ))
                            .shown(cx),
                    )
                    .children(
                        SettingRow::new(t("interface_page_width"))
                            .description(t("interface_page_width_description"))
                            .control(choice(
                                "interface-page-width",
                                &page_width,
                                vec![
                                    (PageWidth::Standard, t("interface_page_width_standard")),
                                    (PageWidth::Wide, t("interface_page_width_wide")),
                                    (PageWidth::Full, t("interface_page_width_full")),
                                ],
                                |value, cx| {
                                    LayoutModel::edit(cx, |layout| {
                                        layout.interface.page_width = value
                                    })
                                },
                            ))
                            .shown(cx),
                    )
                    .children(
                        toggle_row(
                            "interface-similar-artists",
                            t("interface_similar_artists"),
                            similar_artists,
                            |on, cx| {
                                LayoutModel::edit(cx, |layout| {
                                    layout.interface.similar_artists = on
                                })
                            },
                        )
                        .description(t("interface_similar_artists_description"))
                        .shown(cx),
                    )
                    .children(
                        SettingRow::new(t("interface_window_backdrop"))
                            .description(t("interface_window_backdrop_description"))
                            .control(choice(
                                "interface-window-backdrop",
                                &window_backdrop,
                                vec![
                                    (WindowBackdrop::Opaque, t("window_backdrop_opaque")),
                                    (WindowBackdrop::Blurred, t("window_backdrop_blurred")),
                                    (
                                        WindowBackdrop::Transparent,
                                        t("window_backdrop_transparent"),
                                    ),
                                ],
                                |value, cx| {
                                    LayoutModel::edit(cx, |layout| {
                                        layout.interface.window_backdrop = value
                                    })
                                },
                            ))
                            .shown(cx),
                    )
                    .children(
                        SettingRow::new(t("interface_window_corners"))
                            .description(t("interface_window_corners_description"))
                            .control(choice(
                                "interface-window-corners",
                                &window_corners,
                                vec![
                                    (WindowCorners::Default, t("window_corners_default")),
                                    (WindowCorners::Rounded, t("window_corners_rounded")),
                                    (WindowCorners::Square, t("window_corners_square")),
                                ],
                                |value, cx| {
                                    LayoutModel::edit(cx, |layout| {
                                        layout.interface.window_corners = value
                                    })
                                },
                            ))
                            .shown(cx),
                    )
                    .when(
                        cfg!(any(target_os = "linux", target_os = "windows"))
                            && config::TitlebarMode::Custom
                                == store::ConfigModel::global(cx)
                                    .read(cx)
                                    .config()
                                    .ui
                                    .titlebar_mode,
                        |section| {
                            section.children(
                                SettingRow::new(t("interface_traffic_lights"))
                                    .description(t("interface_traffic_lights_description"))
                                    .control(choice(
                                        "interface-traffic-lights",
                                        &traffic_lights,
                                        vec![
                                            (TrafficLights::Auto, t("traffic_lights_auto")),
                                            (TrafficLights::MacOs, t("traffic_lights_macos")),
                                            (TrafficLights::Native, t("traffic_lights_native")),
                                        ],
                                        |value, cx| {
                                            LayoutModel::edit(cx, |layout| {
                                                layout.interface.traffic_lights = value
                                            })
                                        },
                                    ))
                                    .shown(cx),
                            )
                        },
                    )
                    .children(
                        SettingRow::new(t("interface_frame_cap"))
                            .description(t("interface_frame_cap_description"))
                            .control(choice(
                                "interface-frame-cap",
                                &frame_cap,
                                vec![
                                    (FrameCap::Unlimited, t("frame_cap_unlimited")),
                                    (FrameCap::Fps120, SharedString::from("120 FPS")),
                                    (FrameCap::Fps60, SharedString::from("60 FPS")),
                                    (FrameCap::Fps30, SharedString::from("30 FPS")),
                                ],
                                |value, cx| {
                                    LayoutModel::edit(cx, |layout| {
                                        layout.interface.frame_cap = value
                                    })
                                },
                            ))
                            .shown(cx),
                    )
                    .children(
                        toggle_row(
                            "interface-battery-saver",
                            t("interface_battery_saver"),
                            battery_saver,
                            |on, cx| {
                                LayoutModel::edit(cx, |layout| layout.interface.battery_saver = on)
                            },
                        )
                        .description(t("interface_battery_saver_description"))
                        .shown(cx),
                    )
                    .children(
                        SettingRow::new(t("interface_icon_pack"))
                            .description(t("interface_icon_pack_description"))
                            .control(choice(
                                "interface-icon-pack",
                                &icon_pack,
                                vec![
                                    (IconPack::Lucide, SharedString::from("Lucide")),
                                    (IconPack::Minimal, t("icon_pack_minimal")),
                                    (IconPack::Bold, t("icon_pack_bold")),
                                    (IconPack::Classic, t("icon_pack_classic")),
                                ],
                                |value, cx| {
                                    components::icons::set_pack(value);
                                    LayoutModel::edit(cx, |layout| {
                                        layout.interface.icon_pack = value
                                    })
                                },
                            ))
                            .shown(cx),
                    )
                    .children(
                        toggle_row(
                            "interface-compact-folding",
                            t("interface_compact_folding"),
                            compact_folding,
                            |on, cx| {
                                LayoutModel::edit(cx, |layout| {
                                    layout.interface.compact_folding_headers = on
                                })
                            },
                        )
                        .description(t("interface_compact_folding_description"))
                        .shown(cx),
                    )
                    .when(
                        store::layout(cx).nav.position == store::layout::NavPosition::Top,
                        |section| {
                            section.children(
                                SettingRow::new(t("customize_panels"))
                                    .description(t("customize_panels_description"))
                                    .control(panel_slot_editor(&panel_slots, cx))
                                    .shown(cx),
                            )
                        },
                    )
                    .children(
                        SettingRow::new(t("interface_font"))
                            .description(match self.missing.clone() {
                                Some(font) => t_with(
                                    "interface_font_missing",
                                    &[("font", font.to_string().into())],
                                ),
                                None if typed_family && font_file => {
                                    t("interface_font_overrides_file")
                                }
                                None => t("interface_font_description"),
                            })
                            .control(Input::new(&self.font).w(select_width()))
                            .shown(cx),
                    ),
            )
            .into_any_element()
    }
}

fn panel_slot_label(slot: PanelSlot) -> SharedString {
    match slot {
        PanelSlot::Navigation => t("panel_slot_navigation"),
        PanelSlot::Search => t("search"),
        PanelSlot::Sources => t("sources"),
        PanelSlot::Controls => t("panel_slot_controls"),
    }
}

fn panel_slot_editor(slots: &[PanelSlot], cx: &App) -> impl IntoElement {
    let len = slots.len();
    let border = components::style::white(components::style::BORDER, cx);
    h_flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .children(slots.iter().enumerate().map(move |(idx, &slot)| {
            h_flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(border)
                .child(div().text_xs().child(panel_slot_label(slot)))
                .child(
                    Button::new(("panel-slot-left", idx))
                        .ghost()
                        .xsmall()
                        .label("‹")
                        .on_click(move |_, _, cx| {
                            if idx == 0 {
                                return;
                            }
                            LayoutModel::edit(cx, |layout| {
                                if layout.interface.panel_slots.is_empty() {
                                    layout.interface.panel_slots = PanelSlot::default_order();
                                }
                                if idx < layout.interface.panel_slots.len() {
                                    layout.interface.panel_slots.swap(idx - 1, idx);
                                }
                            });
                        }),
                )
                .child(
                    Button::new(("panel-slot-right", idx))
                        .ghost()
                        .xsmall()
                        .label("›")
                        .on_click(move |_, _, cx| {
                            if idx + 1 >= len {
                                return;
                            }
                            LayoutModel::edit(cx, |layout| {
                                if layout.interface.panel_slots.is_empty() {
                                    layout.interface.panel_slots = PanelSlot::default_order();
                                }
                                if idx + 1 < layout.interface.panel_slots.len() {
                                    layout.interface.panel_slots.swap(idx, idx + 1);
                                }
                            });
                        }),
                )
        }))
        .child(
            Button::new("panel-slot-reset")
                .ghost()
                .xsmall()
                .label(t("reset_home"))
                .on_click(|_, _, cx| {
                    LayoutModel::edit(cx, |layout| {
                        layout.interface.panel_slots = PanelSlot::default_order();
                    });
                }),
        )
}

/// `family`, when it names no font the system has.
fn unknown_font(family: Option<&str>, cx: &gpui_kit::App) -> Option<SharedString> {
    let family = family?;
    let known = cx
        .text_system()
        .all_font_names()
        .iter()
        .any(|name| name.eq_ignore_ascii_case(family));
    (!known).then(|| SharedString::from(family.to_string()))
}

fn percent(scale: f32) -> SharedString {
    SharedString::from(format!("{}%", (scale * 100.).round() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_reads_as_a_percentage() {
        assert_eq!(percent(1.25), "125%");
        assert_eq!(percent(0.8), "80%");
    }
}
