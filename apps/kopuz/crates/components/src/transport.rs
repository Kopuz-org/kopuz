//! Shuffle, previous, play, next and repeat, each keying its own hover.

use std::rc::Rc;

use api::LoopMode;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, Context, FontWeight, Hsla, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, Styled as _, Window, div, px, relative,
};

use crate::cover_overlay::PlayState;
use crate::format::{t, t_with};
use crate::icon_button::{IconButton, IconTone};
use crate::menu_button::{MenuButton, MenuVariant};
use crate::menus::Menu;
use store::SleepAfter;

const SLEEP_MINUTES: [u64; 5] = [5, 15, 30, 45, 60];
const SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

fn speed_value(speed: f32) -> SharedString {
    SharedString::from(format!("{speed}×"))
}

fn speed_label(speed: f32) -> SharedString {
    match (speed - 1.).abs() < 0.01 {
        true => t("playback_speed"),
        false => SharedString::from(format!("{} · {}", t("playback_speed"), speed_value(speed))),
    }
}
use crate::{icons, motion, style};

/// The channel the play button keeps its glyph swap under.
const GLYPH_SWAP: u64 = 30;

// Lucide names the shared icon set has no constant for yet.
const TIMER: &str = "icons/timer.svg";
const GAUGE: &str = "icons/gauge.svg";

// `text-[9px] leading-none`: the "1" over a repeat-one button.
const BADGE_TEXT: Pixels = px(9.);

type Press = Rc<dyn Fn(&mut Window, &mut App)>;
type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How big one surface draws the transport.
#[derive(Debug, Clone, Copy)]
pub struct TransportMetrics {
    pub side: Pixels,
    pub step: Pixels,
    pub play: Pixels,
    pub side_glyph: Pixels,
    pub step_glyph: Pixels,
    pub play_glyph: Pixels,
    pub gap: Pixels,
}

impl TransportMetrics {
    /// The bar's, and the mini window's: small enough to sit under a 96px bar.
    pub const COMPACT: Self = Self {
        side: px(36.),
        step: px(40.),
        play: px(40.),
        side_glyph: px(14.),
        step_glyph: px(20.),
        // The Dioxus bar drew this smaller and let a solid glyph carry the weight; outlines need the size.
        play_glyph: px(22.),
        gap: px(8.),
    };

    /// The sheet's: the one surface with room for a real transport.
    pub const HERO: Self = Self {
        side: px(44.),
        step: px(56.),
        play: px(64.),
        side_glyph: px(18.),
        step_glyph: px(26.),
        play_glyph: px(28.),
        gap: px(16.),
    };

    /// Every measure multiplied by `scale`, for a surface the person has made larger or smaller.
    pub fn scaled(self, scale: f32) -> Self {
        Self {
            side: self.side * scale,
            step: self.step * scale,
            play: self.play * scale,
            side_glyph: self.side_glyph * scale,
            step_glyph: self.step_glyph * scale,
            play_glyph: self.play_glyph * scale,
            gap: self.gap * scale,
        }
    }
}

/// Play or pause: a round glyph in a transport, or a labelled pill on a card.
#[derive(IntoElement)]
pub struct PlayPauseButton {
    id: SharedString,
    playing: bool,
    size: Pixels,
    glyph: Pixels,
    pill: bool,
    disabled: bool,
    stop: bool,
    click: Option<Click>,
    loading: bool,
    floating: bool,
    filled: bool,
    soft: bool,
}

