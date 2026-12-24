//! One playlist's tracks, its cover, and what the source lets you do to it.

use std::cell::Cell;
use std::rc::Rc;

use api::{ArtworkTarget, PlaylistCapability, PlaylistReorder, QueueContext, Table, TrackInfo};
use components::format::{t, t_with};
use components::track_list::{
    NowPlaying, TrackActions, TrackList, TrackListEvent, TrackListOptions,
};
use components::{
    DetailActions, DetailHeader, EmptyState, HeaderLayout, IconButton, IconTone, MenuButton,
    MenuVariant, Picture, TrackHeader, detail_header_skeleton, icons, menus,
};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use link::Link;
use store::{
    DownloadsModel, Navigator, Offline, Pictured, PlaylistsModel, Query, QueueModel, Route,
    SourcesModel, Target, actions,
};

/// The cover on a phone, where the header stacks into a column above the tracks.
const PHONE_COVER: Pixels = px(128.);
/// The select-all button matches the header's other round actions.
const SELECT_ALL: Pixels = px(48.);

pub struct PlaylistDetail {
    id: SharedString,
    keys: Rc<[String]>,
    offline: Offline,
    tracks: Entity<Query<Vec<TrackInfo>>>,
    list: Entity<TrackList>,
    refreshed: bool,
    /// A phone's header folds into a slim bar once the rows scroll, so it stops covering them.
    collapsed: bool,
    header_height: Rc<Cell<Pixels>>,
    /// Whether the track list is narrow enough to draw two-line rows, which have no column header.
    stacked: bool,
    _subscriptions: Vec<Subscription>,
}

impl PlaylistDetail {
    pub fn new(id: SharedString, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let playlists = PlaylistsModel::global(cx);
        let keys = playlists
            .read(cx)
            .playlist(&id)
            .map(|playlist| playlist.track_keys.clone())
            .unwrap_or_default();
        let tracks = cx.new(|cx| {
            let keys = keys.clone();
            Query::new(
                &[Table::Tracks, Table::Playlists],
                move |api| {
                    let keys = keys.clone();
                    async move { api.tracks_by_keys(keys).await }
                },
                cx,
            )
        });
        // The same song queued from elsewhere should not light up here.
        let list = cx.new(|cx| {
            TrackList::new(cx)
                .with_queue_context(QueueContext::Playlist { id: id.to_string() })
                .with_options(TrackListOptions {
                    now_playing: NowPlaying::WhenQueued,
                    ..TrackListOptions::default()
                })
        });
        commands::bind_track_list(&list, cx);
        let sources = SourcesModel::global(cx);
        let navigator = Navigator::global(cx);
        let subscriptions = vec![
            cx.observe(&tracks, |this, _, cx| this.adopt_rows(cx)),
            cx.subscribe(&list, Self::on_list_event),
            cx.observe(&navigator, |this, navigator, cx| {
                if matches!(
                    navigator.read(cx).current(),
                    Route::Playlist(id) if id == &this.id.to_string()
                ) {
                    this.refreshed = false;
                    this.request_refresh(cx);
                }
            }),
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
            cx.observe(&playlists, |this, _, cx| {
                this.sync_keys(cx);
                cx.notify();
            }),
            cx.observe(&sources, |this, _, cx| {
                this.apply_capabilities(cx);
                this.request_refresh(cx);
                cx.notify();
            }),
            cx.observe(&DownloadsModel::global(cx), |this, _, cx| {
                this.refresh_offline(cx);
                cx.notify();
            }),
            cx.observe(&store::LayoutModel::global(cx), |_, _, cx| cx.notify()),
        ];
        let mut detail = Self {
            id,
            keys: keys.into(),
            offline: Offline::default(),
            tracks,
            list,
            refreshed: false,
            collapsed: false,
            header_height: Rc::default(),
            stacked: false,
            _subscriptions: subscriptions,
        };
        detail.refresh_offline(cx);
        detail.apply_capabilities(cx);
        detail.request_refresh(cx);
        detail.adopt_rows(cx);
        detail
    }

    fn refresh_offline(&mut self, cx: &gpui_kit::App) {
        self.offline = DownloadsModel::global(cx).read(cx).offline(&self.keys);
    }

