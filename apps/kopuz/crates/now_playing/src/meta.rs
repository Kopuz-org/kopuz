//! The bar's track block: cover, text and marks, wired to the player; the paint is in `components`.

use components::format::t;
use components::{
    Cover, MetaLayout, NowPlayingMeta, Picture, Spot, TrackMarks, WithContextMenu as _, icons,
    menus, style,
};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rems,
};
use store::{
    Chrome, FavoritesModel, Pictured, PlayerModel, PlaylistsModel, QueueModel, Route, SourcesModel,
    Target,
};

use crate::NowPlaying;
use crate::swap::SwapFrame;

const MARK_GLYPH: Pixels = px(16.);
const COVER_GROUP: &str = "bar-cover-group";
const COVER_SCRIM: f32 = 0.5;
/// `w-11 h-11`: the inline bar's cover, whatever size the split bar's preference asks for.
const INLINE_COVER: Pixels = px(44.);

/// The bar's cover, at whatever size the preference asks for, drawn at the bar's `scale`.
pub(crate) fn cover_size(scale: f32, cx: &App) -> Pixels {
    let size = match store::layout(cx).player.cover {
        store::layout::TileSize::Small => px(40.),
        store::layout::TileSize::Medium => px(56.),
        store::layout::TileSize::Large => px(72.),
    };
    size * scale
}

/// Where the daemon says the queue came from, and what to call it.
pub(crate) fn playing_from(cx: &App) -> Option<(SharedString, Route)> {
    let route = PlayerModel::global(cx)
        .read(cx)
        .queue_context()
        .and_then(Route::playing_from)?;
    let label = match &route {
        Route::Album(id) => QueueModel::global(cx)
            .read(cx)
            .current()
            .map(|track| SharedString::from(track.album.clone()))
            .filter(|album| !album.is_empty())
            .unwrap_or_else(|| id.clone()),
        Route::Artist(artist) => QueueModel::global(cx)
            .read(cx)
            .current()
            .and_then(|track| {
                track
                    .credits
                    .iter()
                    .find(|credit| credit.key.as_ref() == Some(artist))
            })
            .map(|credit| SharedString::from(credit.name.clone()))
            .unwrap_or_default(),
        Route::Genre(name) => name.clone(),
        Route::Playlist(id) => PlaylistsModel::global(cx)
            .read(cx)
            .playlist(id)
            .map(|playlist| SharedString::from(playlist.name.clone()))
            .unwrap_or_else(|| id.clone()),
        _ => return None,
    };
    (!label.is_empty()).then_some((label, route))
}

impl NowPlaying {
    /// This frame of the track swap; it advances the fade, so a render asks once.
    pub(crate) fn swap_frame(
        &mut self,
        track: Option<&api::TrackInfo>,
        window: &mut Window,
        cx: &App,
    ) -> SwapFrame {
        let artwork = track.and_then(|track| track.artwork.as_ref());
        self.swap
            .frame(components::cover::is_ready(artwork, false, cx), window, cx)
    }

