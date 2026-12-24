//! One artist: the tracks showcase, or their albums.

use std::cell::Cell;
use std::rc::Rc;

use api::{
    AlbumInfo, AlbumPage, ArtworkTarget, SimilarArtist, SourceCapabilities, Table, TrackInfo,
    TrackPage,
};
use components::album_collection::available_fields;
use components::format::{t, t_with, total_duration};
use components::track_list::beside;
use components::track_sort::{Column, next_sort, sort_tracks};
use components::{
    AlbumCollection, DetailActions, DetailHeader, EmptyState, GridMode, HeaderLayout, Loading,
    Picture, TrackActions, TrackHeader, TrackList, TrackListEvent, TrackListOptions, icons, menus,
};
use config::{AlbumSortField, AlbumViewMode, SortCriterion, SortDirection};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div, px, rems,
};
use store::{
    ConfigModel, DownloadsModel, LayoutModel, Offline, Pictured, PlayerModel, Query, SourcesModel,
    Target, actions,
};

use crate::controls::{self, ViewModeKey};

mod about;
/// The photo on a phone, where the header stacks into a column above the listing.
const PHONE_COVER: Pixels = px(128.);
/// A window shorter than this gives the hero less room, as the header itself does at `CRAMPED_HEIGHT`.
const SHORT: Pixels = px(760.);

/// One artist from the library: tracks and albums.
pub struct ArtistDetail {
    key: String,
    /// What the integration plugins turned on draw under the artist's albums and tracks.
    plugin_panels: Entity<components::plugin_ui::PluginPanels>,
    tracks: Entity<Query<TrackPage>>,
    detail: Entity<Query<api::ArtistDetail>>,
    // What the source says of the artist; empty for a source without artist info.
    info: Entity<Query<Option<api::ArtistInfoView>>>,
    about_open: bool,
    // The About view is picked per page; tracks or albums is the remembered pref.
    showing_about: bool,
    about_scroll: gpui_kit::ScrollHandle,
    list: Entity<TrackList>,
    column: Option<(Column, SortDirection)>,
    // Derived once per change, not once per frame.
    keys: Rc<[String]>,
    total_ms: Option<u64>,
    offline: Offline,
    billed: Entity<Query<AlbumPage>>,
    // The order the albums were last asked for; the daemon sorts, so a new one is a new read.
    asked: Vec<SortCriterion<AlbumSortField>>,
    albums: Rc<[AlbumInfo]>,
    appears_on: Rc<[AlbumInfo]>,
    appears_on_ids: Vec<String>,
    _appears_on: Option<Task<()>>,
    album_fields: Vec<AlbumSortField>,
    collection: AlbumCollection,
    similar: Option<Vec<SimilarArtist>>,
    asked_similar: Option<String>,
    _similar: Option<Task<()>>,
    /// A phone's header folds into a slim bar once the rows scroll, so it stops covering them.
    collapsed: bool,
    header_height: Rc<Cell<Pixels>>,
    /// Whether the track list is narrow enough to draw two-line rows, which have no column header.
    stacked: bool,
    _subscriptions: Vec<Subscription>,
}

