//! The settings card and the rows inside it, as `docs/STYLING.md` maps `.settings-section`.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, FontWeight, Global, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Rems, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, Toggled, Window, div, px, rems,
};
use store::layout::Ordered;
use store::{Layout, LayoutModel, SettingsFilter};

use crate::bidi::wrapped;
use crate::format::t;
use crate::icon_button::{IconButton, IconTone};
use crate::thin_slider::{self, KeyStep};
use crate::{ThinSlider, focus, icons, measure, motion, phone, skin, style};

/// Mark one row by its title; the next jump, or typing in the filter, replaces it.
pub fn set_highlight(title: Option<SharedString>, cx: &mut App) {
    SettingsFilter::global(cx).update(cx, |filter, cx| filter.set_highlight(title, cx));
}

/// Which row is marked, if any.
pub fn highlighted(cx: &App) -> Option<SharedString> {
    SettingsFilter::global(cx).read(cx).highlight().cloned()
}

/// Filter every settings row by `query`; an empty one puts them all back.
pub fn set_query(query: &str, cx: &mut App) {
    SettingsFilter::global(cx).update(cx, |filter, cx| filter.set_query(query, cx));
}

/// What Settings is filtering by, lowercased, or nothing when the box is empty.
pub fn query(cx: &App) -> Option<SharedString> {
    SettingsFilter::global(cx).read(cx).query().cloned()
}

/// Whether a row carrying this text survives the filter. Everything survives an empty box.
pub fn matches(fields: &[&str], cx: &App) -> bool {
    SettingsFilter::global(cx).read(cx).matches(fields)
}

/// True only once a filtered pass has drawn: before that, an empty page means "not drawn yet".
pub fn nothing_matched(cx: &App) -> bool {
    SettingsFilter::global(cx).read(cx).nothing_matched()
}

/// Rows were drawn after `nothing_matched` was asked, so its answer may be out of date.
pub fn is_misjudged(cx: &App) -> bool {
    SettingsFilter::global(cx).read(cx).is_misjudged()
}

/// Content that is not a searchable row, so a filtered page leaves it out.
pub fn when_unfiltered<E: IntoElement>(element: E, cx: &App) -> Option<E> {
    query(cx).is_none().then_some(element)
}

/// Remember a searchable line, so "nothing matched" can tell itself from "nothing drawn yet".
fn note(text: &SharedString, cx: &App) {
    SettingsFilter::global(cx).read(cx).note(text);
}

/// Whether something said as `lines` survives the filter, counted as one of the page's searchable things.
pub fn finds(lines: &[SharedString], cx: &App) -> bool {
    lines.iter().for_each(|line| note(line, cx));
    let lines: Vec<&str> = lines.iter().map(SharedString::as_ref).collect();
    matches(&lines, cx)
}

/// A column of sections. A search empties most of them, so there each one drawn spaces itself instead.
pub fn sections(cx: &App) -> Div {
    v_flex()
        .w_full()
        .when(query(cx).is_none(), |column| column.gap_4().pb_4())
}

/// `w-55`, the width every enumerated setting's trigger shares.
pub fn select_width() -> Rems {
    rems(13.75)
}

/// `w-40`, the track every settings slider is drawn at.
fn slider_width() -> Rems {
    rems(10.)
}

/// `text-white/80`, what a slider's value reads in.
pub const READOUT: f32 = 0.80;

/// A control a managed settings file can pin; locking only ever adds to what the control already had.
pub trait Lockable {
    fn lock(self, locked: bool) -> Self;
}

type Write<T> = Rc<dyn Fn(T, &mut App)>;

/// One control for every enumerated setting: a fixed-width trigger dropping its options, the current one checked.
#[derive(IntoElement)]
pub struct Choice<T: Clone + PartialEq + 'static> {
    id: ElementId,
    current: T,
    options: Vec<(T, SharedString)>,
    locked: bool,
    fill: bool,
    write: Option<Write<T>>,
}

impl<T: Clone + PartialEq + 'static> Choice<T> {
    pub fn new(id: impl Into<ElementId>, current: T, options: Vec<(T, SharedString)>) -> Self {
        Self {
            id: id.into(),
            current,
            options,
            locked: false,
            fill: false,
            write: None,
        }
    }

    /// Every value of a fixed set, each named by `label`.
    pub fn listed(
        id: impl Into<ElementId>,
        current: T,
        values: impl IntoIterator<Item = T>,
        label: impl Fn(T) -> SharedString,
    ) -> Self {
        let options = values
            .into_iter()
            .map(|value| (value.clone(), label(value)))
            .collect();
        Self::new(id, current, options)
    }

    /// Stretch across the space it is given instead of the shared fixed width.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Where a pick is stored, such as a config key's writer or a layout field.
    pub fn on_change(mut self, write: impl Fn(T, &mut App) + 'static) -> Self {
        self.write = Some(Rc::new(write));
        self
    }
}

