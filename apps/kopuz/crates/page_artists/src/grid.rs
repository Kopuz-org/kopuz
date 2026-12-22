//! The artists grid: every credited name in the library, with the photo the daemon found for it.

use api::{ArtistInfo, ArtistPage, Table};
use components::format::t;
use components::format::t_with;
use components::{EmptyState, GridMode, IconButton, Loading, PageHeader, TileGrid, icons};
use config::{AlbumViewMode, ArtistSortField, SortCriterion};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div, px,
};
use store::{ConfigModel, LayoutModel, PlayerModel, Playing, Query, SourcesModel};

use crate::controls::{self, ViewModeKey};

const TILE: f32 = 160.;

/// The artists grid.
pub struct Artists {
    artists: Entity<Query<ArtistPage>>,
    // The order the listing was last asked for; the daemon sorts, so a new one is a new read.
    ordered: Vec<SortCriterion<ArtistSortField>>,
    grid: TileGrid,
    // Built on change, not per frame: render runs on every playhead tick.
    entries: Vec<ArtistInfo>,
    random_seed: Option<u64>,
    playing: Playing,
    _subscriptions: Vec<Subscription>,
}

fn shuffle_with_seed<T>(items: &mut [T], mut seed: u64) {
    for i in (1..items.len()).rev() {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let j = ((seed >> 33) as usize) % (i + 1);
        items.swap(i, j);
    }
}

impl Artists {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let ordered = controls::criteria::<ArtistSortField>(cx);
        // An album count is part of each row, so an album change is a change to the listing.
        let artists = cx.new(|cx| {
            Query::new(
                &[Table::Tracks, Table::Albums, Table::Artists],
                controls::artist_listing(&ordered),
                cx,
            )
        });
        let subscriptions = vec![
            cx.observe(&artists, |this, _, cx| this.reread(cx)),
            // The sort and the view mode live in the prefs, so a change there reorders the grid.
            cx.observe(&LayoutModel::global(cx), |this, _, cx| this.reorder(cx)),
            cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify()),
            // The player notifies on every tick, so only a change of what is marked is worth a frame.
            cx.observe(&PlayerModel::global(cx), |this, player, cx| {
                let marked = player.read(cx).track().map(Playing::of);
                let marked = marked.unwrap_or_default();
                if marked != this.playing {
                    this.playing = marked;
                    cx.notify();
                }
            }),
        ];
        let playing = PlayerModel::global(cx)
            .read(cx)
            .track()
            .map(Playing::of)
            .unwrap_or_default();
        Self {
            artists,
            ordered,
            // `gap-8` between round tiles.
            grid: TileGrid::new("artists-scroll")
                .gap(px(32.))
                .fallback(5)
                .stretch(true),
            entries: Vec::new(),
            random_seed: None,
            playing,
            _subscriptions: subscriptions,
        }
    }

    fn reshuffle(&mut self, cx: &mut Context<Self>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        self.random_seed = Some(
            self.random_seed
                .map_or(now, |prev| prev.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ now),
        );
        self.reread(cx);
    }

    fn reread(&mut self, cx: &mut Context<Self>) {
        // TODO(offline): filter to artists whose tracks are downloaded when offline.
        self.entries = self
            .artists
            .read(cx)
            .value()
            .map(|page| page.artists.clone())
            .unwrap_or_default();
        if let Some(seed) = self.random_seed {
            shuffle_with_seed(&mut self.entries, seed);
        }
        cx.notify();
    }

    /// Ask the daemon again when the order changed; anything else only repaints.
    fn reorder(&mut self, cx: &mut Context<Self>) {
        let wanted = controls::criteria::<ArtistSortField>(cx);
        if wanted != self.ordered {
            self.random_seed = None;
            self.artists.update(cx, |query, cx| {
                query.set_fetch(controls::artist_listing(&wanted), cx)
            });
            self.ordered = wanted;
        }
        cx.notify();
    }

    fn is_settled(&self, cx: &App) -> bool {
        self.artists.read(cx).is_settled()
    }
}

impl Render for Artists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timing = profile::render("artists");
        let settled = self.is_settled(cx);
        let mode = match controls::view_mode(ViewModeKey::Artists, cx) {
            AlbumViewMode::Grid => GridMode::Tiles,
            AlbumViewMode::List => GridMode::Rows,
        };
        let empty = self.entries.is_empty();
        let tile = self.grid.tile_width(px(TILE), cx);
        let slots = self.grid.slots();
        // Counts follow the sort, so the number shown is the one the grid is ordered by.
        let by_albums =
            self.ordered.first().map(|first| first.field) == Some(ArtistSortField::Albums);
        let offline = SourcesModel::global(cx).read(cx).offline_reads();

        let failure = self.artists.read(cx).error().map(store::human);
        let body = match (settled, empty, failure) {
            (_, true, Some(reason)) => EmptyState::failed(
                t("library_read_failed"),
                cx.listener(|this, _, _, cx| {
                    this.artists.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(reason)
            .flex()
            .into_any_element(),
            (false, true, None) => Loading::new().flex().into_any_element(),
            (true, true, None) if offline => EmptyState::offline().flex().into_any_element(),
            (true, true, None) => EmptyState::new(t("no_artists_found"))
                .icon(icons::MIC)
                .detail(t("add_music_to_get_started"))
                .action(t("add_source"), |_, _, cx| {
                    store::SetupModel::start_over(cx)
                })
                .flex()
                .into_any_element(),
            _ => div()
                .flex_1()
                .min_h_0()
                .child(
                    self.grid
                        .bands(
                            self.entries.len(),
                            tile,
                            mode,
                            move |this: &mut Artists, index, window, cx| {
                                let artist = &this.entries[index];
                                let here = this.playing.is_artist(&artist.key);
                                let slot = slots.slot(index, window);
                                let count = match by_albums {
                                    true => t_with(
                                        "album_count",
                                        &[("count", artist.album_count.into())],
                                    ),
                                    false => t_with(
                                        "track_count",
                                        &[("count", artist.track_count.into())],
                                    ),
                                };
                                match mode {
                                    GridMode::Tiles => components::artist_tile(artist)
                                        .size(tile)
                                        .subtitle(count)
                                        .playing(here)
                                        .slot(slot)
                                        .into_any_element(),
                                    GridMode::Rows => components::artist_row(artist)
                                        .thumb(store::ConfigModel::global(cx).read(cx).row_images())
                                        .detail(count)
                                        .playing(here)
                                        .slot(slot)
                                        .into_any_element(),
                                }
                            },
                        )
                        .keyboard(true)
                        .build(window, cx),
                )
                .into_any_element(),
        };

        components::page()
            .when(::theme::mobile::is_compact(cx), |page| page.px_4().pt_4())
            .child(
                PageHeader::new(t("artists"))
                    .action(
                        IconButton::new("artists-random-order", icons::SHUFFLE)
                            .lit(self.random_seed.is_some())
                            .tooltip(if self.random_seed.is_some() {
                                t("reshuffle")
                            } else {
                                t("random_order")
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.reshuffle(cx))),
                    )
                    .action(controls::view_mode_toggle(ViewModeKey::Artists, cx))
                    .action(controls::sort_control(
                        "artist-sort",
                        vec![
                            ArtistSortField::Name,
                            ArtistSortField::Tracks,
                            ArtistSortField::Albums,
                        ],
                        cx,
                    )),
            )
            .child(body)
    }
}