impl PlayPauseButton {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            playing: false,
            size: px(40.),
            glyph: px(22.),
            pill: false,
            disabled: false,
            stop: false,
            click: None,
            loading: false,
            floating: false,
            filled: false,
            soft: false,
        }
    }

    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    pub fn size(mut self, size: Pixels, glyph: Pixels) -> Self {
        self.size = size;
        self.glyph = glyph;
        self
    }

    /// Draw it as the inverted pill with its word beside the glyph.
    pub fn pill(mut self, pill: bool) -> Self {
        self.pill = pill;
        self
    }

    /// The accent button over a cover's corner, which shows `state` and is no click on the card under it.
    pub fn cover(mut self, state: PlayState) -> Self {
        self.playing = state == PlayState::Playing;
        self.loading = state == PlayState::Loading;
        self.floating = true;
        self.size = px(40.);
        self.glyph = px(14.);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A filled accent circle whatever the skin, for a surface where play is the one thing to find.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// A `bg-white/10` circle instead, quieter than the accent; it outranks `filled` and the skin's shape.
    pub fn soft(mut self, soft: bool) -> Self {
        self.soft = soft;
        self
    }

    /// Keep the press from reaching what the button sits on, such as a card that would open.
    pub fn stop_propagation(mut self, stop: bool) -> Self {
        self.stop = stop;
        self
    }

    pub fn on_click(
        mut self,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some(Rc::new(click));
        self
    }
}

/// Which glyph a play button last drew, and its crossfade to the one it draws now.
struct GlyphSwap {
    playing: bool,
    fade: motion::Fade,
}

/// How far the play/pause glyph is through a swap: `Some(shown)` while it crossfades.
fn glyph_swap(id: &SharedString, playing: bool, window: &mut Window, cx: &mut App) -> Option<f32> {
    let state = window.use_keyed_state(motion::channel(id, GLYPH_SWAP), cx, |_, _| GlyphSwap {
        playing,
        fade: motion::Fade::shown(),
    });
    let (swap, shown) = state.update(cx, |swap, cx| {
        if swap.playing != playing {
            swap.playing = playing;
            swap.fade = motion::Fade::hidden();
        }
        let shown = swap.fade.sample(true, motion::GLYPH, window, cx);
        (shown < 1., shown)
    });
    swap.then_some(shown)
}

impl RenderOnce for PlayPauseButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let glyph = match self.playing {
            true => icons::PAUSE,
            false => icons::PLAY,
        };
        let was = match self.playing {
            true => icons::PLAY,
            false => icons::PAUSE,
        };
        let swap = glyph_swap(&self.id, self.playing, window, cx);
        let word = t(if self.playing { "pause" } else { "play" });
        let click = self.click;
        if self.pill {
            let stop = self.stop;
            return style::inverted(Button::new(self.id), cx)
                .h_11()
                .px_6()
                .rounded_full()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .icon(icons::icon(glyph))
                .label(word)
                .disabled(self.disabled)
                .when_some(click, |button, click| {
                    button.on_click(move |event, window, cx| {
                        if stop {
                            cx.stop_propagation();
                        }
                        click(event, window, cx);
                    })
                })
                .into_any_element();
        }
        if self.floating {
            return IconButton::new(self.id, glyph)
                .when_some(swap, |button, shown| button.swap_from(was, shown))
                .size(self.size)
                .glyph(self.glyph)
                .tone(IconTone::Accent)
                .shadow(true)
                .loading(self.loading)
                .stop_propagation(true)
                .when_some(click, |button, click| {
                    button.on_click(move |event, window, cx| click(event, window, cx))
                })
                .into_any_element();
        }
        // Material 3 Expressive morphs play/pause between a full circle/pill (paused) and a wide rounded square (playing).
        let soft = self.soft;
        let base_shape = style::chrome().play_shape.filter(|_| !self.filled && !soft);
        let shape = base_shape.map(|shape| {
            if self.playing {
                shape
            } else {
                crate::skin::PlayShape {
                    width: 1.0,
                    corner: 0.5,
                }
            }
        });
        let fill = (self.filled || shape.is_some()) && !soft;
        let material = crate::skin::material();
        IconButton::new(self.id, glyph)
            .when_some(swap, |button, shown| button.swap_from(was, shown))
            .size(self.size)
            .glyph(self.glyph)
            .tone(match (soft, fill) {
                (true, _) => IconTone::Soft,
                (false, true) => IconTone::Accent,
                (false, false) => IconTone::Quiet,
            })
            .shape(shape)
            .lit(!fill && !soft)
            .mark(false)
            .when(!fill && !soft, |button| {
                button.accent(cx.theme().foreground)
            })
            .when(fill, |button| {
                button.accent(motion::accent(
                    theme::Surface::Chrome,
                    cx.theme().primary,
                    window,
                    cx,
                ))
            })
            .disabled(self.disabled)
            .stop_propagation(self.stop)
            .tooltip(word)
            .when_some(click, |button, click| {
                button.on_click(move |event, window, cx| {
                    if material {
                        theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                    }
                    click(event, window, cx);
                })
            })
            .into_any_element()
    }
}