impl ArtistDetail {
    pub fn new(key: String, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let artist = key.clone();
        let tracks = cx.new(|cx| {
            Query::new(
                &[Table::Tracks],
                move |api| {
                    let artist = artist.clone();
                    async move { api.artist_tracks(artist, store::all()).await }
                },
                cx,
            )
        });
        let artist = key.clone();
        let detail = cx.new(|cx| {
            Query::new(
                &[Table::Tracks, Table::Albums, Table::Artists],
                move |api| {
                    let artist = artist.clone();
                    async move { api.artist(artist).await }
                },
                cx,
            )
        });
        let artist = key.clone();
        let info = cx.new(|cx| {
            Query::new(
                &[],
                move |api| {
                    let artist = artist.clone();
                    async move { api.artist_info(artist).await }
                },
                cx,
            )
        });
        let asked = controls::criteria::<AlbumSortField>(cx);
        let billed = cx.new(|cx| {
            Query::new(
                &[Table::Albums, Table::Tracks],
                controls::album_listing(key.clone(), &asked),
                cx,
            )
        });
        let list = cx.new(TrackList::new);
        commands::bind_track_list(&list, cx);
        let subscriptions = vec![
            cx.observe(&tracks, |this, _, cx| this.sync_rows(cx)),
            cx.observe(&billed, |this, _, cx| this.rebuild_albums(cx)),
            cx.observe(&detail, |this, _, cx| this.ask_similar(cx)),
            cx.observe(&info, |_, _, cx| cx.notify()),
            cx.observe(&LayoutModel::global(cx), |this, _, cx| {
                this.reorder_albums(cx);
                this.ask_similar(cx);
                cx.notify();
            }),
            cx.observe(&ConfigModel::global(cx), |this, _, cx| this.sync_rows(cx)),
            cx.observe(&SourcesModel::global(cx), |this, _, cx| this.sync_rows(cx)),
            cx.observe(&DownloadsModel::global(cx), |this, _, cx| {
                this.refresh_offline(cx);
                cx.notify();
            }),
            PlayerModel::observe_now_playing(cx),
            cx.subscribe(&list, Self::on_list_event),
            cx.observe(&list, |this, list, cx| {
                let list = list.read(cx);
                let (collapsed, stacked) = (
                    components::phone::folds(
                        this.collapsed,
                        list.scrolled(),
                        list.scroll_room(),
                        this.header_height.get(),
                    ),
                    list.stacked(),
                );
                if (collapsed, stacked) != (this.collapsed, this.stacked) {
                    this.collapsed = collapsed;
                    this.stacked = stacked;
                    cx.notify();
                }
            }),
        ];
        let plugin_panels = cx.new(|cx| {
            components::plugin_ui::PluginPanels::new(api::PanelTarget::Artist(key.clone()), cx)
        });
        // Its panels load after the page and come and go with their plugins.
        cx.observe(&plugin_panels, |_, _, cx| cx.notify()).detach();
        let mut collection = AlbumCollection::new("artist-albums-scroll");
        collection.set_dated(true);
        collection.set_on_play(|album, _, cx| {
            let id = album.id.clone();
            actions::play_context(api::QueueContext::Album { id }, None, cx)
        });
        Self {
            plugin_panels,
            key,
            tracks,
            detail,
            info,
            about_open: false,
            showing_about: false,
            about_scroll: gpui_kit::ScrollHandle::new(),
            list,
            column: None,
            keys: Rc::from([]),
            total_ms: None,
            offline: Offline::default(),
            billed,
            asked,
            albums: Rc::from([]),
            appears_on: Rc::from([]),
            appears_on_ids: Vec::new(),
            _appears_on: None,
            album_fields: Vec::new(),
            collection,
            similar: None,
            asked_similar: None,
            _similar: None,
            collapsed: false,
            header_height: Rc::default(),
            stacked: false,
            _subscriptions: subscriptions,
        }
    }