/// A [`Choice`] in one call: its id, the current value, every option, and where a pick goes.
pub fn choice<T: Clone + PartialEq + 'static>(
    id: impl Into<ElementId>,
    current: &T,
    options: Vec<(T, SharedString)>,
    write: impl Fn(T, &mut App) + 'static,
) -> Choice<T> {
    Choice::new(id, current.clone(), options).on_change(write)
}

impl<T: Clone + PartialEq + 'static> Lockable for Choice<T> {
    fn lock(mut self, locked: bool) -> Self {
        self.locked |= locked;
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Choice<T> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let label = self
            .options
            .iter()
            .find(|(value, _)| *value == self.current)
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| t("choose"));
        let compact = phone::is_compact(cx);
        let trigger = Button::new(self.id)
            .outline()
            .justify_between()
            .accessibility_label(label.clone())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .map(|value| match compact {
                        true => value.text_size(phone::BODY),
                        false => value.text_sm(),
                    })
                    .child(label),
            )
            .map(|trigger| match (self.fill, compact) {
                (true, false) => trigger.flex_1(),
                (false, false) => trigger.w(select_width()),
                (_, true) => trigger.w_full().min_h(phone::TOUCH_TARGET),
            });
        // A disabled trigger still opens its dropdown, so a locked one gets none.
        if self.locked {
            return trigger.disabled(true).into_any_element();
        }
        let (current, options, write) = (self.current, self.options, self.write);
        trigger
            .icon(icons::icon(icons::CHEVRON_DOWN))
            .dropdown_menu(move |mut menu, _, _| {
                for (value, label) in &options {
                    let item = PopupMenuItem::new(label.clone()).checked(*value == current);
                    menu = menu.item(match write.clone() {
                        Some(write) => {
                            let value = value.clone();
                            item.on_click(move |_, _, cx| write(value.clone(), cx))
                        }
                        None => item,
                    });
                }
                menu
            })
            .into_any_element()
    }
}

/// A slider with its value read out beside it, the way every numeric setting reads.
#[derive(IntoElement)]
pub struct SliderRow {
    state: Entity<SliderState>,
    readout: Option<Rc<dyn Fn(f32) -> SharedString>>,
    locked: bool,
    fill: bool,
    label: Option<SharedString>,
    steppers: bool,
}

impl SliderRow {
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            readout: None,
            locked: false,
            fill: false,
            label: None,
            steppers: true,
        }
    }

    /// The name a screen reader announces for the slider.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The `−`/`+` buttons either side of the track; on by default.
    pub fn steppers(mut self, on: bool) -> Self {
        self.steppers = on;
        self
    }

    /// How the slider's current value reads beside it.
    pub fn readout(mut self, format: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.readout = Some(Rc::new(format));
        self
    }

    /// Stretch across the space it is given instead of the shared fixed track.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }
}

impl Lockable for SliderRow {
    fn lock(mut self, locked: bool) -> Self {
        self.locked |= locked;
        self
    }
}

impl RenderOnce for SliderRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (value, filled, min, max) = {
            let state = self.state.read(cx);
            let value = state.value().end();
            let span = state.max_value() - state.min_value();
            let filled = match span > 0. {
                true => (value - state.min_value()) / span,
                false => 0.,
            };
            (value, filled, state.min_value(), state.max_value())
        };
        let fill = self.fill || phone::is_compact(cx);
        let key = SharedString::from(format!("setting-slider-{}", self.state.entity_id()));
        let inner = match skin::material() || phone::is_touch(cx) {
            true => ThinSlider::new(key.clone(), &self.state)
                .filled(filled)
                .disabled(self.locked)
                .focusable(false)
                .into_any_element(),
            false => Slider::new(&self.state)
                .disabled(self.locked)
                .into_any_element(),
        };
        let track = thin_slider::focusable(
            div()
                .id(key.clone())
                .map(|track| match fill {
                    true => track.flex_1(),
                    false => track.w(slider_width()),
                })
                .child(inner),
            &key,
            &self.state,
            self.label.clone(),
            self.locked,
            window,
            cx,
        );
        let stepper =
            |name: &str, glyph: &'static str, tip: &'static str, delta: f32, off: bool| {
                let state = self.state.clone();
                IconButton::new(SharedString::from(format!("{key}-{name}")), glyph)
                    .size(style::chrome().tool_button)
                    .glyph(px(14.))
                    .tone(IconTone::Quiet)
                    .tooltip(t(tip))
                    .disabled(self.locked || off)
                    .on_click(move |_, window, cx| {
                        thin_slider::step(&state, KeyStep::By(delta), window, cx)
                    })
            };
        h_flex()
            .gap_3()
            .items_center()
            .map(|row| match fill {
                true => row.flex_1().min_w_0(),
                false => row.min_w(select_width()),
            })
            .when(self.steppers, |row| {
                row.child(stepper(
                    "down",
                    icons::CHEVRON_LEFT,
                    "step_down",
                    -1.,
                    value <= min,
                ))
            })
            .child(track)
            .when(self.steppers, |row| {
                row.child(stepper(
                    "up",
                    icons::CHEVRON_RIGHT,
                    "step_up",
                    1.,
                    value >= max,
                ))
            })
            .when_some(self.readout, |row, format| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .w_16()
                        .text_xs()
                        .text_right()
                        .text_color(style::white(READOUT, cx))
                        .child(format(value)),
                )
            })
    }
}