    /// A server playlist's contents are filled in by the daemon; this only asks, once.
    fn request_refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshed || !SourcesModel::global(cx).read(cx).capabilities().sync {
            return;
        }
        self.refreshed = true;
        let id = self.id.to_string();
        Link::global(cx).fire(cx, "refresh playlist", move |api| async move {
            api.refresh_playlist(id).await
        });
    }

    fn apply_capabilities(&mut self, cx: &mut Context<Self>) {
        let capabilities = SourcesModel::global(cx).read(cx).capabilities();
        self.list.update(cx, |list, cx| {
            list.set_actions(
                TrackActions {
                    remove_from_playlist: capabilities.playlists != PlaylistCapability::None,
                    delete: capabilities.delete_from_disk,
                    reorder: capabilities.playlists == PlaylistCapability::Reorder,
                },
                cx,
            )
        });
    }

    fn sync_keys(&mut self, cx: &mut Context<Self>) {
        let playlists = PlaylistsModel::global(cx);
        let Some(keys) = playlists
            .read(cx)
            .playlist(&self.id)
            .map(|playlist| playlist.track_keys.clone())
        else {
            return;
        };
        if *keys == *self.keys {
            return;
        }
        self.keys = keys.clone().into();
        self.refresh_offline(cx);
        self.tracks.update(cx, |query, cx| {
            query.set_fetch(
                move |api| {
                    let keys = keys.clone();
                    async move { api.tracks_by_keys(keys).await }
                },
                cx,
            )
        });
    }

    fn adopt_rows(&mut self, cx: &mut Context<Self>) {
        let rows = self.tracks.read(cx).value().cloned().unwrap_or_default();
        self.list.update(cx, |list, cx| list.set_rows(rows, cx));
        cx.notify();
    }

    fn on_list_event(
        &mut self,
        _: Entity<TrackList>,
        event: &TrackListEvent,
        cx: &mut Context<Self>,
    ) {
        let id = self.id.to_string();
        match event {
            TrackListEvent::Play(index) => {
                if self.list.read(cx).matches_queue(cx) {
                    QueueModel::global(cx)
                        .update(cx, |queue, cx| queue.jump_physical(*index as u32, cx));
                } else {
                    actions::play_context(QueueContext::Playlist { id }, Some(*index as u32), cx);
                }
            }
            TrackListEvent::RemoveFromPlaylist(indices) => self.remove_rows(indices.clone(), cx),
            TrackListEvent::Delete(keys) => {
                let keys = keys.clone();
                let from_disk = SourcesModel::global(cx)
                    .read(cx)
                    .capabilities()
                    .delete_from_disk;
                actions::run(cx, move |api| async move {
                    api.delete_tracks(keys, from_disk).await
                });
            }
            TrackListEvent::Reorder { from, to } => {
                let reorder = PlaylistReorder {
                    from: *from as u32,
                    to: *to as u32,
                };
                actions::run(cx, move |api| async move {
                    api.reorder_playlist(id, reorder).await
                });
            }
            TrackListEvent::SelectionChanged => cx.notify(),
            // Queueing and favoriting are answered by commands::bind_track_list.
            TrackListEvent::PlayNext(_)
            | TrackListEvent::Queue(_)
            | TrackListEvent::ToggleFavorite(_) => {}
        }
    }

    /// Remove the rows highest-first so each index stays valid; the undo re-adds them and moves them back.
    fn remove_rows(&mut self, mut indices: Vec<usize>, cx: &mut Context<Self>) {
        let keys = self.list.read(cx).keys();
        let len = keys.len();
        indices.sort_unstable();
        indices.dedup();
        indices.retain(|index| *index < len);
        if indices.is_empty() {
            return;
        }
        let removed: Vec<String> = indices.iter().map(|index| keys[*index].clone()).collect();
        let count = indices.len();
        let id = self.id.to_string();
        let message = match count {
            1 => t("track_removed_from_playlist"),
            _ => t_with("tracks_removed_from_playlist", &[("count", count.into())]),
        };
        let restore = {
            let (id, indices) = (id.clone(), indices.clone());
            move |cx: &mut App| {
                let (id, removed, indices) = (id.clone(), removed.clone(), indices.clone());
                actions::run(cx, move |api| async move {
                    api.add_playlist_tracks(id.clone(), removed).await?;
                    for (at, to) in indices.iter().enumerate() {
                        let from = (len - count + at) as u32;
                        api.reorder_playlist(
                            id.clone(),
                            PlaylistReorder {
                                from,
                                to: *to as u32,
                            },
                        )
                        .await?;
                    }
                    Ok::<(), api::ApiError>(())
                });
            }
        };
        actions::run_then(
            cx,
            move |api| async move {
                for index in indices.iter().rev() {
                    api.remove_playlist_track(id.clone(), *index as u32).await?;
                }
                Ok::<(), api::ApiError>(())
            },
            move |cx| store::Notices::undo(message, restore, cx),
        );
    }
}

