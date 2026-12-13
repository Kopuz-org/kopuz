//! A radio station as a card, in the selected list or the directory, with the stream buttons that play it.

use std::rc::Rc;

use api::RadioStationInfo;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled, Window, div, px,
    rems,
};

use crate::format::{t, t_with};
use crate::icon_button::{IconButton, IconTone};
use crate::{
    Badge, BadgeTone, Chip, ChipSize, ChipTone, Cover, icons, measure, motion, phone, style,
};

// `w-11 h-11` station art, and `rounded-md` on it; `Cover` only takes pixels.
const ART: Pixels = px(44.);
const CARD_HOVER: u64 = 0;
const CARD_WASH: u64 = 1;

type OnStream = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnAct = Rc<dyn Fn(&mut Window, &mut App)>;
type OnExpand = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The stream a click plays when the row does not name one.
fn first_stream(station: &RadioStationInfo) -> String {
    station
        .streams
        .first()
        .map(|stream| stream.id.clone())
        .unwrap_or_default()
}

/// `px-3 py-1 rounded-lg text-xs font-medium bg-white/10 text-slate-300`, inside a row that plays.
fn chip(id: SharedString) -> Chip {
    Chip::new(id)
        .tone(ChipTone::Filter)
        .size(ChipSize::Medium)
        .stop_propagation(true)
}

fn stream_chip(station: &str, stream: &str, label: SharedString, play: OnStream) -> Chip {
    let stream_id = stream.to_string();
    chip(SharedString::from(format!("stream-{station}-{stream}")))
        .label(label)
        .on_click(move |_, window, cx| play(&stream_id, window, cx))
}

/// The full text of a line the card's width cuts short.
fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// `chip` named by a tooltip, which a chip cannot carry itself.
fn tipped(id: SharedString, text: SharedString, chip: Chip) -> AnyElement {
    div()
        .id(id)
        .tooltip(tip(text))
        .child(chip)
        .into_any_element()
}

fn play_button(station: &RadioStationInfo, play: OnStream) -> Button {
    let first = first_stream(station);
    Button::new(SharedString::from(format!("play-{}", station.id)))
        .ghost()
        .icon(icons::icon(icons::PLAY))
        .tooltip(match station.streams.is_empty() {
            true => t("radio_no_streams"),
            false => t("play"),
        })
        .disabled(station.streams.is_empty())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            play(&first, window, cx);
        })
}

fn tags(station: &RadioStationInfo) -> Vec<AnyElement> {
    station
        .tags
        .iter()
        .take(2)
        .map(|tag| {
            Badge::new(tag.clone())
                .tone(BadgeTone::Neutral)
                .size(ChipSize::Medium)
                .into_any_element()
        })
        .collect()
}

/// One button per stream while there are few, the first plus a "+N" expander past that.
#[derive(IntoElement)]
pub struct StreamPicker {
    station: RadioStationInfo,
    expanded: bool,
    on_play: Option<OnStream>,
    on_expand: Option<OnExpand>,
}

impl StreamPicker {
    pub fn new(station: &RadioStationInfo) -> Self {
        Self {
            station: station.clone(),
            expanded: false,
            on_play: None,
            on_expand: None,
        }
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    /// Plays the stream it is given the id of; an empty id means the station's own first.
    pub fn on_play(mut self, play: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_play = Some(Rc::new(play));
        self
    }

    /// Asked to open or close the full list of streams.
    pub fn on_expand(mut self, expand: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_expand = Some(Rc::new(expand));
        self
    }
}

impl RenderOnce for StreamPicker {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let station = self.station;
        let play: OnStream = self.on_play.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let expand = self.on_expand;
        let streams = &station.streams;
        let buttons: Vec<AnyElement> = match streams.len() {
            0 | 1 => vec![play_button(&station, play).into_any_element()],
            2 => streams
                .iter()
                .map(|stream| {
                    stream_chip(&station.id, &stream.id, t(&stream.name), play.clone())
                        .into_any_element()
                })
                .collect(),
            _ if self.expanded => vec![tipped(
                SharedString::from(format!("less-tip-{}", station.id)),
                t("radio_fewer_streams"),
                chip(SharedString::from(format!("less-{}", station.id)))
                    .icon(icons::CHEVRON_UP)
                    .on_click(move |_, window, cx| {
                        if let Some(expand) = &expand {
                            expand(false, window, cx);
                        }
                    }),
            )],
            count => {
                let mut buttons = Vec::new();
                if let Some(first) = streams.first() {
                    buttons.push(
                        stream_chip(&station.id, &first.id, t(&first.name), play.clone())
                            .into_any_element(),
                    );
                }
                buttons.push(tipped(
                    SharedString::from(format!("more-tip-{}", station.id)),
                    t_with("radio_more_streams", &[("count", count.into())]),
                    chip(SharedString::from(format!("more-{}", station.id)))
                        .label(format!("+{}", count - 1))
                        .on_click(move |_, window, cx| {
                            if let Some(expand) = &expand {
                                expand(true, window, cx);
                            }
                        }),
                ));
                buttons
            }
        };
        h_flex().gap_2().justify_end().children(buttons)
    }
}