/// Repeat, lit once it is on, with a "1" over it when it repeats the one track.
#[derive(IntoElement)]
pub struct RepeatButton {
    id: SharedString,
    mode: LoopMode,
    size: Pixels,
    glyph: Pixels,
    click: Option<Press>,
}

impl RepeatButton {
    pub fn new(id: impl Into<SharedString>, mode: LoopMode) -> Self {
        Self {
            id: id.into(),
            mode,
            size: px(36.),
            glyph: px(14.),
            click: None,
        }
    }

    pub fn size(mut self, size: Pixels, glyph: Pixels) -> Self {
        self.size = size;
        self.glyph = glyph;
        self
    }

    pub fn on_click(mut self, click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Rc::new(click));
        self
    }
}

impl RenderOnce for RepeatButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let accent = motion::accent(theme::Surface::Chrome, cx.theme().primary, window, cx);
        let repeating = self.mode != LoopMode::None;
        let tip = match self.mode {
            LoopMode::None => t("repeat_off"),
            LoopMode::Queue => t("repeat_queue"),
            LoopMode::Track => t("repeat_track"),
        };
        let click = self.click;
        div()
            .relative()
            .flex()
            .flex_shrink_0()
            .child(
                IconButton::new(self.id, icons::REPEAT)
                    .size(self.size)
                    .glyph(self.glyph)
                    .toggled(repeating)
                    .mark(self.mode != LoopMode::Track)
                    .accent(accent)
                    .tooltip(tip)
                    .when_some(click, |button, click| {
                        button.on_click(move |_, window, cx| click(window, cx))
                    }),
            )
            .when(self.mode == LoopMode::Track, |wrapper| {
                let badge_ink = match crate::skin::material() {
                    true => theme::m3(cx).with_accent(accent).on_secondary_container,
                    false => accent,
                };
                wrapper.child(
                    div()
                        .absolute()
                        .bottom(px(2.))
                        .left_0()
                        .right_0()
                        .text_center()
                        .text_size(BADGE_TEXT)
                        .line_height(relative(1.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(badge_ink)
                        .child("1"),
                )
            })
    }
}

/// Shuffle, previous, play, next and repeat; the side toggles are the preferences' to draw.
#[derive(IntoElement)]
pub struct Transport {
    id: SharedString,
    metrics: TransportMetrics,
    sides: bool,
    balanced: bool,
    filled: bool,
    soft: bool,
    playing: bool,
    loaded: bool,
    shuffle: Option<bool>,
    repeat: Option<LoopMode>,
    toggle: Option<Press>,
    previous: Option<Press>,
    next: Option<Press>,
    on_shuffle: Option<Press>,
    on_repeat: Option<Press>,
}

