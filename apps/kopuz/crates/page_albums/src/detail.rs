//! One album: the standard detail, and the catalog-styled one a remote source presents.

use std::cell::Cell;
use std::rc::Rc;

use api::{
    AlbumInfo, AlbumPresentation, ArtworkRef, ArtworkTarget, CatalogDetail, CatalogDetailRequest,
    CatalogItemKind, SourceCapabilities, Table, TrackInfo,
};
use components::format::{t, t_with};
use components::{
    DetailActions, DetailHeader, EditableCover, EmptyState, HeaderLayout, Heading, IconButton,
    IconTone, Link, Loading, Look, Picture, SectionHeading, Tone, TrackActions, TrackList,
    TrackListEvent, TrackListOptions, TrackSection, icons, menus, style,
};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Window, div, px, rems,
};
use store::{
    DownloadsModel, Offline, Pictured, PlayerModel, Query, Route, SourcesModel, Target, actions,
};

use crate::{ops, rip};

// `max-w-[300px]` on the catalog-styled page.
const REMOTE_COVER: Pixels = px(300.);
// `w-12 h-12`, the outlined select-all beside the hero's play.
const HERO_SECONDARY: Pixels = px(48.);
const COVER: &str = "album-cover";
/// The cover on a phone, where the header stacks above the tracks and scrolls with them.
const PHONE_COVER: Pixels = px(160.);
/// Narrower than this the remote header sits over the tracks: `REMOTE_COVER`, `gap_10` and a fitted table.
const SIDE_BY_SIDE: Pixels = px(840.);

/// One disc's rows; its list reports a play by the album-wide index its subscription carries.
struct DiscGroup {
    disc: Option<u32>,
    list: Entity<TrackList>,
}

pub struct AlbumDetail {
    id: SharedString,
    album: Entity<Query<Option<AlbumInfo>>>,
    tracks: Entity<Query<Vec<TrackInfo>>>,
    remote: Entity<Query<Option<CatalogDetail>>>,
    rows: Vec<TrackInfo>,
    // Derived from the rows and the downloads once per change, not once per frame.
    keys: Rc<[String]>,
    total_ms: Option<u64>,
    offline: Offline,
    groups: Vec<DiscGroup>,
    // The album ids the track query is pointed at, and the id the remote one is.
    aggregated: Vec<String>,
    remote_id: Option<String>,
    capabilities: SourceCapabilities,
    // Offline mode on a source across the internet: no catalog read, and only the tracks with a copy here.
    offline_reads: bool,
    scroll: ScrollHandle,
    reveal: components::scroll::Reveal,
    header_height: Rc<Cell<Pixels>>,
    /// What the integration plugins turned on draw under the tracks.
    plugin_panels: Entity<components::plugin_ui::PluginPanels>,
    _subscriptions: Vec<Subscription>,
    _lists: Vec<Subscription>,
}