/// Which list the station sits in, which decides how it is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StationVariant {
    /// A row of the selected table: the whole row plays, and the buttons pick a stream.
    #[default]
    Pinned,
    /// A directory row: play it, or pin it into the selected table.
    Directory,
}

/// Whether a station is being listened to, or only being reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationPlayback {
    Connecting,
    Live,
}

/// A station card; the whole card plays the first stream.
#[derive(IntoElement)]
pub struct StationRow {
    station: RadioStationInfo,
    variant: StationVariant,
    pinned: bool,
    playback: Option<StationPlayback>,
    on_play: Option<OnStream>,
    on_pin: Option<OnAct>,
    on_unpin: Option<OnAct>,
    on_resize: Option<OnAct>,
}

impl StationRow {
    pub fn new(station: &RadioStationInfo) -> Self {
        Self {
            station: station.clone(),
            variant: StationVariant::Pinned,
            pinned: false,
            playback: None,
            on_play: None,
            on_pin: None,
            on_unpin: None,
            on_resize: None,
        }
    }

    /// Whether this station is the one playing, or still connecting.
    pub fn playing(mut self, state: Option<StationPlayback>) -> Self {
        self.playback = state;
        self
    }

    /// Takes the station out of the selected list; a pinned row shows the button for it.
    pub fn on_unpin(mut self, unpin: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_unpin = Some(Rc::new(unpin));
        self
    }

    pub fn variant(mut self, variant: StationVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Whether the station is in the selected list, which a directory row shows as a check.
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    pub fn on_play(mut self, play: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_play = Some(Rc::new(play));
        self
    }

    pub fn on_pin(mut self, pin: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_pin = Some(Rc::new(pin));
        self
    }

    /// Called once the row has opened or closed its stream list, for a virtualized list to measure again.
    pub fn on_resize(mut self, resize: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(resize));
        self
    }
}

