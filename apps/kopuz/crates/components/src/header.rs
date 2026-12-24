use std::rc::Rc;

use crate::bidi::wrapped;
use crate::cover::{Cover, EditableCover, Scrim};
use crate::menus::{self, Menu, Picture, WithContextMenu as _};
use crate::{icons, measure, phone, skin, style};
use api::ArtworkRef;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Rems, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    px, relative, rems,
};
use store::{Navigator, SourcesModel};

/// How big a page's title is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TitleSize {
    /// `text-3xl font-semibold`, every page but one.
    #[default]
    Page,
    /// `text-4xl font-black`, the home page's greeting.
    Display,
}

/// The title block every page opens with, with its actions on the right.
#[derive(IntoElement)]
pub struct PageHeader {
    title: SharedString,
    subtitle: Option<SharedString>,
    count: Option<SharedString>,
    icon: Option<&'static str>,
    size: TitleSize,
    flush: bool,
    actions: Vec<AnyElement>,
}

impl PageHeader {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            count: None,
            icon: None,
            size: TitleSize::Page,
            flush: false,
            actions: Vec::new(),
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// A count read on the title's baseline, such as how many tracks a library holds.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// A glyph in the accent before the title.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn size(mut self, size: TitleSize) -> Self {
        self.size = size;
        self
    }

    /// No space of its own under it, for a page that spaces its column itself.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

// `rgba(255,255,255,0.35)`, the ink every Vaxry page heading's section label wears.
const EYEBROW_INK: f32 = 0.35;

/// The section heading a skin sets over a page's title: the sidebar section the page is in.
fn eyebrow(cx: &App) -> Option<SharedString> {
    let artists_remote =
        SourcesModel::global(cx).read(cx).capabilities().artists == api::ArtistPresentation::Remote;
    let section = skin::section_of(Navigator::global(cx).read(cx).current(), artists_remote)?;
    Some(crate::format::t(section))
}

impl RenderOnce for PageHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let pages = skin::arrangement().pages;
        let quiet =
            |text: SharedString| div().text_sm().text_color(style::slate_400(cx)).child(text);
        let display = self.size == TitleSize::Display;
        let compact = phone::is_compact(cx);
        let heading = self.title.clone();
        // A skin with no greeting leaves the home page's actions on their own.
        let title = (!display || pages.greeting).then(|| {
            div()
                .id("page-title")
                .tooltip(tip(heading))
                .text_color(cx.theme().foreground)
                .line_height(relative(TITLE_LEADING))
                .map(|title| match (self.size, compact) {
                    (TitleSize::Page, false) => title
                        .text_size(pages.title)
                        .font_weight(FontWeight::SEMIBOLD),
                    (TitleSize::Display, false) => {
                        title.text_size(rems(2.25)).font_weight(FontWeight::BLACK)
                    }
                    (TitleSize::Page, true) => title
                        .text_size(phone::TITLE)
                        .line_height(phone::TITLE * 1.25)
                        .font_weight(FontWeight::SEMIBOLD),
                    (TitleSize::Display, true) => title
                        .text_size(phone::DISPLAY)
                        .line_height(phone::DISPLAY * 1.25)
                        .font_weight(FontWeight::BLACK),
                })
                .child(wrapped(self.title))
        });
        let eyebrow = pages
            .eyebrow
            .then(|| eyebrow(cx))
            .flatten()
            .filter(|_| !display);
        let icon = self.icon.filter(|_| eyebrow.is_none());
        h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .flex_wrap()
            .gap_3()
            .when(!self.flush, |header| match compact {
                true => header.pb_4(),
                false => header.pb_6(),
            })
            .child(
                v_flex()
                    .min_w_0()
                    .gap_0p5()
                    .children(eyebrow.map(|eyebrow| {
                        div()
                            .text_size(style::text_10())
                            .font_weight(FontWeight::BOLD)
                            .text_color(style::white(EYEBROW_INK, cx))
                            .child(eyebrow)
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .when_some(icon, |line, icon| {
                                line.child(
                                    icons::icon(icon)
                                        .size(px(24.))
                                        .text_color(cx.theme().primary_hover),
                                )
                            })
                            .child(
                                h_flex()
                                    .items_baseline()
                                    .gap_3()
                                    .children(title)
                                    .children(self.count.map(quiet)),
                            ),
                    )
                    .children(self.subtitle.map(quiet)),
            )
            .child(h_flex().gap_2().items_center().children(self.actions))
    }
}