/// A slider's state over `min..=max` in `step`s, starting at `value`.
pub fn slider_state(min: f32, max: f32, step: f32, value: f32) -> SliderState {
    SliderState::new()
        .min(min)
        .max(max)
        .step(step)
        .default_value(value)
}

/// Write a settings slider's value as it moves, rounded to the whole units every such slider steps in.
pub fn on_slider_change<V: 'static>(
    state: &Entity<SliderState>,
    cx: &mut gpui_kit::Context<V>,
    write: impl Fn(f32, &mut App) + 'static,
) -> gpui_kit::Subscription {
    cx.subscribe(state, move |_, _, event: &SliderEvent, cx| {
        if let SliderEvent::Change(value) = event {
            write(value.end().round(), cx);
        }
    })
}

/// Move a slider to a value it is told from outside, leaving it be when it is already there.
pub fn set_slider(state: &Entity<SliderState>, value: f32, window: &mut Window, cx: &mut App) {
    if (state.read(cx).value().end() - value).abs() < f32::EPSILON {
        return;
    }
    state.update(cx, |state, cx| state.set_value(value, window, cx));
}

/// The offered step a saved value reads as, so a hand-edited or dragged one still lights an option.
pub fn nearest(steps: &[f32], value: f32) -> Option<f32> {
    steps.iter().copied().min_by(|a, b| {
        (a - value)
            .abs()
            .partial_cmp(&(b - value).abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// A boolean setting's row; `write` stores the answer wherever that setting lives.
pub fn toggle_row(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    on: bool,
    write: impl Fn(bool, &mut App) + 'static,
) -> SettingRow {
    let title = title.into();
    SettingRow::new(title.clone()).setting(
        Toggle::new(id)
            .label(title)
            .enabled(on)
            .on_change(move |on, _, cx| write(*on, cx)),
    )
}

/// One name of a reorderable list: steps past its neighbours, and a toggle that shows or hides it.
pub fn order_row<L: Ordered + 'static>(
    prefix: &'static str,
    name: &'static str,
    title: impl Into<SharedString>,
    list: &L,
    field: fn(&mut Layout) -> &mut L,
    cx: &App,
) -> SettingRow {
    let shown = list.shows(name);
    let order = list.visible();
    let at = order.iter().position(|held| *held == name);
    let first = at == Some(0);
    let last = at.is_some_and(|at| at + 1 == order.len());
    let step = |delta: isize, glyph: &'static str, enabled: bool| {
        phone::touch_height(
            Button::new(SharedString::from(format!("{prefix}-move-{name}-{delta}")))
                .small()
                .custom(style::quiet_button(style::slate_400(cx), cx))
                .icon(icons::icon(glyph))
                .disabled(!enabled)
                .on_click(move |_, _, cx| {
                    LayoutModel::edit(cx, |layout| field(layout).step(name, delta))
                }),
            cx,
        )
    };
    SettingRow::new(title).control(
        h_flex()
            .gap_1()
            .items_center()
            .child(step(-1, icons::CHEVRON_UP, shown && !first))
            .child(step(1, icons::CHEVRON_DOWN, shown && !last))
            .child(
                Toggle::new(SharedString::from(format!("{prefix}-shows-{name}")))
                    .enabled(shown)
                    .on_change(move |on, _, cx| {
                        let on = *on;
                        LayoutModel::edit(cx, |layout| field(layout).show(name, on));
                    }),
            ),
    )
}

/// `.settings-section`: `border-white/11` over `bg-black/78`.
const CARD_BORDER: f32 = 0.11;
const CARD_BG: f32 = 0.78;
/// `.settings-section-header`: `bg-black/58`, lifting to `bg-white/7` under the pointer.
const HEADER_BG: f32 = 0.58;
const HEADER_HOVER: f32 = 0.07;
/// `divide-white/[0.07]` between rows.
const DIVIDER: f32 = 0.07;
/// `bg-white/2.5` on every second row.
const STRIPE: f32 = 0.025;
/// `text-white/65` on the section heading.
const HEADING: f32 = 0.65;
/// `opacity-50` on a locked row's control.
const LOCKED_OPACITY: f32 = 0.50;
/// The switch track, desktop: 40×24, the size R5 asks of a boolean.
const TRACK: (f32, f32) = (40., 24.);
/// The thumb's diameter.
const THUMB: f32 = 18.;
/// The gap the thumb keeps from the track's edge.
const THUMB_GAP: f32 = 3.;
/// The accent wash the palette leaves on the row it sent someone to.
const MARKED: f32 = 0.14;

/// What a row titled `title` rests on: the mark while it carries one, else the pointer's lift.
pub(crate) fn wash(title: &SharedString, over: bool, cx: &App) -> Hsla {
    match highlighted(cx).is_some_and(|held| held == *title) {
        true => style::accent(MARKED, cx),
        false => style::white(if over { style::RAISED } else { 0. }, cx),
    }
}

/// Settings cards and the category rail share a translucent theme surface over ambient light.
pub fn panel_background(opacity: f32, cx: &App) -> Hsla {
    if has_transparent_window(cx) {
        cx.theme().popover.opacity(opacity * 0.40)
    } else if theme::ambient(cx).is_some() {
        cx.theme().popover.opacity(opacity * 0.6)
    } else {
        style::black(opacity, cx)
    }
}

fn has_transparent_window(cx: &App) -> bool {
    store::layout(cx).interface.window_backdrop != store::layout::WindowBackdrop::Opaque
}

/// `min-h-[3.25rem]`, the height a settings row never goes under.
pub fn row_height() -> Rems {
    rems(3.25)
}

/// `prefix` over a domain key: one stable channel per row, per section, per toggle half.
fn scoped(prefix: &'static str, key: &SharedString) -> ElementId {
    (ElementId::from(prefix), key.clone()).into()
}

/// A titled group of rows: the card the Dioxus settings page draws one category on.
pub fn section(title: impl Into<SharedString>) -> Section {
    Section {
        title: title.into(),
        rows: Vec::new(),
        opaque: false,
    }
}

#[derive(IntoElement)]
pub struct Section {
    title: SharedString,
    rows: Vec<AnyElement>,
    opaque: bool,
}

impl Section {
    /// Its contents are cards, not searchable rows, so the filter can only go by this title.
    pub fn opaque(mut self) -> Self {
        self.opaque = true;
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        note(&self.title, cx);
        if query(cx).is_some() {
            let named = matches(&[self.title.as_str()], cx);
            let keep = if self.opaque {
                named
            } else {
                !self.rows.is_empty()
            };
            if !keep {
                return div().into_any_element();
            }
        }
        let searching = query(cx).is_some();
        let open = window.use_keyed_state(scoped("section-open", &self.title), cx, |_, _| true);
        // A filtered pass must not leave a match hidden inside a section that was collapsed earlier.
        let expanded = searching || *open.read(cx);
        let last = self.rows.len().saturating_sub(1);
        let (over, hovered) = motion::hovered(scoped("section-hover", &self.title), window, cx);
        let header_target = if over {
            style::white(HEADER_HOVER, cx)
        } else if theme::ambient(cx).is_some() {
            style::white(STRIPE, cx)
        } else {
            style::black(HEADER_BG, cx)
        };
        let header_bg = motion::color(
            scoped("section-header", &self.title),
            header_target,
            window,
            cx,
        );
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(style::radius_xl())
            .border_1()
            .border_color(style::white(CARD_BORDER, cx))
            .bg(panel_background(CARD_BG, cx))
            // GPUI paints a shadow under the whole card, where it greys one the light shines through.
            .when(
                !has_transparent_window(cx) && theme::ambient(cx).is_none(),
                |card| card.shadow_lg(),
            )
            .when(searching, |card| card.mb_4())
            .child(
                div()
                    .id(scoped("section-frame", &self.title))
                    .w_full()
                    .bg(header_bg)
                    .on_hover(motion::track(hovered))
                    .aria_expanded(expanded)
                    .child(focus::quiet(
                        Button::new(scoped("section", &self.title))
                            .custom(style::bare_button(style::white(HEADING, cx), cx))
                            .w_full()
                            .h_auto()
                            .px_5()
                            .py_3()
                            .justify_between()
                            .accessibility_label(self.title.clone())
                            .on_click(move |_, _, cx| {
                                open.update(cx, |held, cx| {
                                    *held = !*held;
                                    cx.notify();
                                });
                            })
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_3()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(style::white(HEADING, cx))
                                            .child(self.title.clone()),
                                    )
                                    .child(
                                        icons::icon(if expanded {
                                            icons::CHEVRON_UP
                                        } else {
                                            icons::CHEVRON_DOWN
                                        })
                                        .with_size(style::text_11())
                                        .text_color(style::white(HEADING, cx)),
                                    ),
                            ),
                        cx,
                    )),
            )
            .when(expanded, |card| {
                card.child(
                    v_flex()
                        .w_full()
                        .children(self.rows.into_iter().enumerate().map(|(index, row)| {
                            div()
                                .w_full()
                                .when(index % 2 == 1, |band| band.bg(style::white(STRIPE, cx)))
                                .when(index < last, |band| {
                                    band.border_b_1().border_color(style::white(DIVIDER, cx))
                                })
                                .child(row)
                        })),
                )
            })
            .into_any_element()
    }
}

