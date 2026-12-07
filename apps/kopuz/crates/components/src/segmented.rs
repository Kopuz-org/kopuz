//! The one segmented toggle: a raised track holding a few choices, the picked one washed.

use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::m3::{ShapeScale, SpringToken};
use crate::settings::Lockable;
use crate::{focus, icons, motion, phone, skin, style};

const ROOT: u64 = 0;
const HOVER: u64 = 1;
const WASH: u64 = 2;
const INK: u64 = 3;
const RADIUS_L: u64 = 4;
const RADIUS_R: u64 = 5;

/// `text-white/40`: an unpicked segment at rest.
const IDLE: f32 = 0.40;
/// `hover:text-white/80` on that same segment.
const HOT: f32 = 0.80;

/// `opacity-50` on a locked strip.
const LOCKED: f32 = 0.5;

/// Material 3 Expressive connected button group height (40dp small, 48dp touch).
const M3_HEIGHT: Pixels = px(40.);
/// Material 3 Expressive gap between connected group buttons.
const M3_GROUP_GAP: Pixels = px(2.);

/// One choice: a glyph, a label, or both; a glyph alone should carry a tooltip.
pub struct Segment {
    key: SharedString,
    icon: Option<&'static str>,
    label: Option<SharedString>,
    tooltip: Option<SharedString>,
}

impl Segment {
    /// `key` keys its hover and focus, so it must be stable and unique within the toggle.
    pub fn new(key: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            icon: None,
            label: None,
            tooltip: None,
        }
    }

    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

type OnSelect = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// A few mutually exclusive choices side by side: a view mode, a facet, a panel tab.
#[derive(IntoElement)]
pub struct Segmented {
    id: SharedString,
    selected: Option<usize>,
    segments: Vec<Segment>,
    pill: bool,
    fill: bool,
    locked: bool,
    select: Option<OnSelect>,
    surface: Option<theme::Surface>,
}

impl Lockable for Segmented {
    fn lock(mut self, locked: bool) -> Self {
        self.locked |= locked;
        self
    }
}