/// What a page does when its cover is clicked; only it knows what a new picture means.
type CoverAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// Facts joined with a dot, such as an album's song count, length and year.
#[derive(IntoElement)]
pub struct MetaLine {
    facts: Vec<AnyElement>,
    kind: Option<SharedString>,
    compact: bool,
    color: Option<Hsla>,
}

impl MetaLine {
    pub fn new(facts: impl IntoIterator<Item = impl IntoElement>) -> Self {
        Self {
            facts: facts
                .into_iter()
                .map(IntoElement::into_any_element)
                .collect(),
            kind: None,
            compact: false,
            color: None,
        }
    }

    /// What it is, set before the first fact in a smaller bold type.
    pub fn kind(mut self, kind: impl Into<SharedString>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// Small type, tight gaps and faint dots, for a column beside a list.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// The ink of the facts, `text-slate-400` unless set.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for MetaLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let compact = self.compact;
        let faint = style::white(0.3, cx);
        let dot = move || match compact {
            true => div().text_color(faint).child("•"),
            false => div().child("•"),
        };
        let kind = self.kind.map(|kind| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(style::white(0.4, cx))
                .child(kind)
        });
        let leading = kind.is_some();
        h_flex()
            .items_center()
            .flex_wrap()
            .map(|line| match compact {
                true => line.gap_x_2().text_sm(),
                false => line.gap_6(),
            })
            .text_color(self.color.unwrap_or_else(|| style::slate_400(cx)))
            .children(kind)
            .children(
                self.facts
                    .into_iter()
                    .enumerate()
                    .flat_map(move |(at, fact)| {
                        let dotted = at > 0 || leading;
                        dotted
                            .then(|| dot().into_any_element())
                            .into_iter()
                            .chain(std::iter::once(fact))
                    }),
            )
    }
}

/// How a detail header lays its cover and words out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HeaderLayout {
    /// The cover, then the words, then the actions, along one row.
    #[default]
    Row,
    /// A narrow column for a page that puts its list beside it.
    Column,
    /// The artwork behind the words, edge to edge.
    Banner,
    Portrait,
}

/// `w-80`: the column layout's width, a cover and a little air.
const COLUMN: Pixels = px(320.);
const TITLE_MIN: Pixels = px(224.);
/// A tablet's detail cover, beside its words rather than above them, as the legacy app drew it.
const TABLET_COVER: Pixels = px(224.);
/// A tablet's detail title: the room beside the cover takes more than a phone's.
const TABLET_TITLE: Pixels = px(36.);
const TITLE_LEADING: f32 = 1.1;
/// Room under a clamped title, as a share of its size: the clamp clips, and lines this tight leave the tails of g and y out.
const TAIL_ROOM: f32 = 0.15;

/// The block every detail page opens with: the cover, what it is, and what you can do to it.
#[derive(IntoElement)]
pub struct DetailHeader {
    title: SharedString,
    artwork: Option<ArtworkRef>,
    placeholder: &'static str,
    round: bool,
    size: Pixels,
    layout: HeaderLayout,
    eyebrow: Option<AnyElement>,
    kind: Option<SharedString>,
    meta: Vec<SharedString>,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
    cover_id: Option<SharedString>,
    cover_tooltip: Option<SharedString>,
    on_cover: Option<CoverAction>,
    // A page whose cover carries its own overlay hands the whole thing over instead.
    custom_cover: Option<AnyElement>,
    cover_menu: Option<Menu>,
    picture: Option<Picture>,
    folded: bool,
}