/// Answers what pins a config key, if anything, and whether its write just landed; the app wiring installs it.
struct Binding(fn(&str, &App) -> (Option<SharedString>, bool));

impl Global for Binding {}

/// The layer pinning `key`, cited the way a settings row cites it.
pub(crate) fn lock_cause(key: &str, cx: &App) -> Option<SharedString> {
    cx.try_global::<Binding>()
        .and_then(|binding| (binding.0)(key, cx).0)
}

/// Install how a row learns the state of its key; `commands::init` is the only caller.
pub fn register_binding(resolve: fn(&str, &App) -> (Option<SharedString>, bool), cx: &mut App) {
    cx.set_global(Binding(resolve));
}

/// A row's control, built once the row knows whether it is locked.
type Control = Box<dyn FnOnce(bool) -> AnyElement>;

/// One setting: its label on the left, its control on the right.
#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    description: Option<SharedString>,
    group: Option<SharedString>,
    locked: bool,
    lock_cause: Option<SharedString>,
    stacked: bool,
    saved: bool,
    control: Option<Control>,
    key: Option<SharedString>,
    config: Option<SharedString>,
}

impl SettingRow {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            key: None,
            config: None,
            description: None,
            group: None,
            locked: false,
            lock_cause: None,
            stacked: false,
            saved: false,
            control: None,
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The heading it sits under: never drawn on the row, but a search for it finds the row.
    pub fn group(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// The debounced write for this key just landed; the row says so and then stops.
    pub fn saved(mut self, saved: bool) -> Self {
        self.saved = saved;
        self
    }

    /// Nothing when the Settings search box is filtering this row out.
    pub fn shown(self, cx: &App) -> Option<Self> {
        let lines = [
            Some(&self.title),
            self.description.as_ref(),
            self.group.as_ref(),
        ];
        let lines: Vec<SharedString> = lines.into_iter().flatten().cloned().collect();
        finds(&lines, cx).then_some(self)
    }

    /// A managed settings file pins this row's key; its control is inert and says so.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    pub fn lock_cause(mut self, cause: Option<SharedString>) -> Self {
        self.lock_cause = cause;
        self
    }