impl Render for PlaylistDetail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = ::theme::mobile::is_compact(cx);
        let playlists = PlaylistsModel::global(cx);
        let loaded = playlists.read(cx).is_loaded();
        let failure = playlists.read(cx).error().map(store::human);
        let playlist = playlists.read(cx).playlist(&self.id).cloned();
        let Some(playlist) = playlist else {
            // The page used to draw nothing at all while the catalog was still being read.
            return components::page()
                .when(compact, |page| page.px_4().pt_4())
                .child(if let Some(reason) = failure.filter(|_| !loaded) {
                    EmptyState::failed(t("library_read_failed"), |_, _, cx| {
                        PlaylistsModel::global(cx).update(cx, |model, cx| model.refetch(cx))
                    })
                    .detail(reason)
                    .flex()
                    .into_any_element()
                } else if loaded {
                    EmptyState::new(t("playlist_not_found"))
                        .icon(icons::LIST)
                        .flex()
                        .into_any_element()
                } else {
                    detail_header_skeleton(components::skin::arrangement().pages.hero, false, cx)
                        .into_any_element()
                });
        };

        let name = SharedString::from(playlist.name.clone());
        let (cover_id, radio_id) = (self.id.to_string(), self.id.to_string());
        let play = QueueContext::Playlist {
            id: self.id.to_string(),
        };
        let shuffle = play.clone();
        let slim = play.clone();
        let picture = Picture::new(playlist.artwork.as_ref(), Pictured::Playlist(name.clone()));
        let menu = menus::menu_for(Target::Playlist {
            id: self.id.clone(),
            name: name.clone(),
        });
        let select_all = IconButton::new("playlist-select-all", icons::CHECK)
            .size(SELECT_ALL)
            .tone(IconTone::Outline)
            .tooltip(t("select_all"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.list.update(cx, |list, cx| list.select_all(cx));
            }));
        let more = MenuButton::new("playlist-more", menu.clone())
            .label(t("more_options"))
            .variant(MenuVariant::Icon {
                size: SELECT_ALL,
                glyph: px(20.),
                tone: IconTone::Outline,
            });
        let folded = self.collapsed && store::layout(cx).interface.compact_folding_headers;
        let header = DetailHeader::new(name)
            .folded(folded)
            .when(compact, |header| {
                header.layout(HeaderLayout::Column).size(PHONE_COVER)
            })
            .artwork(playlist.artwork.as_ref())
            .placeholder(icons::LIST)
            .cover_menu(menu, picture)
            .on_cover("playlist-cover", None, move |_, cx| {
                store::pick_and_upload(ArtworkTarget::Playlist(cover_id.clone()), cx)
            })
            .meta(t_with(
                "playlist_track_count",
                &[("count", self.keys.len().into())],
            ))
            .action(
                DetailActions::new("playlist", self.keys.clone())
                    .offline(self.offline)
                    .play(move |_, cx| actions::play_context(play.clone(), None, cx))
                    .shuffle_play(move |_, cx| {
                        actions::play_context_with_shuffle(shuffle.clone(), None, Some(true), cx)
                    })
                    .radio(move |_, _, cx| actions::start_playlist_radio(radio_id.clone(), cx))
                    .download(commands::set_offline)
                    .extra(select_all)
                    .extra(more),
            );

        let body = self.body(self.keys.len(), window, cx);
        let header = match (folded, compact) {
            (true, true) => components::phone::slim_header(
                "playlist-slim",
                SharedString::from(playlist.name.clone()),
                playlist.artwork.as_ref(),
                false,
                move |_, cx| actions::play_context(slim.clone(), None, cx),
                cx,
            ),
            (true, false) => header.into_any_element(),
            (false, _) => components::phone::foldable(header, &self.header_height),
        };
        components::page()
            .gap_8()
            .when(compact, |page| page.px_4().pt_4().gap_4())
            .child(header)
            .child(body)
    }
}

impl PlaylistDetail {
    /// The rows, or what stands in for them: the page used to draw an empty list either way.
    fn body(&self, expected: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.tracks.read(cx);
        let rows = self.list.read(cx).rows().len();
        if rows == 0 {
            if let Some(error) = query.error() {
                let reason = store::human(error);
                return EmptyState::failed(
                    t("library_read_failed"),
                    cx.listener(|this, _, _, cx| {
                        this.tracks.update(cx, |query, cx| query.refresh(cx));
                    }),
                )
                .detail(reason)
                .flex()
                .into_any_element();
            }
            if expected > 0 && !query.is_settled() {
                return v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(components::skeleton::rows(10, px(56.), true, 3, cx))
                    .into_any_element();
            }
            if expected > 0 && query.is_settled() {
                let sync = SourcesModel::global(cx).read(cx).capabilities().sync;
                let mut state = EmptyState::new(t("playlist_tracks_unavailable"))
                    .icon(icons::LIST)
                    .detail(t("playlist_tracks_unavailable_detail"))
                    .flex();
                if sync {
                    state = state.action(
                        t("refresh"),
                        cx.listener(|this, _, _, cx| {
                            this.refreshed = false;
                            this.request_refresh(cx);
                            this.tracks.update(cx, |query, cx| query.refresh(cx));
                        }),
                    );
                }
                return state.into_any_element();
            }
            return EmptyState::new(t("playlist_empty"))
                .icon(icons::LIST)
                .detail(t("playlist_empty_detail"))
                .flex()
                .into_any_element();
        }
        let _ = window;
        let compact = ::theme::mobile::is_compact(cx);
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .when(!compact && !self.stacked, |body| {
                body.child(TrackHeader::new(
                    "playlist-header",
                    self.list.read(cx).layout(),
                ))
            })
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .into_any_element()
    }
}