impl Segmented {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            selected: None,
            segments: Vec::new(),
            pill: false,
            fill: false,
            locked: false,
            select: None,
            surface: None,
        }
    }

    pub fn segment(mut self, segment: Segment) -> Self {
        self.segments.push(segment);
        self
    }

    pub fn segments(mut self, segments: impl IntoIterator<Item = Segment>) -> Self {
        self.segments.extend(segments);
        self
    }

    /// Which segment is picked, by position.
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// A fully rounded track, as a header's toggles wear.
    pub fn pill(mut self, pill: bool) -> Self {
        self.pill = pill;
        self
    }

    /// Span the whole width, every segment an even share of it with its words centred; off by default.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Wash the picked segment in the accent `surface` wears rather than the theme's.
    pub fn surface(mut self, surface: theme::Surface) -> Self {
        self.surface = Some(surface);
        self
    }

    /// What picking the segment at an index does.
    pub fn on_select(mut self, select: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.select = Some(Rc::new(select));
        self
    }

    fn segment_element(
        &self,
        index: usize,
        count: usize,
        segment: Segment,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let material = skin::material();
        let key = SharedString::from(format!("{}-{}", self.id, segment.key));
        let active = self.selected == Some(index);
        let (hovered, pointer) = motion::hovered(motion::channel(&key, HOVER), window, cx);
        let focus = focus::handle(format!("segment-focus:{key}"), window, cx);
        let ringed = focus::visible(focus.is_focused(window) && !self.locked, cx);
        let lit = hovered || ringed;
        let accent = match self.surface {
            Some(surface) => motion::accent(surface, cx.theme().primary, window, cx),
            None => cx.theme().primary,
        };
        let m3 = theme::m3(cx);
        let m3_active_fill = match self.surface {
            Some(_) => m3.with_accent(accent).secondary_container,
            None => m3.secondary_container,
        };
        let m3_active_ink = match self.surface {
            Some(_) => m3.with_accent(accent).on_secondary_container,
            None => m3.on_secondary_container,
        };
        let wash = motion::color(
            motion::channel(&key, WASH),
            match (material, active, lit) {
                (true, true, true) => m3.hover(m3_active_fill, m3_active_ink),
                (true, true, false) => m3_active_fill,
                (true, false, true) => m3.hover(m3.surface_container_high, m3.on_surface),
                (true, false, false) => m3.surface_container_high,
                (false, true, _) => style::white(style::HOVER, cx),
                (false, false, true) => style::white(style::RAISED, cx),
                (false, false, false) => style::white(0., cx),
            },
            window,
            cx,
        );
        let ink = motion::color(
            motion::channel(&key, INK),
            match (material, active, lit) {
                (true, true, _) => m3_active_ink,
                (true, false, true) => m3.on_surface,
                (true, false, false) => m3.on_surface_variant,
                (false, true, _) => cx.theme().foreground,
                (false, false, true) => style::white(HOT, cx),
                (false, false, false) => style::white(IDLE, cx),
            },
            window,
            cx,
        );
        let height = match material {
            true => M3_HEIGHT,
            false => style::chrome().tab_height,
        };
        let compact = phone::is_compact(cx);
        let height = match compact {
            true => phone::target(height),
            false => height,
        };
        let (first, last) = (index == 0, index + 1 == count);
        let checked = material && active && segment.label.is_some();
        let glyph_only = segment.label.is_none();
        let locked = self.locked;
        let click = self.select.clone().filter(|_| !locked);
        // M3 Expressive connected button group: outer ends full pill, inner corners 8dp, selected morphs to full pill.
        let inner_corner = ShapeScale::of(window).small;
        let full_corner = height / 2.;
        let (left_r, right_r) = if material {
            let target_l = if first || active {
                full_corner
            } else {
                inner_corner
            };
            let target_r = if last || active {
                full_corner
            } else {
                inner_corner
            };
            (
                motion::spring_px(
                    motion::channel(&key, RADIUS_L),
                    target_l,
                    SpringToken::FastSpatial,
                    window,
                    cx,
                ),
                motion::spring_px(
                    motion::channel(&key, RADIUS_R),
                    target_r,
                    SpringToken::FastSpatial,
                    window,
                    cx,
                ),
            )
        } else {
            (px(0.), px(0.))
        };
        let frame = match locked {
            true => div().id(motion::channel(&key, ROOT)),
            false => focus::tab_stop(div().id(motion::channel(&key, ROOT)), &focus),
        };
        frame
            .relative()
            .flex()
            .map(|frame| match self.fill {
                true => frame.flex_1().min_w_0(),
                false => frame.flex_none(),
            })
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(height)
            .map(|frame| match glyph_only {
                true => frame.w(height),
                false => frame.px_4(),
            })
            .map(|frame| match material {
                true => frame.rounded_l(left_r).rounded_r(right_r).text_sm(),
                false if self.pill => frame.rounded(cx.theme().radius_full()).text_xs(),
                false => frame.rounded(style::thumb_radius()).text_xs(),
            })
            .when(compact, |frame| frame.text_size(phone::BODY))
            .bg(wash)
            .text_color(ink)
            .font_weight(if material && active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .when(!locked, |frame| frame.cursor_pointer())
            .on_hover(motion::track(pointer))
            .when_some(segment.tooltip, |frame, tip| {
                frame.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .when_some(click, |frame, select| {
                frame.on_click(move |_, window, cx| {
                    theme::mobile::haptic(theme::mobile::Haptic::SegmentTick, cx);
                    select(&index, window, cx);
                })
            })
            .when(checked, |frame| {
                frame.child(icons::icon(icons::CHECK).size(px(14.)).flex_shrink_0())
            })
            .when_some(segment.icon, |frame, icon| {
                frame.child(icons::icon(icon).size(px(14.)).flex_shrink_0())
            })
            .when_some(segment.label, |frame, label| frame.child(label))
            .when(ringed, |frame| {
                frame.child(focus::ring(style::radius_md(), cx))
            })
            .into_any_element()
    }
}

/// Grid ⇄ list, the toggle every page that can draw either wears; `set` is told whether grid was picked.
pub fn view_toggle(
    id: impl Into<SharedString>,
    grid: bool,
    set: impl Fn(bool, &mut App) + 'static,
) -> Segmented {
    Segmented::new(id)
        .segment(
            Segment::new("grid")
                .icon(icons::GRID)
                .tooltip(crate::format::t("view_grid")),
        )
        .segment(
            Segment::new("list")
                .icon(icons::ROWS)
                .tooltip(crate::format::t("view_list")),
        )
        .selected(Some(match grid {
            true => 0,
            false => 1,
        }))
        .on_select(move |index, _, cx| set(*index == 0, cx))
}

impl RenderOnce for Segmented {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let segments = std::mem::take(&mut self.segments);
        let count = segments.len();
        let children: Vec<AnyElement> = segments
            .into_iter()
            .enumerate()
            .map(|(index, segment)| self.segment_element(index, count, segment, window, cx))
            .collect();
        if skin::material() {
            let height = match phone::is_compact(cx) {
                true => phone::target(M3_HEIGHT),
                false => M3_HEIGHT,
            };
            return div()
                .flex()
                .flex_none()
                .when(self.fill, |track| track.w_full())
                .items_center()
                .gap(M3_GROUP_GAP)
                .h(height)
                .when(self.locked, |track| track.opacity(LOCKED))
                .children(children)
                .into_any_element();
        }
        let radius = match self.pill {
            true => cx.theme().radius_full(),
            false => style::to_px(style::radius_lg(), window),
        };
        div()
            .flex()
            .flex_none()
            .when(self.fill, |track| track.w_full())
            .items_center()
            .gap_1()
            .p_1()
            .rounded(radius)
            .bg(style::white(style::RAISED, cx))
            .border_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .when(self.locked, |track| track.opacity(LOCKED))
            .children(children)
            .into_any_element()
    }
}