    /// Tie the row to a config key: locked, citing the layer, when one pins it; ticked once its write lands.
    pub fn bind(mut self, key: &str, cx: &App) -> Self {
        self.config = Some(SharedString::from(key.to_string()));
        let (cause, saved) = cx
            .try_global::<Binding>()
            .map_or((None, false), |binding| (binding.0)(key, cx));
        self.locked = cause.is_some();
        self.lock_cause = cause;
        self.saved(saved)
    }

    /// The id its hover, lock and measure state hang on, when title and binding are not unique enough.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Put the control under the label instead of beside it, for a control that needs the width.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// A control the row's lock does not reach, such as a panel that reads its own.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        let control = control.into_any_element();
        self.control = Some(Box::new(move |_| control));
        self
    }

    /// A control the row locks along with itself.
    pub fn setting(mut self, control: impl Lockable + IntoElement + 'static) -> Self {
        self.control = Some(Box::new(move |locked| {
            control.lock(locked).into_any_element()
        }));
        self
    }
}

/// One stable id per row: an explicit key, else the binding and title together, else the title.
fn state_id(
    key: Option<&SharedString>,
    config: Option<&SharedString>,
    title: &SharedString,
) -> SharedString {
    match (key, config) {
        (Some(key), _) => key.clone(),
        (None, Some(config)) => format!("{config}::{title}").into(),
        (None, None) => title.clone(),
    }
}

/// The bound row last worked with, and its config key; rows sharing the key leave the saved tick to it.
struct Worked {
    row: SharedString,
    config: SharedString,
}