impl RenderOnce for StationRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let station = self.station;
        let play: OnStream = self.on_play.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let muted = style::slate_400(cx);
        let id = match self.variant {
            StationVariant::Pinned => SharedString::from(station.id.clone()),
            StationVariant::Directory => SharedString::from(format!("directory-{}", station.id)),
        };
        let live = self.playback == Some(StationPlayback::Live);
        let measured = measure::width(
            SharedString::from(format!("station-width-{id}")),
            window,
            cx,
        );
        let narrow = measured.below(style::to_px(rems(36.), window), cx);
        let expanded: Entity<bool> = window.use_keyed_state(
            SharedString::from(format!("streams-expanded-{id}")),
            cx,
            |_, _| false,
        );
        let open = *expanded.read(cx);
        // `p-4 rounded-xl border border-white/8 transition-colors hover:bg-white/10`.
        let (hovered, pointer) = motion::hovered(motion::channel(&id, CARD_HOVER), window, cx);
        let wash = motion::color(
            motion::channel(&id, CARD_WASH),
            style::white(if hovered { style::HOVER } else { 0. }, cx),
            window,
            cx,
        );
        let name_ink = match live {
            true => cx.theme().primary,
            false => cx.theme().foreground,
        };
        let status = match self.playback {
            Some(StationPlayback::Live) => Some(
                Badge::new(t("radio_live"))
                    .tone(BadgeTone::Accent)
                    .size(ChipSize::Medium)
                    .into_any_element(),
            ),
            Some(StationPlayback::Connecting) => Some(
                div()
                    .id(SharedString::from(format!("connecting-{id}")))
                    .flex_shrink_0()
                    .tooltip(tip(t("radio_connecting")))
                    .child(Spinner::new().xsmall().color(cx.theme().warning))
                    .into_any_element(),
            ),
            None => None,
        };
        let card = div()
            .id(id.clone())
            .relative()
            .w_full()
            .p_4()
            .rounded(style::radius_xl())
            .border_1()
            .border_color(style::white(0.08, cx))
            .cursor_pointer()
            .bg(wash)
            .aria_selected(live)
            .on_hover(motion::track(pointer))
            .on_click({
                let (play, first) = (play.clone(), first_stream(&station));
                move |_, window, cx| play(&first, window, cx)
            })
            .child(measured.probe());
        let on_resize = self.on_resize;
        let toggle = {
            let expanded = expanded.clone();
            move |open: bool, window: &mut Window, cx: &mut App| {
                expanded.update(cx, |held, cx| {
                    *held = open;
                    cx.notify();
                });
                if let Some(resize) = &on_resize {
                    resize(window, cx);
                }
            }
        };
        let picker = |expanded: bool| {
            StreamPicker::new(&station)
                .expanded(expanded)
                .on_play({
                    let play = play.clone();
                    move |stream, window, cx| play(stream, window, cx)
                })
                .on_expand(toggle.clone())
        };
        let name = |ink: gpui_kit::Hsla| {
            div()
                .id(SharedString::from(format!("name-{id}")))
                .min_w_0()
                .truncate()
                .tooltip(tip(t(&station.name)))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .child(t(&station.name))
        };
        let description = || {
            div()
                .id(SharedString::from(format!("description-{id}")))
                .flex_1()
                .min_w_0()
                .truncate()
                .tooltip(tip(t(&station.description)))
                .text_xs()
                .text_color(muted)
                .child(t(&station.description))
        };
        let more_streams = |row: gpui_kit::Stateful<gpui_kit::Div>| {
            row.when(open && station.streams.len() > 2, |row| {
                row.child(h_flex().w_full().flex_wrap().gap_2().mt_2p5().children(
                    station.streams.iter().map(|stream| {
                        stream_chip(&station.id, &stream.id, t(&stream.name), play.clone())
                    }),
                ))
            })
        };
        match self.variant {
            StationVariant::Pinned => {
                let unpin = self.on_unpin.map(|unpin| {
                    IconButton::new(SharedString::from(format!("unpin-{id}")), icons::TRASH)
                        .size(px(32.))
                        .glyph(px(14.))
                        .tone(IconTone::Quiet)
                        .tooltip(t("radio_unpin"))
                        .stop_propagation(true)
                        .on_click(move |_, window, cx| unpin(window, cx))
                });
                let header = h_flex()
                    .w_full()
                    .items_center()
                    .gap_4()
                    .child(
                        Cover::new(station.artwork.as_ref())
                            .size(ART)
                            .rounded(style::thumb_radius())
                            .placeholder(icons::RADIO),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(name(name_ink))
                            .children(status),
                    )
                    .when(!narrow, |row| {
                        row.child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_2()
                                .child(description())
                                .children(tags(&station)),
                        )
                        .child(
                            // The width the streams column reserves on the right of a row.
                            div().w(rems(13.75)).flex_shrink_0().child(picker(open)),
                        )
                    })
                    .children(unpin);
                let stacked = v_flex().w_full().gap_2().when(narrow, |column| {
                    column
                        .child(description())
                        .child(div().w_full().child(picker(open)))
                });
                more_streams(card.flex().flex_col().child(header).child(stacked)).into_any_element()
            }
            StationVariant::Directory => {
                let pinned = self.pinned;
                let on_pin = self.on_pin;
                // The pin's answer is a round trip away, so the check mark lights as it arrives.
                let pin_tint = motion::color(
                    SharedString::from(format!("pin-tint-{}", station.id)),
                    if pinned {
                        cx.theme().success
                    } else {
                        style::slate_400(cx)
                    },
                    window,
                    cx,
                );
                let row = h_flex()
                    .w_full()
                    .items_start()
                    .gap_4()
                    .child(
                        Cover::new(station.artwork.as_ref())
                            .size(ART)
                            .rounded(style::thumb_radius())
                            .placeholder(icons::RADIO),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .min_w_0()
                                    .child(name(name_ink))
                                    .children(status),
                            )
                            .child(description())
                            .when(!narrow, |column| {
                                column.child(h_flex().gap_2().mt_2().children(tags(&station)))
                            })
                            .when(narrow, |column| {
                                column.child(div().w_full().mt_2().child(picker(open)))
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("pin-{}", station.id)))
                            .custom(style::quiet_button(pin_tint, cx))
                            .rounded(px(999.))
                            .with_size(px(36.))
                            .when(phone::is_touch(cx), |pin| pin.size(phone::TOUCH_TARGET))
                            .icon(
                                icons::icon(if pinned { icons::CHECK } else { icons::PLUS })
                                    .xsmall(),
                            )
                            .tooltip(match pinned {
                                true => t("radio_unpin"),
                                false => t("radio_pin"),
                            })
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                if let Some(pin) = &on_pin {
                                    pin(window, cx);
                                }
                            }),
                    )
                    .when(!narrow, |row| {
                        row.child(div().flex_shrink_0().child(picker(open)))
                    });
                more_streams(card.flex().flex_col().child(row)).into_any_element()
            }
        }
    }
}