    fn on_list_event(
        &mut self,
        list: Entity<TrackList>,
        event: &TrackListEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TrackListEvent::Play(index) => {
                let keys = list.read(cx).keys();
                actions::play_listing(keys, *index, cx);
            }
            TrackListEvent::Delete(keys) => delete_tracks(keys.clone(), cx),
            _ => cx.notify(),
        }
    }

    fn sync_rows(&mut self, cx: &mut Context<Self>) {
        let row_actions = TrackActions {
            remove_from_playlist: false,
            delete: capabilities(cx).delete_from_disk,
            reorder: false,
        };
        let rows: Vec<TrackInfo> = self
            .rows(cx)
            .into_iter()
            .map(|row| beside(row, &self.key))
            .collect();
        let options = TrackListOptions {
            show_index: true,
            show_cover: true,
            show_album: true,
            show_artist: rows.iter().any(|row| !row.artist.is_empty()),
            track_numbers: false,
            selectable: true,
            ..TrackListOptions::default()
        };
        self.keys = rows.iter().map(|row| row.key.clone()).collect();
        self.total_ms = api::total_duration_secs(&rows).map(|secs| secs * 1000);
        self.refresh_offline(cx);
        self.list.update(cx, |list, cx| {
            list.set_options(options, cx);
            list.set_actions(row_actions, cx);
            list.set_rows(rows, cx);
        });
        self.sync_appears_on(cx);
        cx.notify();
    }

    fn refresh_offline(&mut self, cx: &App) {
        self.offline = DownloadsModel::global(cx).read(cx).offline(&self.keys);
    }

    /// The artist's albums as the daemon listed them, and which orders are worth offering.
    fn rebuild_albums(&mut self, cx: &mut Context<Self>) {
        let albums: Vec<AlbumInfo> = self
            .billed
            .read(cx)
            .value()
            .map(|page| page.albums.clone())
            .unwrap_or_default();
        self.album_fields = available_fields(&albums, false);
        self.albums = albums.into();
        self.sync_appears_on(cx);
        cx.notify();
    }

    /// Albums where this artist appears on at least one track (features, compilations)
    /// without being the album's primary billed artist.
    fn sync_appears_on(&mut self, cx: &mut Context<Self>) {
        let billed_ids: std::collections::HashSet<&str> =
            self.albums.iter().map(|album| album.id.as_str()).collect();
        let mut wanted = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for track in self.rows(cx) {
            if !track.album_id.is_empty()
                && !billed_ids.contains(track.album_id.as_str())
                && seen.insert(track.album_id.clone())
            {
                wanted.push(track.album_id);
            }
        }
        if wanted == self.appears_on_ids {
            return;
        }
        self.appears_on_ids = wanted.clone();
        if wanted.is_empty() {
            self.appears_on = Rc::from([]);
            self._appears_on = None;
            return;
        }
        let call = store::Link::global(cx).call(move |api| async move {
            let page = api
                .albums(
                    api::AlbumQuery {
                        ids: Some(wanted),
                        ..Default::default()
                    },
                    store::all(),
                )
                .await?;
            Ok(page.albums)
        });
        self._appears_on = Some(cx.spawn(async move |this, cx| {
            if let Ok(found) = call.await {
                this.update(cx, |this, cx| {
                    this.appears_on = found.into();
                    this._appears_on = None;
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// Ask the daemon again when the albums' order changed.
    fn reorder_albums(&mut self, cx: &mut Context<Self>) {
        let wanted = controls::criteria::<AlbumSortField>(cx);
        if wanted == self.asked {
            return;
        }
        let listing = controls::album_listing(self.key.clone(), &wanted);
        self.billed
            .update(cx, |query, cx| query.set_fetch(listing, cx));
        self.asked = wanted;
    }

    fn rows(&self, cx: &App) -> Vec<TrackInfo> {
        let mut rows = self
            .tracks
            .read(cx)
            .value()
            .map(|page| page.items.clone())
            .unwrap_or_default();
        // The daemon's re-read lands after offline mode switches, so the rows held until then are kept to copies here too.
        if SourcesModel::global(cx).read(cx).offline_reads() {
            rows.retain(|row| row.offline || row.cached);
        }
        if let Some((column, direction)) = self.column {
            sort_tracks(&mut rows, column, direction);
        }
        rows
    }

    fn toggle_column(&mut self, column: Column, cx: &mut Context<Self>) {
        self.column = next_sort(self.column, column);
        self.sync_rows(cx);
    }

    fn artwork(&self, cx: &App) -> Option<api::ArtworkRef> {
        self.detail.read(cx).value()?.info.artwork.clone()
    }

    /// Blank until the daemon answers: the key carries no display name.
    fn ask_similar(&mut self, cx: &mut Context<Self>) {
        if !store::layout(cx).interface.similar_artists {
            self.similar = None;
            self.asked_similar = None;
            return;
        }
        let name = self.name(cx).to_string();
        if name.is_empty() || self.asked_similar.as_deref() == Some(name.as_str()) {
            return;
        }
        self.asked_similar = Some(name.clone());
        let call =
            store::Link::global(cx).call(move |api| async move { api.similar_artists(name).await });
        self._similar = Some(cx.spawn(async move |this, cx| {
            let found = call.await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(found) => this.similar = Some(found),
                    Err(error) => tracing::debug!(%error, "no similar artists"),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// A button per plugin panel, each opening it in a sheet: the list below fills the page, so a panel inline would squeeze it.
    fn plugin_section(&self, cx: &App) -> Option<AnyElement> {
        let panels = self.plugin_panels.read(cx).drawn(cx);
        if panels.is_empty() {
            return None;
        }
        let target = api::PanelTarget::Artist(self.key.clone());
        Some(
            h_flex()
                .flex_none()
                .flex_wrap()
                .gap_2()
                .children(panels.into_iter().map(|panel| {
                    let target = target.clone();
                    Button::new(SharedString::from(format!(
                        "artist-plugin-{}-{}",
                        panel.plugin, panel.id
                    )))
                    .custom(components::style::soft_button(cx.theme().foreground, cx))
                    .small()
                    .label(SharedString::from(panel.title.clone()))
                    .on_click(move |_, window, cx| {
                        components::plugin_ui::PluginPanels::open_sheet(
                            target.clone(),
                            panel.clone(),
                            window,
                            cx,
                        )
                    })
                }))
                .into_any_element(),
        )
    }

    fn name(&self, cx: &App) -> SharedString {
        self.detail
            .read(cx)
            .value()
            .map(|detail| SharedString::from(detail.info.name.clone()))
            .unwrap_or_default()
    }
}

impl Render for ArtistDetail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let albums_view = controls::albums_first(cx);
        // About gets its own view: above the tracks it left the list a sliver.
        let about = self.about(cx);
        let has_about = about.is_some();
        let failed = {
            let detail = self.detail.read(cx);
            detail
                .value()
                .is_none()
                .then(|| detail.error().cloned())
                .flatten()
        };
        let body = if let Some(error) = failed {
            match error.code {
                api::ErrorCode::NotFound => EmptyState::new(t("artist_not_found"))
                    .icon(icons::MIC)
                    .into_any_element(),
                _ => EmptyState::failed(
                    t_with(
                        "artist_load_failed",
                        &[("error", store::human(&error).to_string().into())],
                    ),
                    cx.listener(|this, _, _, cx| {
                        this.detail.update(cx, |query, cx| query.refresh(cx));
                    }),
                )
                .into_any_element(),
            }
        } else if let Some(about) = about.filter(|_| self.showing_about) {
            self.about_view(about, cx)
        } else if albums_view {
            self.albums_view(has_about, window, cx)
        } else {
            self.tracks_view(has_about, window, cx)
        };
        components::page()
            .gap_6()
            .when(::theme::mobile::is_compact(cx), |page| {
                page.px_4().pt_4().gap_3()
            })
            .child(body)
    }
}

impl ArtistDetail {
    /// Tracks, Albums and About under the hero, with whatever else the view has on the right.
    fn toolbar(
        &self,
        has_about: bool,
        trailing: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let albums_view = controls::albums_first(cx);
        let page = cx.entity().downgrade();
        h_flex()
            .w_full()
            .flex_none()
            .justify_between()
            .items_center()
            .gap_2()
            .child(controls::view_order_toggle(
                albums_view,
                has_about.then_some(self.showing_about),
                move |showing, cx| {
                    page.update(cx, |page, cx| {
                        page.showing_about = showing;
                        cx.notify();
                    })
                    .ok();
                },
            ))
            .children(trailing)
            .into_any_element()
    }

    fn about_view(&mut self, about: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let toolbar = self.toolbar(true, None, cx);
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_12()
            .child(self.hero(cx))
            .child(toolbar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("artist-about")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.about_scroll)
                            .child(about),
                    )
                    .child(components::scroll::bar(
                        "artist-about-scrollbar",
                        &self.about_scroll,
                    )),
            )
            .into_any_element()
    }

    fn tracks_view(
        &mut self,
        has_about: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let short = window.viewport_size().height < SHORT;
        let count = self.keys.len();
        let selecting = self.list.read(cx).is_selecting();
        let settled = self.tracks.read(cx).is_settled();
        let compact = ::theme::mobile::is_compact(cx);
        let offline = SourcesModel::global(cx).read(cx).offline_reads();
        let failure = self.tracks.read(cx).error().map(store::human);
        let body = if let Some(reason) = failure.filter(|_| count == 0) {
            EmptyState::failed(
                t("library_read_failed"),
                cx.listener(|this, _, _, cx| {
                    this.tracks.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(reason)
            .flex()
            .into_any_element()
        } else if !settled && count == 0 {
            Loading::new().flex().into_any_element()
        } else if count == 0 && offline {
            EmptyState::offline().flex().into_any_element()
        } else if count == 0 {
            EmptyState::new(t("no_tracks_found"))
                .icon(icons::MUSIC)
                .flex()
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .when(!compact && !self.stacked, |body| {
                    body.child(self.column_header(count, cx))
                })
                .child(div().flex_1().min_h_0().child(self.list.clone()))
                .into_any_element()
        };
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .map(|view| match (compact, short) {
                (true, _) => view.gap_4(),
                (false, true) => view.gap_6(),
                (false, false) => view.gap_12(),
            })
            .child(
                match self.collapsed && store::layout(cx).interface.compact_folding_headers {
                    true => {
                        let keys = self.keys.clone();
                        let artwork = self.artwork(cx);
                        components::phone::slim_header(
                            "artist-slim",
                            self.name(cx),
                            artwork.as_ref(),
                            true,
                            move |_, cx| commands::play_all(&keys, cx),
                            cx,
                        )
                    }
                    false => components::phone::foldable(self.hero(cx), &self.header_height),
                },
            )
            .children(self.plugin_section(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .child(self.toolbar(has_about, None, cx))
                    .child(body),
            )
            .when(selecting, |view| view.child(self.selection_bar(cx)))
            .into_any_element()
    }

    fn hero(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.detail.read(cx).is_settled() {
            return components::detail_header_skeleton(
                components::skin::arrangement().pages.hero,
                true,
                cx,
            )
            .into_any_element();
        }
        let tracks_settled = self.tracks.read(cx).is_settled();
        let album_count = self
            .detail
            .read(cx)
            .value()
            .map(|detail| detail.info.album_count as usize);
        let capabilities = capabilities(cx);
        let artwork = self.artwork(cx);
        let artist = self.key.clone();
        let radio_key = self.key.clone();
        let name = self.name(cx);
        let picture = Picture::new(artwork.as_ref(), Pictured::Artist(name.clone()));
        let menu = menus::menu_for(Target::Artist {
            key: self.key.clone(),
            name: name.clone(),
        });
        let folded = self.collapsed;
        DetailHeader::new(name)
            .folded(folded)
            .round(true)
            .when(::theme::mobile::is_compact(cx), |header| {
                header.layout(HeaderLayout::Column).size(PHONE_COVER)
            })
            .artwork(artwork.as_ref())
            .placeholder(icons::MIC)
            .cover_menu(menu, picture)
            .when(capabilities.edit_tags, |header| {
                header.on_cover("artist-photo", Some(t("change_photo")), move |_, cx| {
                    store::pick_and_upload(ArtworkTarget::Artist(artist.clone()), cx)
                })
            })
            .when_some(album_count, |header, count| {
                header.meta(t_with("album_count", &[("count", count.into())]))
            })
            .when(tracks_settled, |header| {
                header.meta(t_with(
                    "showcase_song_count",
                    &[("count", self.keys.len().into())],
                ))
            })
            .when_some(self.total_ms, |header, total| {
                header.meta(total_duration(total))
            })
            .action(
                DetailActions::new("artist", self.keys.clone())
                    .offline(self.offline)
                    .shuffle_play(commands::shuffle_play)
                    .play(commands::play_all)
                    .artist_radio(move |_, _, cx| {
                        actions::start_artist_radio(radio_key.clone(), cx)
                    })
                    .download(commands::set_offline),
            )
            .into_any_element()
    }

    fn column_header(&mut self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let list = self.list.read(cx);
        let all_selected = count > 0 && count == list.selected_count();
        let active = self
            .column
            .map(|(column, direction)| (column.id(), direction == SortDirection::Desc));
        TrackHeader::new("artist-header", list.layout())
            .sort(
                active,
                |id| Column::parse(id).is_some(),
                cx.listener(|this, id: &str, _, cx| {
                    if let Some(column) = Column::parse(id) {
                        this.toggle_column(column, cx);
                    }
                }),
            )
            .select_all(
                all_selected,
                cx.listener(move |this, checked: &bool, _, cx| {
                    this.list.update(cx, |list, cx| {
                        if *checked {
                            list.select_all(cx);
                        } else {
                            list.clear_selection(cx);
                        }
                    });
                }),
            )
            .into_any_element()
    }

    fn selection_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (keys, first) = {
            let list = self.list.read(cx);
            let keys = list.selected_keys();
            let first = list
                .rows()
                .iter()
                .find(|row| keys.first() == Some(&row.key))
                .map(|row| row.title.clone())
                .unwrap_or_default();
            (keys, first)
        };
        let picked = keys.iter().cloned().map(SharedString::from).collect();
        let (acted, cancelled) = (self.list.downgrade(), self.list.downgrade());
        let bar = commands::selection_bar(
            "artist-selection",
            keys.len(),
            Target::selection(picked, first),
            move |command, target, window, cx| {
                command.perform(target, window, cx);
                acted.update(cx, |list, cx| list.clear_selection(cx)).ok();
            },
            cx,
        )
        .lift(rems(6.))
        .on_cancel(move |_, cx| {
            cancelled
                .update(cx, |list, cx| list.clear_selection(cx))
                .ok();
        });
        let bar = match capabilities(cx).delete_from_disk {
            true => bar.on_delete(move |_, cx| delete_tracks(keys.clone(), cx)),
            false => bar,
        };
        bar.into_any_element()
    }

    fn albums_view(
        &mut self,
        has_about: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let short = window.viewport_size().height < SHORT;
        let mode = match controls::view_mode(ViewModeKey::ArtistAlbums, cx) {
            AlbumViewMode::Grid => GridMode::Tiles,
            AlbumViewMode::List => GridMode::Rows,
        };
        let playing = PlayerModel::global(cx)
            .read(cx)
            .track()
            .filter(|track| !track.album_id.is_empty())
            .map(|track| SharedString::from(track.album_id.clone()));
        self.collection.set_playing(playing);
        let settled = self.billed.read(cx).is_settled();
        let empty = self.albums.is_empty() && self.appears_on.is_empty();
        let failure = self.billed.read(cx).error().map(store::human);

        let muted = cx.theme().muted_foreground;
        let appears_section = (!self.appears_on.is_empty()).then(|| {
            let albums = self.appears_on.clone();
            v_flex()
                .w_full()
                .gap_3()
                .pt_4()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(muted)
                        .child(t("appears_on")),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_3()
                        .children(albums.iter().map(|album| {
                            let id = album.id.clone();
                            let title = SharedString::from(album.title.clone());
                            let artist = SharedString::from(album.artist.clone());
                            let year = (album.year > 0).then(|| album.year.to_string());
                            let sub = match year {
                                Some(year) => SharedString::from(format!("{artist} · {year}")),
                                None => artist,
                            };
                            v_flex()
                                .id(SharedString::from(format!("appears-on-{id}")))
                                .w(px(148.))
                                .gap_1p5()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    store::Navigator::global(cx).update(cx, |nav, cx| {
                                        nav.go(store::Route::Album(id.clone().into()), cx);
                                    });
                                })
                                .child(
                                    components::Cover::new(album.artwork.as_ref())
                                        .size(px(148.))
                                        .rounded(components::style::cover_radius()),
                                )
                                .child(div().w_full().truncate().text_sm().child(title))
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(sub),
                                )
                        })),
                )
        });

        let body = if let Some(reason) = failure.filter(|_| empty) {
            EmptyState::failed(
                t("library_read_failed"),
                cx.listener(|this, _, _, cx| {
                    this.billed.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(reason)
            .flex()
            .into_any_element()
        } else if !settled && empty {
            Loading::new().flex().into_any_element()
        } else if empty {
            EmptyState::new(t("no_albums_found"))
                .icon(icons::DISC)
                .flex()
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .when(!self.albums.is_empty(), |col| {
                    col.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(self.collection.bands::<Self>(
                                self.albums.clone(),
                                mode,
                                window,
                                cx,
                            )),
                    )
                })
                .children(appears_section.map(|sec| {
                    div()
                        .id("artist-appears-on-scroll")
                        .max_h(px(280.))
                        .overflow_y_scroll()
                        .child(sec)
                }))
                .into_any_element()
        };

        let controls = h_flex()
            .gap_2()
            .items_center()
            .child(controls::view_mode_toggle(ViewModeKey::ArtistAlbums, cx))
            .child(controls::sort_control(
                "artist-album-sort",
                self.album_fields.clone(),
                cx,
            ))
            .into_any_element();
        let toolbar = self.toolbar(has_about, Some(controls), cx);

        v_flex()
            .flex_1()
            .min_h_0()
            .map(|view| match (::theme::mobile::is_compact(cx), short) {
                (true, _) => view.gap_4(),
                (false, true) => view.gap_6(),
                (false, false) => view.gap_12(),
            })
            .child(self.hero(cx))
            .children(self.plugin_section(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .child(toolbar)
                    .child(body),
            )
            .into_any_element()
    }
}

fn delete_tracks(keys: Vec<String>, cx: &mut App) {
    let from_disk = capabilities(cx).delete_from_disk;
    actions::run(cx, move |api| async move {
        api.delete_tracks(keys, from_disk).await
    });
}

fn capabilities(cx: &App) -> SourceCapabilities {
    let model = SourcesModel::global(cx);
    model.read(cx).capabilities()
}