impl DetailHeader {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            artwork: None,
            placeholder: crate::icons::DISC,
            round: false,
            size: skin::arrangement().pages.hero,
            layout: HeaderLayout::Row,
            eyebrow: None,
            kind: None,
            meta: Vec::new(),
            description: None,
            actions: Vec::new(),
            cover_id: None,
            cover_tooltip: None,
            on_cover: None,
            custom_cover: None,
            cover_menu: None,
            picture: None,
            folded: false,
        }
    }

    /// Collapse into a compact sticky bar when scrolled past the hero.
    pub fn folded(mut self, folded: bool) -> Self {
        self.folded = folded;
        self
    }

    pub fn layout(mut self, layout: HeaderLayout) -> Self {
        self.layout = layout;
        self
    }

    /// Draw this instead of the plain cover, for a page whose cover is also an upload target.
    pub fn cover(mut self, cover: impl IntoElement) -> Self {
        self.custom_cover = Some(cover.into_any_element());
        self
    }

    /// Right-click on the cover opens `menu`, ending in the picture's copy and save when there is one.
    pub fn cover_menu(mut self, menu: Menu, picture: Option<Picture>) -> Self {
        self.cover_menu = Some(menu);
        self.picture = picture;
        self
    }

    pub fn artwork(mut self, artwork: Option<&ArtworkRef>) -> Self {
        self.artwork = artwork.cloned();
        self
    }

    pub fn placeholder(mut self, placeholder: &'static str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// An artist is a person, so their picture is a circle.
    pub fn round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// The line above the title: an artist link, a kind, a source.
    pub fn eyebrow(mut self, eyebrow: impl IntoElement) -> Self {
        self.eyebrow = Some(eyebrow.into_any_element());
        self
    }

    /// What it is, set before the facts under the title.
    pub fn kind(mut self, kind: impl Into<SharedString>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// One more fact for the line under the title; they are joined with a dot.
    pub fn meta(mut self, fact: impl Into<SharedString>) -> Self {
        self.meta.push(fact.into());
        self
    }

    /// A few lines about it, under the facts.
    pub fn description(mut self, description: Option<impl Into<SharedString>>) -> Self {
        self.description = description.map(Into::into);
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Make the cover a target for a new picture, named by `tooltip`; the page decides what that means.
    pub fn on_cover(
        mut self,
        id: impl Into<SharedString>,
        tooltip: Option<SharedString>,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.cover_id = Some(id.into());
        self.cover_tooltip = tooltip;
        self.on_cover = Some(Rc::new(act));
        self
    }

    fn cover_element(&mut self) -> AnyElement {
        let radius = match self.round {
            true => self.size / 2.,
            false => px(12.),
        };
        let spot = self.picture.as_ref().map(Picture::spot);
        let cover = match (
            self.custom_cover.take(),
            self.cover_id.take(),
            self.on_cover.take(),
        ) {
            (Some(custom), _, _) => custom,
            (None, Some(id), Some(act)) => EditableCover::new(id, self.artwork.as_ref())
                .size(self.size)
                .rounded(radius)
                .placeholder(self.placeholder)
                .spot(spot)
                .when_some(self.cover_tooltip.take(), |cover, tip| cover.tooltip(tip))
                .on_pick(move |window, cx| act(window, cx))
                .into_any_element(),
            (None, _, _) => Cover::new(self.artwork.as_ref())
                .size(self.size)
                .hq(true)
                .rounded(radius)
                .placeholder(self.placeholder)
                .spot(spot)
                .into_any_element(),
        };
        match menus::pictured(self.cover_menu.take(), self.picture.take()) {
            Some(menu) => div()
                .id("detail-cover")
                .child(cover)
                .with_context_menu(Some(menu)),
            None => cover,
        }
    }

    fn facts(&mut self, compact: bool, color: Option<Hsla>) -> Option<MetaLine> {
        if self.meta.is_empty() && self.kind.is_none() {
            return None;
        }
        let line = MetaLine::new(std::mem::take(&mut self.meta))
            .compact(compact)
            .when_some(color, |line, color| line.color(color));
        Some(match self.kind.take() {
            Some(kind) => line.kind(kind),
            None => line,
        })
    }

    fn row(mut self, fit: Fit, cx: &App) -> AnyElement {
        let pages = skin::arrangement().pages;
        let below = pages.hero_actions_below || fit.narrow;
        let hero_title = match fit.cramped {
            true => rems(fit.title.0.min(ROW_TITLE_MEDIUM)),
            false => fit.title,
        };
        if fit.cramped && self.size > CRAMPED_COVER {
            self.size = CRAMPED_COVER;
        }
        let cover = self.cover_element();
        let facts = self.facts(false, None);
        let actions = std::mem::take(&mut self.actions);
        let actions_row = (!actions.is_empty()).then(|| {
            h_flex()
                .flex_shrink_0()
                .map(|row| match below {
                    true => row.mt_3().gap_2().flex_wrap(),
                    false => row.gap_4(),
                })
                .items_center()
                .children(actions)
        });
        let (under, beside) = match below {
            true => (actions_row, None),
            false => (None, actions_row),
        };
        h_flex()
            .relative()
            .w_full()
            .flex_wrap()
            .gap(pages.hero_gap)
            .items_end()
            .child(div().flex_shrink_0().child(cover))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(TITLE_MIN)
                    .children(self.eyebrow.map(|eyebrow| div().mb_2().child(eyebrow)))
                    .child(
                        div()
                            .id("detail-title")
                            .tooltip(tip(self.title.clone()))
                            .map(|title| match below {
                                true => title.mb_1(),
                                false => title.mb_6(),
                            })
                            .line_clamp(3)
                            .text_size(hero_title)
                            .line_height(relative(TITLE_LEADING))
                            .pb(rems(hero_title.0 * TAIL_ROOM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(wrapped(self.title)),
                    )
                    .children(facts)
                    .children(self.description.map(|text| description(text, cx)))
                    .children(under),
            )
            // Upstream the actions are the row's third column, at its bottom-right, not under the facts.
            .children(beside)
            .into_any_element()
    }

    /// A phone's portrait header: the round cover and its words, stacked like the other layouts.
    fn portrait_phone(mut self, cx: &App) -> AnyElement {
        self.round = true;
        self.size = self.size.min(PORTRAIT);
        self.phone(cx)
    }

    /// A phone's header for the row and column layouts: the cover centred, then the words and the actions the full width under it.
    fn phone(mut self, cx: &App) -> AnyElement {
        if phone::is_tablet(cx) {
            return self.tablet(cx);
        }
        if self.size > phone::COVER {
            self.size = phone::COVER;
        }
        let cover = self.cover_element();
        let facts = self.facts(true, None);
        v_flex()
            .w_full()
            .items_center()
            .gap_4()
            .child(div().flex_shrink_0().shadow_2xl().child(cover))
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .children(self.eyebrow)
                    .child(
                        div()
                            .id("detail-title")
                            .tooltip(tip(self.title.clone()))
                            .w_full()
                            .line_clamp(3)
                            .text_size(phone::TITLE)
                            .line_height(phone::TITLE * 1.25)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(wrapped(self.title)),
                    )
                    .children(facts)
                    .children(self.description.map(|text| description(text, cx))),
            )
            .when(!self.actions.is_empty(), |column| {
                column.child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .items_center()
                        .flex_wrap()
                        .children(self.actions),
                )
            })
            .into_any_element()
    }

    /// A tablet's header: the cover at the left, its words and actions beside it, sitting on the
    /// cover's bottom edge.
    fn tablet(mut self, cx: &App) -> AnyElement {
        if self.size > TABLET_COVER {
            self.size = TABLET_COVER;
        }
        let cover = self.cover_element();
        let facts = self.facts(true, None);
        h_flex()
            .w_full()
            .items_end()
            .gap_6()
            .child(div().flex_shrink_0().shadow_2xl().child(cover))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .children(self.eyebrow)
                    .child(
                        div()
                            .id("detail-title")
                            .tooltip(tip(self.title.clone()))
                            .w_full()
                            .line_clamp(2)
                            .text_size(TABLET_TITLE)
                            .line_height(TABLET_TITLE * 1.15)
                            .pb(TABLET_TITLE * TAIL_ROOM)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(wrapped(self.title)),
                    )
                    .children(facts)
                    .children(self.description.map(|text| description(text, cx)))
                    .when(!self.actions.is_empty(), |column| {
                        column.child(
                            h_flex()
                                .mt_2()
                                .gap_3()
                                .items_center()
                                .flex_wrap()
                                .children(self.actions),
                        )
                    }),
            )
            .into_any_element()
    }

    fn compact_bar(self, cx: &App) -> AnyElement {
        let thumb = Cover::new(self.artwork.as_ref())
            .size(px(40.))
            .placeholder(self.placeholder)
            .rounded(if self.round {
                px(20.)
            } else {
                style::thumb_radius()
            });
        h_flex()
            .w_full()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .rounded(style::radius_xl())
            .bg(cx.theme().background)
            .border_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .child(thumb)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(self.title),
                    )
                    .when(!self.meta.is_empty(), |col| {
                        col.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(style::white(style::TEXT_MUTED, cx))
                                .child(
                                    self.meta
                                        .iter()
                                        .map(|s| s.as_ref())
                                        .collect::<Vec<_>>()
                                        .join(" • "),
                                ),
                        )
                    }),
            )
            .when(!self.actions.is_empty(), |bar| {
                bar.child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .children(self.actions),
                )
            })
            .into_any_element()
    }

    fn column(mut self, cx: &App) -> AnyElement {
        let cover = self.cover_element();
        let facts = self.facts(true, None);
        v_flex()
            .w(COLUMN)
            .flex_shrink_0()
            .items_start()
            .gap_5()
            .pt_2()
            .child(div().shadow_2xl().child(cover))
            .child(
                v_flex()
                    .id("detail-column")
                    .w_full()
                    .max_h_full()
                    .overflow_y_scroll()
                    .gap_2()
                    .children(self.eyebrow)
                    .child(
                        div()
                            .id("detail-title")
                            .tooltip(tip(self.title.clone()))
                            .text_3xl()
                            .line_height(relative(TITLE_LEADING))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(wrapped(self.title)),
                    )
                    .children(facts)
                    .children(self.description.map(|text| description(text, cx))),
            )
            .when(!self.actions.is_empty(), |column| {
                column.child(
                    h_flex()
                        .mt_1()
                        .gap_3()
                        .items_center()
                        .flex_wrap()
                        .children(self.actions),
                )
            })
            .into_any_element()
    }

    fn banner(mut self, cx: &App) -> AnyElement {
        let compact = phone::is_compact(cx);
        let facts = self.facts(true, Some(style::white(0.7, cx)));
        div()
            .relative()
            .w_full()
            .h(match compact {
                true => rems(18.),
                false => rems(22.5),
            })
            .overflow_hidden()
            .bg(cx.theme().secondary)
            .child(
                Cover::new(self.artwork.as_ref())
                    .fill()
                    .hq(true)
                    .scrim(Scrim {
                        foot: 0.95,
                        top: 0.2,
                        reach: 1.,
                    }),
            )
            .child(
                v_flex()
                    .absolute()
                    .size_full()
                    .justify_end()
                    .gap_4()
                    .map(|words| match compact {
                        true => words.px(phone::PAGE_PAD).pt_10().pb_6(),
                        false => words.px_10().pt_16().pb_10(),
                    })
                    .children(self.eyebrow)
                    .child(
                        div()
                            .map(|title| match compact {
                                true => title
                                    .line_clamp(2)
                                    .text_size(phone::DISPLAY)
                                    .line_height(phone::DISPLAY * 1.25),
                                false => title
                                    .text_size(rems(3.75))
                                    .line_height(relative(TITLE_LEADING)),
                            })
                            .font_weight(FontWeight::BLACK)
                            .child(wrapped(self.title)),
                    )
                    .children(facts)
                    .children(self.description.map(|text| description(text, cx)))
                    .when(!self.actions.is_empty(), |banner| {
                        banner.child(
                            h_flex()
                                .mt_2()
                                .gap_3()
                                .items_center()
                                .when(compact, |actions| actions.flex_wrap())
                                .children(self.actions),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn description(text: SharedString, cx: &App) -> impl IntoElement {
    div()
        .max_w(rems(48.))
        .text_sm()
        .line_clamp(3)
        .text_color(style::white(style::TEXT_SECONDARY, cx))
        .child(wrapped(
            text.split_whitespace().collect::<Vec<_>>().join(" "),
        ))
}

/// The widest a row header may be before its actions drop under the facts.
const NARROW_ROW: Rems = rems(66.);
/// Narrower, or on a short window, the cover and the title shrink to leave the page its room.
const CRAMPED_ROW: Rems = rems(46.);
const CRAMPED_HEIGHT: Pixels = px(760.);
const CRAMPED_COVER: Pixels = px(192.);
/// A row title's size, in rems, once the header is cramped or only narrow.
const ROW_TITLE_SMALL: f32 = 2.25;
const ROW_TITLE_MEDIUM: f32 = 3.;
/// The cover a portrait header shows when it stacks its words under it.
const PORTRAIT_SMALL: Pixels = px(128.);

/// How much room a row header has, read a frame late.
#[derive(Clone, Copy)]
struct Fit {
    narrow: bool,
    cramped: bool,
    stack: bool,
    title: Rems,
}

/// The full text of a title the header's width cuts short.
fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

impl RenderOnce for DetailHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.folded {
            return self.compact_bar(cx);
        }
        let measured = measure::width("detail-header", window, cx);
        let short = window.viewport_size().height < CRAMPED_HEIGHT;
        let viewport = window.viewport_size().width;
        let below = |rems: Rems| {
            let threshold = style::to_px(rems, window);
            measured.below_or(threshold, viewport < threshold, cx)
        };
        let pages = skin::arrangement().pages;
        let (stack, narrow) = (below(CRAMPED_ROW), below(NARROW_ROW));
        let fit = Fit {
            narrow,
            cramped: short || stack,
            stack,
            title: match (stack, narrow) {
                (true, _) => rems(pages.hero_title.0.min(ROW_TITLE_SMALL)),
                (false, true) => rems(pages.hero_title.0.min(ROW_TITLE_MEDIUM)),
                (false, false) => pages.hero_title,
            },
        };
        let column = self.layout == HeaderLayout::Column && !phone::is_compact(cx);
        let body = match self.layout {
            HeaderLayout::Row | HeaderLayout::Column if phone::is_compact(cx) => self.phone(cx),
            HeaderLayout::Portrait if phone::is_compact(cx) => self.portrait_phone(cx),
            HeaderLayout::Row => self.row(fit, cx),
            HeaderLayout::Column => self.column(cx),
            HeaderLayout::Banner => self.banner(cx),
            HeaderLayout::Portrait => self.portrait(fit, cx),
        };
        // A side column sizes itself, so a full-width probe frame would take its row's width.
        match column {
            true => body,
            false => div()
                .relative()
                .w_full()
                .child(body)
                .child(measured.probe())
                .into_any_element(),
        }
    }
}

/// The same shapes in the theme's placeholder wash, for a detail page that has not been answered.
pub fn detail_header_skeleton(size: Pixels, round: bool, cx: &App) -> impl IntoElement {
    let ink = cx.theme().skeleton;
    let bar = move |width: Pixels, height: Pixels| {
        div().w(width).h(height).rounded(style::radius(cx)).bg(ink)
    };
    h_flex()
        .w_full()
        .gap_8()
        .items_end()
        .child(
            div()
                .size(size)
                .flex_shrink_0()
                .bg(ink)
                .map(|block| match round {
                    true => block.rounded(size / 2.),
                    false => block.rounded(px(12.)),
                }),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_4()
                .child(bar(px(120.), px(12.)))
                .child(bar(px(380.), px(48.)))
                .child(bar(px(220.), px(12.))),
        )
}

impl DetailHeader {
    fn portrait(mut self, fit: Fit, cx: &mut App) -> AnyElement {
        let facts = self.facts(true, Some(style::white(0.7, cx)));
        let stacked = fit.stack;
        let size = match stacked {
            true => PORTRAIT_SMALL,
            false => PORTRAIT,
        };
        let title = fit.title.0.min(3.);
        let band = match stacked {
            true => v_flex().items_start().gap_5().px_6().pt_10().pb_6(),
            false => h_flex().items_end().gap_8().px_10().pt_24().pb_10(),
        };
        div()
            .w_full()
            .child(
                band.relative()
                    .w_full()
                    .child(
                        Cover::new(self.artwork.as_ref())
                            .size(size)
                            .rounded(size / 2.)
                            .hq(true),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .map(|words| match stacked {
                                true => words.w_full(),
                                false => words.flex_1(),
                            })
                            .gap_3()
                            .children(self.eyebrow)
                            .child(
                                div()
                                    .id("detail-title")
                                    .tooltip(tip(self.title.clone()))
                                    .line_clamp(2)
                                    .text_size(rems(title))
                                    .line_height(relative(TITLE_LEADING))
                                    .pb(rems(title * TAIL_ROOM))
                                    .font_weight(FontWeight::BLACK)
                                    .child(wrapped(self.title)),
                            )
                            .children(facts)
                            .when(!self.actions.is_empty(), |words| {
                                words.child(
                                    h_flex()
                                        .mt_2()
                                        .gap_3()
                                        .items_center()
                                        .flex_wrap()
                                        .children(self.actions),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

const PORTRAIT: Pixels = px(176.);

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Context, Render};

    struct Bars;

    impl Render for Bars {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let bar = |name: &'static str, title: String| {
                div()
                    .debug_selector(move || name.into())
                    .child(DetailHeader::new(title).folded(true))
            };
            v_flex()
                .w(px(300.))
                .child(bar("short", "עולם".into()))
                .child(bar("long", "עולם ".repeat(100)))
        }
    }

    #[gpui_kit::test]
    fn a_folded_header_keeps_a_long_right_to_left_title_on_one_line(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        crate::a11y_tests::boot(cx);
        let (_, cx) = cx.add_window_view(|_, _| Bars);
        let mut height = |bar| cx.debug_bounds(bar).expect("the bar is drawn").size.height;
        assert_eq!(height("long"), height("short"));
    }
}