impl Global for Worked {}

/// Whether a write of `config` was not made on another row that shares it.
fn ticks(row: &SharedString, config: &SharedString, cx: &App) -> bool {
    cx.try_global::<Worked>()
        .is_none_or(|worked| worked.config != *config || worked.row == *row)
}

/// Note the row as the one being worked with, from a press or a key inside it.
fn worked_in<E: InteractiveElement>(row: E, id: &SharedString, config: Option<SharedString>) -> E {
    let Some(config) = config else {
        return row;
    };
    let note = {
        let id = id.clone();
        Rc::new(move |cx: &mut App| {
            cx.set_global(Worked {
                row: id.clone(),
                config: config.clone(),
            })
        })
    };
    let pressed = note.clone();
    row.capture_any_mouse_down(move |_, _, cx| pressed(cx))
        .capture_key_down(move |_, _, cx| note(cx))
}

impl RenderOnce for SettingRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let compact = phone::is_compact(cx);
        let id = state_id(self.key.as_ref(), self.config.as_ref(), &self.title);
        let saved = self.saved
            && self
                .config
                .as_ref()
                .is_none_or(|config| ticks(&id, config, cx));
        let (over, hovered) = motion::hovered(scoped("row-hover", &id), window, cx);
        let surface = motion::color(
            scoped("row-bg", &id),
            wash(&self.title, over, cx),
            window,
            cx,
        );
        let held = motion::amount(
            scoped("row-lock", &id),
            if self.locked { LOCKED_OPACITY } else { 1. },
            motion::FAST,
            window,
            cx,
        );
        let threshold = style::to_px(rems(40.), window);
        let narrow = measure::width(scoped("row-measure", &id), window, cx);
        let unmeasured = window.viewport_size().width < threshold;
        let stack = self.stacked || compact || narrow.below_or(threshold, unmeasured, cx);
        let cause = self.locked.then(|| {
            self.lock_cause
                .clone()
                .unwrap_or_else(|| t("setting_managed_by_system"))
        });
        let label = v_flex()
            .min_w_0()
            .gap_0p5()
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .min_w_0()
                            .map(|title| match compact {
                                true => title.text_size(phone::ROW_TITLE),
                                false => title.text_sm(),
                            })
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(style::white(style::TEXT_STRONG, cx))
                            .child(wrapped(self.title.clone())),
                    )
                    .when(self.locked, |heading| {
                        heading.child(
                            div().flex_shrink_0().child(
                                icons::icon(icons::LOCK)
                                    .with_size(style::text_11())
                                    .text_color(style::slate_500(cx)),
                            ),
                        )
                    }),
            )
            .when_some(self.description, |column, description| {
                column.child(
                    div()
                        .max_w(rems(36.))
                        .map(|line| match compact {
                            true => line.text_size(phone::BODY),
                            false => line.text_xs(),
                        })
                        .text_color(style::slate_400(cx))
                        .child(wrapped(description)),
                )
            })
            .when_some(cause, |column, cause| column.child(lock_note(cause, cx)));
        let tick = saved.then(|| {
            h_flex()
                .gap_1()
                .items_center()
                .text_size(style::text_11())
                .text_color(cx.theme().success)
                .child(icons::icon(icons::CHECK).with_size(style::text_11()))
                .child(t("setting_saved"))
        });
        let locked = self.locked;
        if stack {
            // A stacked control needs the full width, so the saved tick sits on the label's line instead.
            let control = self.control.map(|control| {
                div()
                    .w_full()
                    .when(held < 1., |fading| fading.opacity(held))
                    .child(control(locked))
            });
            return worked_in(v_flex().id(scoped("row", &id)), &id, self.config)
                .relative()
                .w_full()
                .min_h(row_height())
                .map(|row| match compact {
                    true => row.px(phone::PAGE_PAD).py_3(),
                    false => row.px_5().py_4(),
                })
                .bg(surface)
                .on_hover(motion::track(hovered))
                .child(
                    h_flex()
                        .mb_3()
                        .gap_2()
                        .items_start()
                        .justify_between()
                        .child(label)
                        .children(tick),
                )
                .children(control)
                .child(narrow.probe())
                .into_any_element();
        }
        let control = self.control.map(|control| {
            h_flex()
                .min_w_0()
                .gap_2()
                .items_center()
                .children(tick)
                .child(
                    div()
                        .min_w_0()
                        .when(held < 1., |fading| fading.opacity(held))
                        .child(control(locked)),
                )
        });
        worked_in(h_flex().id(scoped("row", &id)), &id, self.config)
            .relative()
            .w_full()
            .min_h(row_height())
            .gap_5()
            .px_5()
            .py_2p5()
            .justify_between()
            .items_center()
            .bg(surface)
            .on_hover(motion::track(hovered))
            .child(label.flex_1().min_w(rems(12.)))
            .children(control)
            .child(narrow.probe())
            .into_any_element()
    }
}