impl AlbumDetail {
    pub fn new(id: SharedString, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let album_id = id.to_string();
        let album = cx.new(|cx| {
            let album_id = album_id.clone();
            Query::new(
                &[Table::Albums],
                move |api| {
                    let id = album_id.clone();
                    async move { api.album(id).await }
                },
                cx,
            )
        });
        let tracks = cx.new(|cx| {
            let ids = vec![album_id.clone()];
            Query::new(
                &[Table::Tracks],
                move |api| {
                    let ids = ids.clone();
                    async move { collect_album_tracks(api, ids).await }
                },
                cx,
            )
        });
        let remote = cx.new(|cx| {
            Query::new(
                &[Table::Albums],
                |_| async move { Ok::<Option<CatalogDetail>, api::ApiError>(None) },
                cx,
            )
        });

        let sources = SourcesModel::global(cx);
        let downloads = DownloadsModel::global(cx);
        let subscriptions = vec![
            cx.observe(&album, |this, _, cx| this.sync(cx)),
            cx.observe(&sources, |this, _, cx| this.sync(cx)),
            cx.observe(&tracks, |this, _, cx| this.refresh_rows(cx)),
            cx.observe(&remote, |this, _, cx| this.refresh_rows(cx)),
            cx.observe(&downloads, |this, _, cx| {
                this.refresh_offline(cx);
                cx.notify();
            }),
            // The shuffle button in the actions bar reads the player at render.
            PlayerModel::observe_now_playing(cx),
            cx.observe(&store::LayoutModel::global(cx), |_, _, cx| cx.notify()),
        ];

        let scroll = ScrollHandle::new();
        let plugin_panels = cx.new(|cx| {
            components::plugin_ui::PluginPanels::new(api::PanelTarget::Album(id.to_string()), cx)
        });
        // Its panels load after the page and come and go with their plugins.
        cx.observe(&plugin_panels, |_, _, cx| cx.notify()).detach();
        Self {
            plugin_panels,
            id,
            album,
            tracks,
            remote,
            rows: Vec::new(),
            keys: Rc::from([]),
            total_ms: None,
            offline: Offline::default(),
            groups: Vec::new(),
            aggregated: vec![album_id],
            remote_id: None,
            // Sources usually loaded before the page opened, so their observer would not fire again.
            capabilities: SourcesModel::global(cx).read(cx).capabilities(),
            offline_reads: SourcesModel::global(cx).read(cx).offline_reads(),
            scroll: scroll.clone(),
            reveal: components::scroll::Reveal::new(scroll),
            header_height: Rc::default(),
            _subscriptions: subscriptions,
            _lists: Vec::new(),
        }
    }

    /// Point the track and catalog reads at what the album turned out to be.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let capabilities = SourcesModel::global(cx).read(cx).capabilities();
        let offline_reads = SourcesModel::global(cx).read(cx).offline_reads();
        let album = self.album.read(cx).value().cloned().flatten();
        let settled = self.album.read(cx).is_settled();

        let ids = vec![match &album {
            Some(album) => album.id.clone(),
            None => self.id.to_string(),
        }];
        if ids != self.aggregated {
            self.aggregated = ids.clone();
            point_tracks(&self.tracks, ids, cx);
        }

        // A catalog-presented source stores only the saved subset; a miss means none of it is stored.
        let remote_id = if offline_reads {
            None
        } else if capabilities.albums == AlbumPresentation::Remote {
            Some(
                album
                    .as_ref()
                    .map(|album| album.id.clone())
                    .unwrap_or_else(|| self.id.to_string()),
            )
        } else if settled && album.is_none() {
            Some(self.id.to_string())
        } else {
            None
        };
        if remote_id != self.remote_id {
            self.remote_id = remote_id.clone();
            point_remote(&self.remote, remote_id, cx);
        }