    /// The bar's cover, fading across a track change; the sheet's cover flies out of this slot.
    pub(crate) fn cover_slot(
        &self,
        size: Pixels,
        track: Option<&api::TrackInfo>,
        swap: &SwapFrame,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let picture = track.and_then(track_picture);
        let artwork = track.and_then(|track| track.artwork.clone());
        let cover = |artwork: Option<&api::ArtworkRef>| {
            Cover::new(artwork)
                .size(size)
                .rounded(style::thumb_radius())
        };
        let leaving_cover = swap
            .leaving
            .as_ref()
            .filter(|_| swap.cover < 1.)
            .map(|old| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(cover(old.artwork.as_ref()))
            });
        div()
            .flex_shrink_0()
            .id("bar-cover")
            .group(COVER_GROUP)
            .relative()
            .on_prepaint(|bounds, _, cx| crate::remember_cover_slot(bounds, cx))
            .cursor_pointer()
            .tooltip(|window, cx| Tooltip::new(t("now_playing")).build(window, cx))
            .on_click(|_, _, cx| {
                Chrome::global(cx).update(cx, |chrome, cx| chrome.set_sheet(true, cx))
            })
            .children(leaving_cover)
            .child(
                div()
                    .opacity(swap.cover)
                    .child(cover(artwork.as_ref()).spot(picture.as_ref().map(Picture::spot))),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(style::thumb_radius())
                    .bg(style::black(COVER_SCRIM, cx))
                    .text_color(style::white(1., cx))
                    .opacity(0.)
                    .group_hover(COVER_GROUP, |scrim| scrim.opacity(1.))
                    .child(icons::icon(icons::EXPAND).size(MARK_GLYPH)),
            )
    }

    /// The block on the left of the bar: cover, title, artist, where it all came from, and the marks.
    pub(crate) fn track_meta(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let track = self.track(cx);
        let target = track.as_ref().map(track_target);
        let picture = track.as_ref().and_then(track_picture);
        let scale = self.scale(cx);
        let origin = playing_from(cx);
        let swap = self.swap_frame(track.as_ref(), window, cx);
        let cover = self.cover_slot(cover_size(scale, cx), track.as_ref(), &swap, cx);
        let artist = Spot::default();
        let meta = |id: &'static str, track: &api::TrackInfo| {
            NowPlayingMeta::new(id, track)
                .layout(MetaLayout::Bar)
                .scale(scale)
                .origin(origin.clone())
        };
        let current = |track| meta("bar", track).artist_spot(artist.clone());
        let title = match (track.as_ref(), swap.leaving.as_ref()) {
            (Some(track), Some(old)) if swap.title < 1. => Some(
                crossfade(meta("bar-leaving", old), current(track), swap.title)
                    .min_w_0()
                    .into_any_element(),
            ),
            (Some(track), _) => Some(current(track).into_any_element()),
            (None, _) => None,
        };
        let marks = self.bar_marks(cx);
        let quality = track
            .as_ref()
            .filter(|_| store::layout(cx).player.quality)
            .map(|track| track.quality(false).join(" · "))
            .filter(|quality| !quality.is_empty())
            .map(|quality| {
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_size(style::text_10() * scale)
                    .text_color(style::white(style::TEXT_SUBTLE, cx))
                    .child(quality)
            });

        let block = h_flex()
            .id("track-meta")
            .flex_1()
            .min_w_0()
            .gap(rems(scale))
            .child(cover)
            .children(title)
            .children(quality)
            .child(marks);

        let menu = menus::pictured(target.map(menus::menu_for), picture);
        let artist_menu = track.as_ref().and_then(components::artist_menu);
        block.with_context_menu(menus::yielding(menu, artist, artist_menu))
    }

    /// The bar's heart at the bar's scale and as the preferences keep it; the rest lives in its overflow.
    pub(crate) fn bar_marks(&self, cx: &App) -> TrackMarks {
        let track = self.track(cx);
        let scale = self.scale(cx);
        let marks = self
            .marks("meta", false, track.as_ref(), cx)
            .dont_recommend(false)
            .size(style::chrome().round_button * scale, MARK_GLYPH * scale)
            .gap(px(16.) * scale);
        // The heart is the preferences' to keep on the bar; the sheet always has it.
        match store::layout(cx).player.favorite {
            true => marks,
            false => marks.favorite(None),
        }
    }

    /// The middle of an inline bar: the cover, then the title on one line over the seek bar when `seek` is set.
    pub(crate) fn track_inline(
        &mut self,
        seek: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let track = self.track(cx);
        let target = track.as_ref().map(track_target);
        let picture = track.as_ref().and_then(track_picture);
        let scale = self.scale(cx);
        let swap = self.swap_frame(track.as_ref(), window, cx);
        let cover = self.cover_slot(INLINE_COVER * scale, track.as_ref(), &swap, cx);
        let artist = Spot::default();
        let title = track.as_ref().map(|track| {
            NowPlayingMeta::new("bar", track)
                .layout(MetaLayout::Inline)
                .scale(scale)
                .artist_spot(artist.clone())
        });
        let menu = menus::pictured(target.map(menus::menu_for), picture);
        let artist_menu = track.as_ref().and_then(components::artist_menu);
        h_flex()
            .id("track-meta")
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(rems(0.75 * scale))
            .child(cover)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(rems(0.125 * scale))
                    .children(title)
                    .children(self.seek.clone().filter(|_| seek)),
            )
            .with_context_menu(menus::yielding(menu, artist, artist_menu))
    }

    /// The marks the preferences and the source allow, acting on `track`; the caller sets their size.
    pub(crate) fn marks(
        &self,
        id: &'static str,
        menu: bool,
        track: Option<&api::TrackInfo>,
        cx: &App,
    ) -> TrackMarks {
        let capabilities = SourcesModel::global(cx).read(cx).capabilities();
        let key = track.map(|track| track.key.clone());
        let favorite = key
            .as_deref()
            .is_some_and(|key| FavoritesModel::global(cx).read(cx).is_favorite(key));
        let (heart, dislike) = (key.clone(), key);

        TrackMarks::new(id)
            .favorite(Some(favorite))
            .dont_recommend(capabilities.dont_recommend)
            .menu(track.map(track_target).filter(|_| menu))
            .disabled(track.is_none())
            .on_favorite(move |_, cx| {
                if let Some(key) = heart.clone() {
                    FavoritesModel::global(cx)
                        .update(cx, |favorites, cx| favorites.toggle(key, cx));
                }
            })
            .on_dont_recommend(move |_, cx| {
                if let Some(key) = dislike.clone() {
                    store::actions::dont_recommend(key, cx);
                }
            })
    }
}

/// The one thing a `Target` is needed for here, kept out of the render so it allocates once.
pub(crate) fn track_target(track: &api::TrackInfo) -> Target {
    Target::track(track.key.clone(), track.title.clone())
}

/// The playing track's cover as its menus offer it, named `Artist - Title` when saved.
pub(crate) fn track_picture(track: &api::TrackInfo) -> Option<Picture> {
    Picture::new(
        track.artwork.as_ref(),
        Pictured::Track {
            artist: track.artist.clone().into(),
            title: track.title.clone().into(),
        },
    )
}

/// `leaving` fading out where it stood while `arriving` fades in over it, `shown` of the way in.
pub(crate) fn crossfade(
    leaving: impl IntoElement,
    arriving: impl IntoElement,
    shown: f32,
) -> gpui_kit::Div {
    div()
        .relative()
        .flex()
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .right_0()
                .flex()
                .opacity(1. - shown)
                .child(leaving),
        )
        .child(
            div()
                .flex()
                .min_w_0()
                .w_full()
                .opacity(shown)
                .child(arriving),
        )
}