impl Transport {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            metrics: TransportMetrics::COMPACT,
            sides: false,
            balanced: false,
            filled: false,
            soft: false,
            playing: false,
            loaded: false,
            shuffle: None,
            repeat: None,
            toggle: None,
            previous: None,
            next: None,
            on_shuffle: None,
            on_repeat: None,
        }
    }

    pub fn metrics(mut self, metrics: TransportMetrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Draw the optional side toggles at all; off leaves previous, play and next alone.
    pub fn sides(mut self, sides: bool) -> Self {
        self.sides = sides;
        self
    }

    /// Hold a blank where a side toggle is left out, so play stays centred under a column.
    pub fn balanced(mut self, balanced: bool) -> Self {
        self.balanced = balanced;
        self
    }

    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    /// Draw play as a filled accent circle; see [`PlayPauseButton::filled`].
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// Draw play as a soft wash; see [`PlayPauseButton::soft`].
    pub fn soft(mut self, soft: bool) -> Self {
        self.soft = soft;
        self
    }

    /// Whether a track is loaded; without one the three main buttons are disabled.
    pub fn loaded(mut self, loaded: bool) -> Self {
        self.loaded = loaded;
        self
    }

    /// The shuffle toggle, with whether it is on; `None` is a preference that leaves it out.
    pub fn shuffle(mut self, shuffle: Option<bool>) -> Self {
        self.shuffle = shuffle;
        self
    }

    /// The repeat toggle, with its mode; `None` is a preference that leaves it out.
    pub fn repeat(mut self, repeat: Option<LoopMode>) -> Self {
        self.repeat = repeat;
        self
    }

    pub fn on_toggle(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.toggle = Some(Rc::new(press));
        self
    }

    pub fn on_previous(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.previous = Some(Rc::new(press));
        self
    }

    pub fn on_next(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.next = Some(Rc::new(press));
        self
    }

    pub fn on_shuffle(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_shuffle = Some(Rc::new(press));
        self
    }

    pub fn on_repeat(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_repeat = Some(Rc::new(press));
        self
    }
}

fn press(press: Option<Press>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        if let Some(press) = &press {
            press(window, cx);
        }
    }
}

impl RenderOnce for Transport {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let metrics = self.metrics;
        let id = self.id;
        let accent = motion::accent(theme::Surface::Chrome, cx.theme().primary, window, cx);
        let key = |name: &str| SharedString::from(format!("{id}-{name}"));
        let shuffle = self.shuffle.filter(|_| self.sides);
        let repeat = self.repeat.filter(|_| self.sides);
        let material = crate::skin::material();
        let expressive_steps = material && metrics.play >= px(56.);
        let step = |name: &str, glyph: &'static str, tip: &'static str, handler: Option<Press>| {
            IconButton::new(key(name), glyph)
                .size(metrics.step)
                .glyph(metrics.step_glyph)
                .tone(if expressive_steps {
                    IconTone::Soft
                } else {
                    IconTone::Quiet
                })
                .disabled(!self.loaded)
                .tooltip(t(tip))
                .on_click(move |event, window, cx| {
                    if material {
                        theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                    }
                    if let Some(handler) = &handler {
                        handler(window, cx);
                    }
                    let _ = event;
                })
        };

        gpui_kit::component::h_flex()
            .gap(metrics.gap)
            .items_center()
            .when(
                self.balanced && shuffle.is_none() && repeat.is_some(),
                |row| row.child(div().w(metrics.side).flex_shrink_0()),
            )
            .children(shuffle.map(|on| {
                let on_shuffle = self.on_shuffle;
                IconButton::new(key("shuffle"), icons::SHUFFLE)
                    .size(metrics.side)
                    .glyph(metrics.side_glyph)
                    .toggled(on)
                    .accent(accent)
                    .tooltip(t(if on { "shuffle_on" } else { "shuffle_off" }))
                    .on_click(move |_, window, cx| {
                        if material {
                            theme::mobile::haptic(theme::mobile::Haptic::SegmentTick, cx);
                        }
                        if let Some(handler) = &on_shuffle {
                            handler(window, cx);
                        }
                    })
            }))
            .child(step(
                "previous",
                icons::SKIP_BACK,
                "previous_track",
                self.previous,
            ))
            .child(
                PlayPauseButton::new(key("play-pause"))
                    .playing(self.playing)
                    .size(metrics.play, metrics.play_glyph)
                    .filled(self.filled)
                    .soft(self.soft)
                    .disabled(!self.loaded)
                    .on_click(press(self.toggle)),
            )
            .child(step("next", icons::SKIP_FORWARD, "next_track", self.next))
            .children(repeat.map(|mode| {
                let on_repeat = self.on_repeat;
                RepeatButton::new(key("repeat"), mode)
                    .size(metrics.side, metrics.side_glyph)
                    .on_click(move |window, cx| {
                        if material {
                            theme::mobile::haptic(theme::mobile::Haptic::SegmentTick, cx);
                        }
                        if let Some(on_repeat) = &on_repeat {
                            on_repeat(window, cx);
                        }
                    })
            }))
            .when(
                self.balanced && repeat.is_none() && shuffle.is_some(),
                |row| row.child(div().w(metrics.side).flex_shrink_0()),
            )
    }
}