/// Why a row is locked, said under its text where a hover tooltip would never be found.
pub(crate) fn lock_note(cause: SharedString, cx: &App) -> impl IntoElement + use<> {
    div()
        .max_w(rems(36.))
        .text_xs()
        .text_color(style::slate_400(cx))
        .child(cause)
}

/// What a toggle answers with; the click and the arrow keys share one handler, so it is counted, not moved.
type Answer = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// Where the thumb rests: the leading edge when off, the trailing edge when on.
fn thumb_left(on: bool) -> f32 {
    if on {
        TRACK.0 - THUMB - THUMB_GAP
    } else {
        THUMB_GAP
    }
}

/// The answer an arrow key gives: right turns it on, left turns it off.
fn arrow_answer(key: &str) -> Option<bool> {
    match key {
        "right" => Some(true),
        "left" => Some(false),
        _ => None,
    }
}

/// `ToggleSetting`: the switch every boolean setting answers with.
#[derive(IntoElement)]
pub struct Toggle {
    id: SharedString,
    enabled: bool,
    disabled: bool,
    label: Option<SharedString>,
    on_change: Option<Answer>,
}

impl Toggle {
    /// `id` is the row's config key, so the switch keeps a stable, domain-derived id.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            enabled: false,
            disabled: false,
            label: None,
            on_change: None,
        }
    }

    /// The name a screen reader announces for the switch.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Lockable for Toggle {
    fn lock(mut self, locked: bool) -> Self {
        self.disabled |= locked;
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let compact = phone::is_compact(cx);
        let (enabled, disabled) = (self.enabled, self.disabled);
        let left = motion::length(
            scoped("toggle-thumb", &self.id),
            px(thumb_left(enabled)),
            motion::FAST,
            window,
            cx,
        );
        let (over, hovered) = motion::hovered(scoped("toggle-hover", &self.id), window, cx);
        let rest = match (enabled, over && !disabled) {
            (true, _) => cx.theme().primary,
            (false, true) => style::white(style::HOVER, cx),
            (false, false) => cx.theme().switch,
        };
        let fill = motion::color(scoped("toggle-track", &self.id), rest, window, cx);
        let handle = focus::handle(format!("toggle-focus:{}", self.id), window, cx);
        let ringed = focus::visible(handle.is_focused(window), cx) && !disabled;
        // The thumb sits in the padding box, so the 1px border is taken back on both axes.
        let thumb = div()
            .absolute()
            .top(px((TRACK.1 - THUMB) / 2. - 1.))
            .left(left - px(1.))
            .size(px(THUMB))
            .rounded_full()
            .bg(cx.theme().switch_thumb)
            .shadow_xs();
        let track = div()
            .relative()
            .flex_none()
            .w(px(TRACK.0))
            .h(px(TRACK.1))
            .rounded_full()
            .border_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .bg(fill)
            .child(thumb)
            .when(ringed, |track| track.child(focus::ring(rems(0.75), cx)));
        h_flex()
            .id(SharedString::from(format!("{}-switch", self.id)))
            .flex_none()
            .items_center()
            .justify_end()
            .map(|switch| match compact {
                true => switch.h(phone::TOUCH_TARGET).min_w(phone::TOUCH_TARGET),
                false => switch.h_10(),
            })
            .role(Role::Switch)
            .aria_toggled(if enabled {
                Toggled::True
            } else {
                Toggled::False
            })
            .when_some(self.label, |switch, label| switch.aria_label(label))
            .when(disabled, |switch| switch.cursor_not_allowed())
            .when(!disabled, |switch| {
                let (click, keys) = (self.on_change.clone(), self.on_change.clone());
                switch
                    .track_focus(&handle)
                    .tab_index(0)
                    .cursor_pointer()
                    .on_hover(motion::track(hovered))
                    .when_some(click, |switch, answer| {
                        switch.on_click(move |_, window, cx| answer(&!enabled, window, cx))
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        let next = if !event.keystroke.modifiers.modified()
                            && matches!(key, "enter" | "space")
                        {
                            Some(!enabled)
                        } else {
                            arrow_answer(key)
                        };
                        let Some(next) = next else {
                            return;
                        };
                        if let Some(answer) = keys.as_ref() {
                            answer(&next, window, cx);
                        }
                        cx.stop_propagation();
                    })
            })
            .child(track)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{Context, Render, SharedString, TestAppContext, point};

    use super::*;

    struct Probe {
        enabled: bool,
        locked: bool,
        calls: Rc<RefCell<Vec<bool>>>,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let calls = self.calls.clone();
            h_flex().w(px(100.)).child(
                Toggle::new("t")
                    .enabled(self.enabled)
                    .lock(self.locked)
                    .on_change(move |next, _, _| calls.borrow_mut().push(*next)),
            )
        }
    }

    fn init(cx: &mut TestAppContext) {
        // The link talks to its tokio runtime from another thread, which the test scheduler refuses by default.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("an unconnected link");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
    }

    #[test]
    fn thumb_rests_inside_the_track_on_both_ends() {
        assert_eq!(thumb_left(false), THUMB_GAP);
        assert_eq!(thumb_left(true) + THUMB + THUMB_GAP, TRACK.0);
        assert!(THUMB + 2. * THUMB_GAP <= TRACK.1);
    }

    #[test]
    fn arrows_answer_like_a_switch() {
        assert_eq!(arrow_answer("right"), Some(true));
        assert_eq!(arrow_answer("left"), Some(false));
        for key in ["space", "enter", "a"] {
            assert_eq!(
                arrow_answer(key),
                None,
                "{key} is the click's, not the arrows'"
            );
        }
    }

    #[gpui_kit::test]
    fn a_search_for_the_heading_finds_the_rows_under_it(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| {
            set_query("lyrics source", cx);
            assert!(SettingRow::new("LRCLIB").shown(cx).is_none());
            let row = SettingRow::new("LRCLIB").group("Lyrics source priority");
            assert!(row.shown(cx).is_some());
        });
    }

    #[gpui_kit::test]
    fn a_locked_switch_is_inert(cx: &mut TestAppContext) {
        init(cx);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Probe {
            enabled: false,
            locked: true,
            calls: calls.clone(),
        });
        cx.run_until_parked();
        cx.simulate_click(point(px(20.), px(20.)), Default::default());
        cx.update(|window, cx| {
            window.focus_next(cx);
            assert!(
                window.focused(cx).is_none(),
                "a locked switch takes no focus"
            );
        });
        cx.simulate_keystrokes("enter space right");
        assert!(calls.borrow().is_empty(), "a locked switch answers nothing");
    }

    #[gpui_kit::test]
    fn enter_and_space_each_flip_once(cx: &mut TestAppContext) {
        init(cx);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Probe {
            enabled: false,
            locked: false,
            calls: calls.clone(),
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.focus_next(cx);
            assert!(window.focused(cx).is_some(), "the switch is a tab stop");
        });
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("space");
        assert_eq!(*calls.borrow(), vec![true, true]);
    }

    #[gpui_kit::test]
    fn rows_sharing_a_key_leave_the_saved_tick_to_the_changed_one(cx: &mut TestAppContext) {
        struct Rows;
        impl Render for Rows {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                v_flex()
                    .w(px(700.))
                    .child(SettingRow::new("One").key("one").bind("skip", cx))
                    .child(SettingRow::new("Two").key("two").bind("skip", cx))
            }
        }
        init(cx);
        let (_, cx) = cx.add_window_view(|_, _| Rows);
        let ticks = |row: &str, config: &str, cx: &App| {
            super::ticks(&row.to_string().into(), &config.to_string().into(), cx)
        };
        cx.update(|_, cx| assert!(ticks("one", "skip", cx) && ticks("two", "skip", cx)));

        cx.run_until_parked();
        cx.simulate_click(point(px(20.), px(20.)), Default::default());
        cx.update(|_, cx| {
            assert!(ticks("one", "skip", cx));
            assert!(!ticks("two", "skip", cx));
            assert!(ticks("other", "theme", cx));
        });
    }

    #[test]
    fn rows_bound_to_one_key_keep_their_own_state() {
        let config = SharedString::from("replay_gain");
        let mode = state_id(None, Some(&config), &"Mode".into());
        let preamp = state_id(None, Some(&config), &"Preamp".into());
        assert_ne!(mode, preamp);
        let explicit = SharedString::from("mine");
        assert_eq!(
            state_id(Some(&explicit), Some(&config), &"Mode".into()),
            explicit
        );
    }

    #[test]
    fn a_saved_value_lights_the_step_it_is_closest_to() {
        let widths = [200., 260., 320., 380.];
        assert_eq!(nearest(&widths, 263.), Some(260.));
        assert_eq!(nearest(&widths, 1000.), Some(380.));
        assert_eq!(nearest(&widths, 0.), Some(200.));
        assert_eq!(nearest(&[0.8, 0.9, 1.0, 1.1], 1.12), Some(1.1));
        assert_eq!(nearest(&[], 1.), None);
    }
}