        if capabilities != self.capabilities {
            self.capabilities = capabilities;
            self.rebuild_groups(cx);
        }
        if offline_reads != self.offline_reads {
            self.offline_reads = offline_reads;
            self.refresh_rows(cx);
        }
        cx.notify();
    }

    fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        let mut rows = match self.remote.read(cx).value().cloned().flatten() {
            Some(detail) if !detail.tracks.is_empty() && !self.offline_reads => detail.tracks,
            _ => self.tracks.read(cx).value().cloned().unwrap_or_default(),
        };
        // The daemon's re-read lands after the switch, so the rows held until then are kept to copies here too.
        if self.offline_reads {
            rows.retain(|row| row.offline || row.cached);
        }
        ops::in_album_order(&mut rows);
        if rows != self.rows {
            self.keys = ops::keys_of(&rows).into();
            self.total_ms = api::total_duration_secs(&rows).map(|secs| secs * 1000);
            self.rows = rows;
            self.refresh_offline(cx);
            self.rebuild_groups(cx);
        }
        cx.notify();
    }

    fn refresh_offline(&mut self, cx: &App) {
        self.offline = DownloadsModel::global(cx).read(cx).offline(&self.keys);
    }

    fn rebuild_groups(&mut self, cx: &mut Context<Self>) {
        let remote = self.capabilities.albums == AlbumPresentation::Remote;
        let options = TrackListOptions {
            show_index: true,
            show_cover: false,
            show_album: false,
            track_numbers: true,
            selectable: !remote,
            ..TrackListOptions::default()
        };
        let row_actions = TrackActions {
            remove_from_playlist: false,
            delete: self.capabilities.delete_from_disk && !remote,
            reorder: false,
        };

        let mut groups = Vec::new();
        let mut subscriptions = Vec::new();
        let mut offset = 0;
        let page = self.reveal.clone();
        page.unmark();
        for (disc, chunk) in by_disc(&self.rows) {
            let list = cx.new(|cx| {
                TrackList::new(cx)
                    .with_options(options)
                    .with_actions(row_actions)
                    .reveal_in(page.clone())
            });
            commands::bind_track_list(&list, cx);
            let count = chunk.len();
            list.update(cx, |list, cx| list.set_rows(chunk, cx));
            subscriptions.push(
                cx.subscribe(&list, move |this, _, event: &TrackListEvent, cx| {
                    this.on_list_event(offset, event, cx)
                }),
            );
            groups.push(DiscGroup { disc, list });
            offset += count;
        }
        self.groups = groups;
        self._lists = subscriptions;
    }

    fn on_list_event(&mut self, offset: usize, event: &TrackListEvent, cx: &mut Context<Self>) {
        match event {
            TrackListEvent::Play(index) => {
                let keys: Vec<String> = self.rows.iter().map(|row| row.key.clone()).collect();
                actions::play_listing(keys, offset + index, cx);
            }
            TrackListEvent::Delete(keys) => ops::delete_tracks(keys.clone(), cx),
            _ => cx.notify(),
        }
    }

    fn selected_keys(&self, cx: &App) -> Vec<String> {
        self.groups
            .iter()
            .flat_map(|group| group.list.read(cx).selected_keys())
            .collect()
    }

    fn is_selecting(&self, cx: &App) -> bool {
        self.groups
            .iter()
            .any(|group| group.list.read(cx).is_selecting())
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        for group in &self.groups {
            group.list.update(cx, |list, cx| list.select_all(cx));
        }
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        for group in &self.groups {
            group.list.update(cx, |list, cx| list.clear_selection(cx));
        }
    }

    fn cover(&self, album: &AlbumInfo, size: Pixels, radius: Pixels) -> EditableCover {
        let cover = EditableCover::new(COVER, album.artwork.as_ref())
            .size(size)
            .rounded(radius)
            .placeholder(icons::DISC)
            .tooltip(t("choose_image"));
        if !self.capabilities.edit_tags {
            return cover;
        }
        let (id, remove_id) = (album.id.clone(), album.id.clone());
        cover
            .on_pick(move |_, cx| store::pick_and_upload(ArtworkTarget::Album(id.clone()), cx))
            .on_remove(t("remove_cover"), move |_, cx| {
                store::remove_artwork(ArtworkTarget::Album(remove_id.clone()), cx)
            })
    }

    /// `text-sm font-bold text-white/60 hover:text-white hover:underline transition-colors`.
    fn artist_link(artist: &str, key: Option<String>, id: &'static str) -> impl IntoElement {
        // An album that bills nobody the daemon could key opens nothing.
        Link::new(id)
            .label(artist.to_string())
            .tooltip(Some(artist.to_string()))
            .route(key.map(Route::Artist))
            .tone(Tone::Quiet)
            .underline(true)
            .max_w_full()
            .text_sm()
            .font_weight(gpui_kit::FontWeight::BOLD)
    }

    /// The tracks in one scroll with whatever leads and follows them, so a tall
    /// header scrolls away instead of squeezing the list.
    /// `folded` lies over the rows' top, but under the scrollbar and its mark.
    fn tracks_body(
        &self,
        header: Option<AnyElement>,
        folded: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let empty = self.rows.is_empty().then(|| {
            let Some(reason) = self.tracks.read(cx).error().map(store::human) else {
                return EmptyState::new(t("no_tracks_found")).into_any_element();
            };
            EmptyState::failed(
                t("library_read_failed"),
                cx.listener(|this, _, _, cx| {
                    this.tracks.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(reason)
            .into_any_element()
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("album-tracks")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(header)
                    .children(empty)
                    .children(self.groups.iter().map(|group| {
                        let section = TrackSection::new(
                            format!("album-disc-{}", group.disc.unwrap_or(0)),
                            group.list.clone(),
                        )
                        .gap(px(0.));
                        match group.disc {
                            Some(disc) => section.heading(
                                SectionHeading::new(t_with(
                                    "disc_heading",
                                    &[("number", disc.into())],
                                ))
                                .heading(Heading::Group)
                                .icon(icons::DISC),
                            ),
                            None => section,
                        }
                    }))
                    // Inside the scroll, after the tracks: the list fills the page, so beside it a panel would squeeze it.
                    .when(!self.plugin_panels.read(cx).is_empty(cx), |body| {
                        body.child(div().mt_12().child(self.plugin_panels.clone()))
                    }),
            )
            .children(folded)
            .child(components::track_list::page_bar(
                "album-tracks-scrollbar",
                &self.reveal,
                cx,
            ))
            .into_any_element()
    }

    fn selection_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_selecting(cx) {
            return None;
        }
        let keys = self.selected_keys(cx);
        let first = self
            .rows
            .iter()
            .find(|row| keys.first() == Some(&row.key))
            .map(|row| row.title.clone())
            .unwrap_or_default();
        let picked = keys.iter().cloned().map(SharedString::from).collect();
        let page = cx.entity().downgrade();
        let (acted, cancelled) = (page.clone(), page);
        let bar = commands::selection_bar(
            "album-selection",
            keys.len(),
            Target::selection(picked, first),
            move |command, target, window, cx| {
                command.perform(target, window, cx);
                acted.update(cx, |this, cx| this.clear_selection(cx)).ok();
            },
            cx,
        )
        .lift(rems(6.))
        .on_cancel(move |_, cx| {
            cancelled
                .update(cx, |this, cx| this.clear_selection(cx))
                .ok();
        });
        let bar = match self.capabilities.delete_from_disk {
            true => bar.on_delete(move |_, cx| ops::delete_tracks(keys.clone(), cx)),
            false => bar,
        };
        Some(bar.into_any_element())
    }

    fn count(&self) -> SharedString {
        t_with("showcase_song_count", &[("count", self.rows.len().into())])
    }

    fn minutes(&self) -> Option<SharedString> {
        self.total_ms.map(components::format::total_duration)
    }

    fn standard_detail(
        &self,
        album: AlbumInfo,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = ::theme::mobile::is_compact(cx);
        let radius = style::thumb_radius() * 3.;
        let hero = match compact {
            true => PHONE_COVER,
            false => components::skin::arrangement().pages.hero,
        };
        let select_all = IconButton::new("album-select-all", icons::CHECK)
            .size(HERO_SECONDARY)
            .tone(IconTone::Outline)
            .tooltip(t("select_all"))
            .on_click(cx.listener(|this, _, _, cx| this.select_all(cx)));
        let picture = picture(&album);
        let spot = picture.as_ref().map(Picture::spot);
        let rip = self.capabilities.rip_audio.then(|| {
            let keys = self.keys.to_vec();
            if compact {
                return IconButton::new("album-rip", icons::DISC)
                    .size(HERO_SECONDARY)
                    .tone(IconTone::Outline)
                    .tooltip(t("cd_rip_flac"))
                    .on_click(move |_, window, cx| rip::open(keys.clone(), window, cx))
                    .into_any_element();
            }
            Button::new("album-rip")
                .rounded_full()
                .custom(style::raised_button(cx.theme().foreground, cx))
                .icon(icons::icon(icons::DISC))
                .label(t("cd_rip_flac"))
                .on_click(move |_, window, cx| rip::open(keys.clone(), window, cx))
                .into_any_element()
        });
        let album_id = album.id.clone();
        let titled = || {
            DetailHeader::new(SharedString::from(album.title.clone()))
                .meta(self.count())
                .when_some(self.minutes(), |header, minutes| header.meta(minutes))
                .when(album.year > 0, |header| header.meta(album.year.to_string()))
        };
        let header_height = self.header_height.get();
        let folded = header_height > px(0.)
            && -self.scroll.offset().y >= header_height
            && store::layout(cx).interface.compact_folding_headers;
        if !folded {
            self.reveal.cover(px(0.));
        }
        // Over the rows and not above them, where it would push them down as it appears.
        let bar = folded.then(|| {
            let reveal = self.reveal.clone();
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .block_mouse_except_scroll()
                .on_prepaint(move |bounds, _, _| reveal.cover(bounds.size.height))
                .child(
                    titled()
                        .folded(true)
                        .artwork(album.artwork.as_ref())
                        .placeholder(icons::DISC)
                        .action(
                            DetailActions::new("album-folded", self.keys.clone())
                                .offline(self.offline)
                                .play(commands::play_all)
                                .shuffle_play(commands::shuffle_play),
                        ),
                )
                .into_any_element()
        });
        let header = titled()
            .when(compact, |header| header.layout(HeaderLayout::Column))
            .cover(self.cover(&album, hero, radius).spot(spot))
            .cover_menu(cover_menu(&album), picture)
            .eyebrow(Self::artist_link(
                &album.artist,
                album.artist_key.clone(),
                "album-artist",
            ))
            .action(
                DetailActions::new("album", self.keys.clone())
                    .offline(self.offline)
                    .play(commands::play_all)
                    .shuffle_play(commands::shuffle_play)
                    .album_radio(move |_, _, cx| actions::start_album_radio(album_id.clone(), cx))
                    .extra(select_all)
                    .when_some(rip, |actions, rip| actions.extra(rip))
                    .download(commands::set_offline),
            );
        let header = div()
            .map(|space| match compact {
                true => space.pb_6(),
                false => space.mb_12(),
            })
            .child(components::phone::foldable(header, &self.header_height));
        components::page()
            .when(compact, |page| page.px_4().pt_4())
            .relative()
            .pb_8()
            .overflow_hidden()
            .child(self.tracks_body(Some(header.into_any_element()), bar, cx))
            .children(self.selection_bar(cx))
            .into_any_element()
    }

    fn remote_detail(
        &self,
        view: RemoteView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let room = components::measure::width(("album-remote-width", cx.entity_id()), window, cx);
        let size = window.viewport_size();
        let phone = ::theme::mobile::is_compact(cx);
        let side = !phone
            && size.height >= px(760.)
            && !room.below_or(SIDE_BY_SIDE, size.width < px(1100.), cx);
        let cover = AlbumInfo {
            id: view.id.clone(),
            title: view.title.to_string(),
            artist: view.artist.to_string(),
            artwork: view.artwork.clone(),
            ..AlbumInfo::default()
        };
        let browse_id = view.browse_id.clone();
        let first_key = self.rows.first().map(|row| row.key.clone());
        let album_id = view.id.clone();
        let radius = style::thumb_radius() * 2.;
        let picture = picture(&cover);
        let spot = picture.as_ref().map(Picture::spot);
        let mut header = DetailHeader::new(view.title.clone())
            .layout(match phone || side {
                true => HeaderLayout::Column,
                false => HeaderLayout::Row,
            })
            .cover(
                self.cover(
                    &cover,
                    if phone { PHONE_COVER } else { REMOTE_COVER },
                    radius,
                )
                .spot(spot),
            )
            .cover_menu(cover_menu(&cover), picture)
            .eyebrow(Self::artist_link(
                &view.artist,
                view.artist_key.clone(),
                "album-remote-artist",
            ))
            .kind(t("album"))
            .meta(self.count())
            .when_some(self.minutes(), |header, minutes| header.meta(minutes))
            .action(
                DetailActions::new("album-remote", self.keys.clone())
                    .look(Look::Catalog)
                    .offline(self.offline)
                    .download(commands::set_offline)
                    .artist(view.artist_key.clone())
                    .play(commands::play_all)
                    .shuffle_play(commands::shuffle_play)
                    .share(move |_, _, cx| {
                        actions::share_album(browse_id.clone(), first_key.clone(), cx)
                    })
                    .kopuz_link(move |_, _, cx| {
                        actions::copy_kopuz_link(CatalogItemKind::Album, album_id.clone(), cx)
                    }),
            );
        if let Some(year) = view.year.clone() {
            header = header.meta(year);
        }
        if phone {
            return components::page()
                .px_4()
                .pt_4()
                .relative()
                .pb_8()
                .overflow_hidden()
                .child(self.tracks_body(
                    Some(div().w_full().pb_6().child(header).into_any_element()),
                    None,
                    cx,
                ))
                .child(room.probe())
                .into_any_element();
        }
        if !side {
            return components::page()
                .relative()
                .pb_8()
                .overflow_hidden()
                .child(self.tracks_body(
                    Some(div().w_full().mb_12().child(header).into_any_element()),
                    None,
                    cx,
                ))
                .child(room.probe())
                .into_any_element();
        }

        components::page()
            .relative()
            .pb_8()
            .overflow_hidden()
            .child(room.probe())
            .child(
                h_flex()
                    .size_full()
                    .min_h_0()
                    .gap_10()
                    .items_start()
                    .child(
                        v_flex()
                            .id("album-remote-header")
                            .h_full()
                            .flex_shrink_0()
                            .overflow_y_scroll()
                            .child(header),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .child(self.tracks_body(None, None, cx)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for AlbumDetail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        components::scroll::smooth_revealing("album-detail-scroll", &self.reveal, window, cx);
        let album = self.album.read(cx).value().cloned().flatten();
        let remote = self.remote.read(cx).value().cloned().flatten();

        if self.capabilities.albums == AlbumPresentation::Remote {
            if let Some(view) = RemoteView::of(album.as_ref(), remote.as_ref()) {
                return self.remote_detail(view, window, cx);
            }
        } else if let Some(album) = album.clone() {
            return self.standard_detail(album, window, cx);
        } else if let Some(view) = RemoteView::of(None, remote.as_ref()) {
            return self.remote_detail(view, window, cx);
        }

        let failure = self
            .album
            .read(cx)
            .error()
            .filter(|error| error.code != api::ErrorCode::NotFound)
            .map(store::human);
        if let Some(reason) = failure {
            return EmptyState::failed(
                t("library_read_failed"),
                cx.listener(|this, _, _, cx| {
                    this.album.update(cx, |query, cx| query.refresh(cx));
                    this.remote.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(reason)
            .into_any_element();
        }
        match self.album.read(cx).is_settled() && self.remote.read(cx).is_settled() {
            true => EmptyState::new(t("album_not_found"))
                .icon(icons::DISC)
                .into_any_element(),
            false => Loading::new().into_any_element(),
        }
    }
}

/// The header the catalog-styled page draws, from the stored row, the catalog listing, or both.
struct RemoteView {
    id: String,
    title: SharedString,
    artist: SharedString,
    year: Option<SharedString>,
    artwork: Option<ArtworkRef>,
    browse_id: Option<String>,
    artist_key: Option<String>,
}

impl RemoteView {
    fn of(album: Option<&AlbumInfo>, remote: Option<&CatalogDetail>) -> Option<Self> {
        match (album, remote) {
            (Some(album), _) => Some(Self {
                id: album.id.clone(),
                title: album.title.clone().into(),
                artist: album.artist.clone().into(),
                year: remote
                    .and_then(|detail| detail.year.clone())
                    .map(SharedString::from)
                    .or_else(|| (album.year > 0).then(|| album.year.to_string().into())),
                artwork: album
                    .artwork
                    .clone()
                    .or_else(|| remote.and_then(|detail| detail.artwork.clone())),
                browse_id: remote.map(|detail| detail.id.clone()),
                artist_key: remote
                    .and_then(|detail| detail.artist_key.clone())
                    .or_else(|| album.artist_key.clone()),
            }),
            (None, Some(detail)) => Some(Self {
                id: detail.id.clone(),
                title: detail.title.clone().into(),
                artist: detail.subtitle.clone().unwrap_or_default().into(),
                year: detail.year.clone().map(SharedString::from),
                artwork: detail.artwork.clone(),
                browse_id: Some(detail.id.clone()),
                artist_key: detail.artist_key.clone(),
            }),
            (None, None) => None,
        }
    }
}

/// Rows split per disc, or one unlabelled group when the album has only one.
fn by_disc(rows: &[TrackInfo]) -> Vec<(Option<u32>, Vec<TrackInfo>)> {
    let discs: Vec<u32> = {
        let mut discs: Vec<u32> = rows
            .iter()
            .map(|row| row.disc_number.unwrap_or(1))
            .collect();
        discs.dedup();
        discs
    };
    if discs.len() < 2 {
        return match rows.is_empty() {
            true => Vec::new(),
            false => vec![(None, rows.to_vec())],
        };
    }
    let mut groups: Vec<(Option<u32>, Vec<TrackInfo>)> = Vec::new();
    for row in rows {
        let disc = row.disc_number.unwrap_or(1);
        match groups.last_mut() {
            Some((Some(current), chunk)) if *current == disc => chunk.push(row.clone()),
            _ => groups.push((Some(disc), vec![row.clone()])),
        }
    }
    groups
}

/// Every edition's tracks; a read that fails only fails the page when nothing else came back.
async fn collect_album_tracks(
    api: std::sync::Arc<dyn api::KopuzApi>,
    ids: Vec<String>,
) -> Result<Vec<TrackInfo>, api::ApiError> {
    let mut tracks = Vec::new();
    let mut failure = None;
    for id in ids {
        match api.album_tracks(id, store::all()).await {
            Ok(page) => tracks.extend(page.items),
            Err(error) => {
                tracing::warn!(%error, "could not read an edition's tracks");
                failure.get_or_insert(error);
            }
        }
    }
    match failure {
        Some(error) if tracks.is_empty() => Err(error),
        _ => Ok(tracks),
    }
}

fn point_tracks(query: &Entity<Query<Vec<TrackInfo>>>, ids: Vec<String>, cx: &mut App) {
    query.update(cx, |query, cx| {
        query.set_fetch(
            move |api| {
                let ids = ids.clone();
                async move { collect_album_tracks(api, ids).await }
            },
            cx,
        )
    });
}

fn point_remote(query: &Entity<Query<Option<CatalogDetail>>>, id: Option<String>, cx: &mut App) {
    query.update(cx, |query, cx| {
        query.set_fetch(
            move |api| {
                let id = id.clone();
                async move {
                    let Some(id) = id else {
                        return Ok(None);
                    };
                    api.catalog_detail(CatalogDetailRequest::new(CatalogItemKind::Album, id))
                        .await
                        .map(Some)
                }
            },
            cx,
        )
    });
}

/// The cover's picture, named `Artist - Album` when it is saved.
fn picture(album: &AlbumInfo) -> Option<Picture> {
    Picture::new(
        album.artwork.as_ref(),
        Pictured::Album {
            artist: album.artist.clone().into(),
            title: album.title.clone().into(),
        },
    )
}

/// What a right-click on the cover offers: the album's own menu, as on its card.
fn cover_menu(album: &AlbumInfo) -> components::Menu {
    menus::menu_for(Target::Album {
        id: album.id.clone().into(),
        title: album.title.clone().into(),
    })
}