/// The overflow beside the transport: where a sleep timer and a playback speed will live.
#[derive(IntoElement)]
pub struct TransportOverflow {
    id: SharedString,
    size: Pixels,
    glyph: Pixels,
}

impl TransportOverflow {
    pub fn new(id: impl Into<SharedString>, size: Pixels, glyph: Pixels) -> Self {
        Self {
            id: id.into(),
            size,
            glyph,
        }
    }
}

/// The sleep timer, the other display and the playback speed, as one labelled group of a menu.
pub fn playback_extras(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let timer = store::SleepTimer::global(cx).read(cx);
    let armed = timer.armed();
    let title = match timer.remaining() {
        Some(left) => t_with(
            "sleep_timer_left",
            &[("minutes", left.as_secs().div_ceil(60).into())],
        ),
        None if armed == Some(SleepAfter::EndOfTrack) => t("sleep_timer_end_of_track"),
        None => t("sleep_timer"),
    };
    menu.label(t("playback_extras"))
        .submenu_with_icon(
            Some(icons::icon(TIMER)),
            title,
            window,
            cx,
            move |menu, _, cx| {
                let armed = store::SleepTimer::global(cx).read(cx).armed();
                let choice = |label: SharedString, after: Option<SleepAfter>| {
                    PopupMenuItem::new(label)
                        .checked(armed == after)
                        .on_click(move |_, _, cx| {
                            store::SleepTimer::global(cx)
                                .update(cx, |timer, cx| timer.set(after, cx));
                        })
                };
                SLEEP_MINUTES
                    .iter()
                    .fold(
                        menu.item(choice(t("sleep_timer_off"), None)),
                        |menu, minutes| {
                            menu.item(choice(
                                t_with("sleep_timer_minutes", &[("count", (*minutes).into())]),
                                Some(SleepAfter::Minutes(*minutes)),
                            ))
                        },
                    )
                    .item(choice(
                        t("sleep_timer_end_of_track"),
                        Some(SleepAfter::EndOfTrack),
                    ))
            },
        )
        .when(cx.displays().len() > 1, |menu| {
            menu.item(
                PopupMenuItem::new(t("player_on_other_display"))
                    .icon(icons::icon(icons::EXPAND))
                    .on_click(|_, _, cx| store::toggle_stage(cx)),
            )
        })
        .submenu_with_icon(
            Some(icons::icon(GAUGE)),
            speed_label(store::PlayerModel::global(cx).read(cx).speed()),
            window,
            cx,
            |menu, _, cx| {
                let now = store::PlayerModel::global(cx).read(cx).speed();
                SPEEDS.iter().fold(menu, |menu, speed| {
                    let speed = *speed;
                    menu.item(
                        PopupMenuItem::new(speed_value(speed))
                            .checked((now - speed).abs() < 0.01)
                            .on_click(move |_, _, cx| {
                                store::PlayerModel::global(cx)
                                    .update(cx, |player, cx| player.set_speed(speed, cx));
                            }),
                    )
                })
            },
        )
}

impl RenderOnce for TransportOverflow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let menu: Menu = Rc::new(playback_extras);
        MenuButton::new(self.id, menu).variant(MenuVariant::Icon {
            size: self.size,
            glyph: self.glyph,
            tone: IconTone::default(),
        })
    }
}

/// The colour a lit control wears, for a surface drawing its own beside the transport.
pub fn lit_accent(window: &mut Window, cx: &mut App) -> Hsla {
    motion::accent(theme::Surface::Chrome, cx.theme().primary, window, cx)
}
