//! The header controls of the artist page: view mode, stacked sort, and Tracks⇄Albums.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use api::{AlbumPage, AlbumQuery, ApiError, KopuzApi};
use components::format::t;
use components::{Segment, Segmented, SortControl};
use config::{AlbumSortField, AlbumViewMode, ArtistViewOrder, SortCriterion, UiPrefs};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, IntoElement};
use store::LayoutModel;

/// A sortable field: its label, and the pref the criteria stack lives under.
pub trait SortTarget: Copy + PartialEq + std::fmt::Debug + 'static {
    fn label_key(self) -> &'static str;
    fn read(config: &UiPrefs) -> Vec<SortCriterion<Self>>;
    fn write(config: &mut UiPrefs, criteria: Vec<SortCriterion<Self>>);
}

impl SortTarget for AlbumSortField {
    fn label_key(self) -> &'static str {
        match self {
            Self::Title => "sort_field_title",
            Self::Artist => "sort_field_artist",
            Self::Year => "sort_field_year",
            Self::Genre => "sort_field_genre",
            Self::RecentlyAdded => "sort_field_date_added",
            Self::TrackCount => "sort_field_tracks",
            Self::LastPlayed => "sort_field_last_played",
        }
    }

    fn read(config: &UiPrefs) -> Vec<SortCriterion<Self>> {
        config.artist_album_sort.clone()
    }

    fn write(config: &mut UiPrefs, criteria: Vec<SortCriterion<Self>>) {
        config.artist_album_sort = criteria;
    }
}

pub type Listing<T> = Pin<Box<dyn Future<Output = Result<T, ApiError>> + Send>>;

/// The albums billed to `artist`, in the order `criteria` stack up to, sorted by the daemon.
pub fn album_listing(
    artist: String,
    criteria: &[SortCriterion<AlbumSortField>],
) -> impl Fn(Arc<dyn KopuzApi>) -> Listing<AlbumPage> + 'static {
    let query = AlbumQuery {
        artist_key: Some(artist),
        sort: criteria.to_vec(),
        ..AlbumQuery::default()
    };
    move |api| {
        let query = query.clone();
        Box::pin(async move { api.albums(query, store::all()).await })
    }
}

/// Read the criteria stack a control edits; the defaults until the daemon's prefs load.
pub fn criteria<F: SortTarget>(cx: &App) -> Vec<SortCriterion<F>> {
    let model = LayoutModel::global(cx);
    F::read(&model.read(cx).get().ui)
}

/// How the artist's albums are laid out.
pub fn view_mode(cx: &App) -> AlbumViewMode {
    let model = LayoutModel::global(cx);
    model.read(cx).get().ui.artist_album_view_mode
}

/// Whether an artist's page opens on their albums rather than their tracks.
pub fn albums_first(cx: &App) -> bool {
    LayoutModel::global(cx).read(cx).get().ui.artist_view_order == ArtistViewOrder::Albums
}

/// Grid ⇄ list, for the artist's albums.
pub fn view_mode_toggle(cx: &App) -> impl IntoElement {
    let grid = view_mode(cx) == AlbumViewMode::Grid;
    components::view_toggle("artist-albums-view", grid, |grid, cx| {
        let mode = match grid {
            true => AlbumViewMode::Grid,
            false => AlbumViewMode::List,
        };
        LayoutModel::edit(cx, |layout| layout.ui.artist_album_view_mode = mode)
    })
    .pill(true)
}

/// The stacked sort: the first field decides, the rest break ties, name always last.
pub fn sort_control<F: SortTarget>(
    id: &'static str,
    available: Vec<F>,
    cx: &App,
) -> impl IntoElement {
    SortControl::new(id, criteria::<F>(cx))
        .fields(
            available
                .into_iter()
                .map(|field| (field, t(field.label_key()))),
        )
        .on_change(|criteria, cx| {
            LayoutModel::edit(cx, move |layout| F::write(&mut layout.ui, criteria))
        })
}

/// Tracks ⇄ albums (the `artist_view_order` pref), plus About when `about` is set.
pub fn view_order_toggle(
    albums: bool,
    about: Option<bool>,
    show_about: impl Fn(bool, &mut App) + 'static,
) -> impl IntoElement {
    let selected = match about {
        Some(true) => ABOUT_SEGMENT,
        _ => usize::from(albums),
    };
    Segmented::new("artist-order")
        .pill(true)
        .segment(Segment::new("tracks").label(t("tracks")))
        .segment(Segment::new("albums").label(t("albums")))
        .when(about.is_some(), |toggle| {
            toggle.segment(Segment::new("about").label(t("artist_about")))
        })
        .selected(Some(selected))
        .on_select(move |index, _, cx| {
            show_about(*index == ABOUT_SEGMENT, cx);
            let order = match index {
                0 => ArtistViewOrder::Tracks,
                1 => ArtistViewOrder::Albums,
                _ => return,
            };
            LayoutModel::edit(cx, move |layout| layout.ui.artist_view_order = order)
        })
}

const ABOUT_SEGMENT: usize = 2;
