//! One genre as a card: its name over the cover of the first album filed under it.

use api::ArtworkRef;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled, Window, div, px,
};
use store::{Navigator, Route};

use crate::grid::STRETCH;
use crate::{Cover, Scrim, focus, measure, motion, phone, style};

/// One genre tile, wide enough for a name and a cover behind it.
pub const GENRE_TILE: Pixels = px(240.);
pub const GENRE_TILE_GAP: Pixels = px(16.);
// `aspect-video`, stated rather than derived: a virtualized band has to know its height up front.
const TILE_HEIGHT: Pixels = px(135.);

/// The card's channels, keyed off its name.
const HOVER: u64 = 1;
const WASH: u64 = 2;
const COVER: u64 = 3;

/// `aspect-video bg-white/5 border border-white/10 rounded-xl p-4`: one genre, as a card.
#[derive(IntoElement)]
pub struct GenreCard {
    name: SharedString,
    artwork: Option<ArtworkRef>,
    frame: Option<(Pixels, Pixels)>,
}

impl GenreCard {
    pub fn new(name: impl Into<SharedString>, artwork: Option<ArtworkRef>) -> Self {
        Self {
            name: name.into(),
            artwork,
            frame: None,
        }
    }

    /// The card's own width and height, which a grid that shares the row out gives it.
    pub fn frame(mut self, width: Pixels, height: Pixels) -> Self {
        self.frame = Some((width, height));
        self
    }
}

/// The least a genre card is tall in a grid, so its name keeps room over the cover.
const MIN_HEIGHT: Pixels = px(88.);
/// A tablet's card before it is stretched to share the row.
const TABLET_TILE: Pixels = px(180.);
/// A phone's grid before it has been measured once.
const PHONE_WIDTH: Pixels = px(328.);

/// Genre cards in equal columns: two on a phone, three or four on a tablet, the desktop's 240px stretched to fill.
pub fn genre_grid(
    id: impl Into<SharedString>,
    cards: Vec<GenreCard>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id: SharedString = id.into();
    let measured = measure::width(motion::id("genre-grid", &id), window, cx);
    let gap = GENRE_TILE_GAP;
    let compact = phone::is_compact(cx);
    let available = measured.get(cx).unwrap_or(match compact {
        true => PHONE_WIDTH,
        false => GENRE_TILE * 3. + gap * 2.,
    });
    let share =
        |columns: usize| ((available - gap * (columns - 1) as f32) / columns as f32).floor();
    let (columns, width) = match (compact, phone::is_tablet(cx)) {
        (true, false) => (2, share(2)),
        (true, true) => {
            let columns = (((available + gap) / (TABLET_TILE + gap)) as usize).clamp(3, 4);
            (columns, share(columns))
        }
        (false, _) => {
            let (low, high) = STRETCH;
            let fits = (((available + gap) / (GENRE_TILE + gap)) as usize).max(1);
            match share(fits + 1) >= GENRE_TILE * low {
                true => (fits + 1, share(fits + 1)),
                false => (fits, share(fits).min(GENRE_TILE * high)),
            }
        }
    };
    let height = (width * (9. / 16.)).max(MIN_HEIGHT);
    let mut bands: Vec<AnyElement> = Vec::new();
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut band = h_flex().gap(gap).items_start();
        let mut filled = 0;
        for card in cards.by_ref().take(columns) {
            band = band.child(card.frame(width, height));
            filled += 1;
        }
        for _ in filled..columns {
            band = band.child(div().w(width).h(height).flex_shrink_0());
        }
        bands.push(band.into_any_element());
    }
    v_flex()
        .relative()
        .w_full()
        .gap(gap)
        .children(bands)
        .child(measured.probe())
        .into_any_element()
}

impl RenderOnce for GenreCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("genre-{}", self.name));
        let route = Route::Genre(self.name.clone());
        profile::elements::built();
        let (hovered, pointer) = motion::hovered(motion::channel(&key, HOVER), window, cx);
        let focus = focus::handle(format!("genre-focus:{}", self.name), window, cx);
        let focused = focus.is_focused(window);
        let radius = style::to_px(style::radius_xl(), window);
        let wash = motion::color(
            motion::channel(&key, WASH),
            style::white(
                if hovered || focused {
                    style::HOVER
                } else {
                    style::RAISED
                },
                cx,
            ),
            window,
            cx,
        );
        let frame = self.frame;
        let height = frame.map_or(TILE_HEIGHT, |(_, height)| height);
        let compact = phone::is_compact(cx);
        let card = div()
            .id(key.clone())
            .relative()
            .overflow_hidden()
            .flex()
            .items_end()
            .map(|tile| match frame {
                Some((width, height)) => tile.w(width).h(height),
                None if compact => tile.w_full().min_w_0().h(TILE_HEIGHT),
                None => tile.w(GENRE_TILE).h(TILE_HEIGHT),
            })
            .flex_shrink_0()
            .p_4()
            .rounded(radius)
            .border_1()
            .border_color(style::white(style::BORDER, cx))
            .bg(wash)
            .cursor_pointer()
            .on_hover(motion::track(pointer))
            .on_click(move |_, _, cx| Navigator::navigate(route.clone(), cx))
            .when_some(self.artwork, |tile, artwork| {
                tile.child(
                    Cover::new(Some(&artwork))
                        .fill()
                        .frame(height)
                        .rounded(radius)
                        .zoom(motion::channel(&key, COVER), hovered)
                        .zoom_factor(motion::ZOOM_LG)
                        .scrim(Scrim {
                            foot: 0.8,
                            top: 0.,
                            reach: 0.5,
                        }),
                )
            })
            .child(
                div()
                    .relative()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(self.name),
            )
            .when(focus::visible(focused, cx), |card| {
                card.child(focus::ring(style::radius_xl(), cx))
            });
        focus::tab_stop(card, &focus)
    }
}
