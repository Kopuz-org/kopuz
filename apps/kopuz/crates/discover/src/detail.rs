//! What the catalog opens onto: one browsed playlist, and a source's own page for an artist.

use std::collections::HashSet;
use std::rc::Rc;

use api::{CatalogDetail, CatalogDetailRequest, CatalogItemKind, QueueContext, TrackInfo};
use components::format::t;
use components::{
    DetailActions, DetailHeader, EmptyState, HeaderLayout, Loading, Look, MenuButton, MenuVariant,
    PageHeader, SectionHeading, TrackActions, TrackList, TrackListEvent, TrackListOptions, icons,
    menus, skin, style,
};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Task, Window, div, px, relative, rems,
};
use store::{Link, PlayerModel, Target, actions};

use crate::shelves::Shelves;
use crate::states;

const MAX_PLAYLIST_PAGES: usize = 50;

#[derive(Debug, Default)]
struct PlaylistPager {
    tracks: Vec<TrackInfo>,
    seen_cursors: HashSet<String>,
    pages_loaded: usize,
    next: Option<String>,
    incomplete: bool,
}

impl PlaylistPager {
    fn reset(&mut self, tracks: Vec<TrackInfo>, next: Option<String>) -> Option<String> {
        self.tracks = tracks;
        self.seen_cursors.clear();
        self.pages_loaded = 1;
        self.incomplete = false;
        self.next = next.filter(|cursor| !cursor.is_empty());
        self.take_next()
    }

    fn append(
        &mut self,
        page_tracks: Vec<TrackInfo>,
        next: Option<String>,
    ) -> (bool, Option<String>) {
        let overlap = playlist_seam_overlap(&self.tracks, &page_tracks);
        let fresh = page_tracks.len().saturating_sub(overlap);
        self.tracks.extend(page_tracks.into_iter().skip(overlap));
        self.pages_loaded += 1;
        let pending = next.filter(|cursor| !cursor.is_empty());
        if fresh > 0 && self.pages_loaded >= MAX_PLAYLIST_PAGES && pending.is_some() {
            self.incomplete = true;
            self.next = None;
        } else if fresh > 0 {
            self.next = pending;
        } else {
            if pending.is_some() {
                self.incomplete = true;
            }
            self.next = None;
        }
        (fresh > 0, self.take_next())
    }

    fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    fn take_next(&mut self) -> Option<String> {
        let cursor = self.next.take()?;
        if self.pages_loaded >= MAX_PLAYLIST_PAGES {
            self.incomplete = true;
            return None;
        }
        if !self.seen_cursors.insert(cursor.clone()) {
            return None;
        }
        Some(cursor)
    }

    fn retry(&mut self, cursor: String) -> Option<String> {
        if cursor.is_empty() {
            return None;
        }
        if self.pages_loaded >= MAX_PLAYLIST_PAGES {
            self.incomplete = true;
            return None;
        }
        self.seen_cursors.insert(cursor.clone());
        Some(cursor)
    }
}

fn playlist_seam_overlap(walked: &[TrackInfo], page: &[TrackInfo]) -> usize {
    let same = |a: &TrackInfo, b: &TrackInfo| a.key == b.key && a.uid == b.uid;
    (1..=walked.len().min(page.len()))
        .rev()
        .find(|&n| {
            walked[walked.len() - n..]
                .iter()
                .zip(&page[..n])
                .all(|(a, b)| same(a, b))
        })
        .unwrap_or(0)
}

/// One catalog playlist opened from the feed, read-only: a browsed list never becomes a saved one.
pub struct CatalogPlaylist {
    id: SharedString,
    title: SharedString,
    list: Entity<TrackList>,
    pager: PlaylistPager,
    // The rows' keys, taken once per answer rather than per frame.
    keys: Rc<[String]>,
    // The opened playlist's own menu: save, rate, edit details or delete at the source.
    target: Option<Target>,
    // What the source said about the playlist, for the header over its rows.
    detail: Option<CatalogDetail>,
    loading: bool,
    loading_more: bool,
    stalled: Option<String>,
    error: Option<states::Failure>,
    // Bumped per load; a slow answer for one id must not land after the user moved to another.
    generation: u64,
    _load: Option<Task<()>>,
    _more: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl CatalogPlaylist {
    pub fn new(
        id: SharedString,
        title: SharedString,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = cx.new(|cx| {
            TrackList::new(cx)
                .with_options(TrackListOptions {
                    selectable: false,
                    ..TrackListOptions::default()
                })
                .with_actions(TrackActions::default())
        });
        commands::bind_track_list(&list, cx);
        let subscriptions = vec![
            cx.subscribe(&list, |this, list, event: &TrackListEvent, cx| {
                if let TrackListEvent::Play(index) = event {
                    if let Some(context) = this.full_playback_context() {
                        actions::play_context(context, Some(*index as u32), cx);
                    } else {
                        let keys = list.read(cx).keys();
                        actions::play_listing(keys, *index, cx);
                    }
                }
            }),
            // The shuffle button reads the player at render.
            PlayerModel::observe_now_playing(cx),
        ];
        let mut page = Self {
            id,
            title,
            list,
            pager: PlaylistPager::default(),
            keys: Rc::from([]),
            target: None,
            detail: None,
            loading: false,
            loading_more: false,
            stalled: None,
            error: None,
            generation: 0,
            _load: None,
            _more: None,
            _subscriptions: subscriptions,
        };
        page.load(cx);
        page
    }

    fn has_more(&self) -> bool {
        self.loading_more
            || self.stalled.is_some()
            || self.pager.is_incomplete()
            || self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.continuation.is_some())
    }

    fn full_playback_context(&self) -> Option<QueueContext> {
        if !self.has_more() {
            return None;
        }
        match self.detail.as_ref().map(|detail| detail.kind) {
            Some(CatalogItemKind::Album) => Some(QueueContext::Album {
                id: self.id.to_string(),
            }),
            Some(CatalogItemKind::Playlist) => Some(QueueContext::Playlist {
                id: self.id.to_string(),
            }),
            _ => None,
        }
    }

    fn sync_tracks(&mut self, cx: &mut Context<Self>) {
        self.keys = self
            .pager
            .tracks
            .iter()
            .map(|row| row.key.clone())
            .collect();
        let rows = self.pager.tracks.clone();
        self.list.update(cx, |list, cx| list.set_rows(rows, cx));
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let id = self.id.to_string();
        self.loading = true;
        self.loading_more = false;
        self.stalled = None;
        self.error = None;
        self.target = None;
        self.detail = None;
        self.pager = PlaylistPager::default();
        self.keys = Rc::from([]);
        self._more = None;
        cx.notify();
        let call = Link::global(cx).call(move |api| async move {
            let request = CatalogDetailRequest::new(CatalogItemKind::Playlist, id.clone());
            match api.catalog_detail(request).await {
                Ok(detail) => Ok(detail),
                // The route carries no kind, so an album opened here is a second try, not an id sniff.
                Err(_) => {
                    api.catalog_detail(CatalogDetailRequest::new(CatalogItemKind::Album, id))
                        .await
                }
            }
        });
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(mut detail) => {
                        this.target = Some(Target::catalog_page(&detail));
                        let tracks = std::mem::take(&mut detail.tracks);
                        let next_cursor = this.pager.reset(tracks, detail.continuation.clone());
                        detail.continuation = next_cursor.clone();
                        this.detail = Some(detail);
                        this.sync_tracks(cx);
                        if let Some(cursor) = next_cursor {
                            this.load_more(cursor, cx);
                        }
                    }
                    Err(error) => this.error = Some(states::Failure::of(&error, cx)),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn load_more(&mut self, cursor: String, cx: &mut Context<Self>) {
        let Some(kind) = self.detail.as_ref().map(|detail| detail.kind) else {
            return;
        };
        self.loading_more = true;
        self.stalled = None;
        let generation = self.generation;
        let id = self.id.to_string();
        let asked = cursor.clone();
        let request = CatalogDetailRequest {
            continuation: Some(cursor),
            ..CatalogDetailRequest::new(kind, id)
        };
        let call =
            Link::global(cx).call(move |api| async move { api.catalog_detail(request).await });
        cx.notify();
        self._more = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading_more = false;
                match result {
                    Ok(answer) => {
                        let (appended, next_cursor) =
                            this.pager.append(answer.tracks, answer.continuation);
                        if let Some(detail) = this.detail.as_mut() {
                            detail.continuation = next_cursor.clone();
                        }
                        if appended {
                            this.sync_tracks(cx);
                        }
                        if let Some(next) = next_cursor {
                            this.load_more(next, cx);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "catalog playlist continuation failed");
                        if let Some(detail) = this.detail.as_mut() {
                            detail.continuation = None;
                        }
                        this.stalled = Some(asked);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The opened playlist's own header once it has answered, else the title it was opened under.
    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let menu = self
            .target
            .clone()
            .filter(|target| commands::has_menu(target, cx));
        let actions = (!self.keys.is_empty()).then(|| {
            let bar = DetailActions::new("catalog-playlist", self.keys.clone()).look(Look::Compact);
            match self.full_playback_context() {
                Some(context) => {
                    let shuffle_context = context.clone();
                    bar.play_with(move |_, _, cx| actions::play_context(context.clone(), None, cx))
                        .shuffle_with(move |_, _, cx| {
                            actions::play_context_with_shuffle(
                                shuffle_context.clone(),
                                None,
                                Some(true),
                                cx,
                            )
                        })
                }
                None => bar
                    .play(commands::play_all)
                    .shuffle_play(commands::shuffle_play),
            }
        });
        let Some(detail) = self.detail.as_ref() else {
            return PageHeader::new(self.title.clone()).into_any_element();
        };
        let title = match detail.title.is_empty() {
            true => self.title.clone(),
            false => detail.title.clone().into(),
        };
        let layout = match ::theme::mobile::is_compact(cx) {
            true => HeaderLayout::Column,
            false => HeaderLayout::Row,
        };
        DetailHeader::new(title)
            .layout(layout)
            .artwork(detail.artwork.as_ref())
            .when_some(detail.subtitle.clone(), |header, subtitle| {
                header.meta(subtitle)
            })
            .description(detail.description.clone())
            .when_some(actions, |header, actions| header.action(actions))
            .when_some(menu, |header, target| {
                header.action(MenuButton::new(
                    "catalog-playlist-menu",
                    menus::menu_for(target),
                ))
            })
            .into_any_element()
    }
}

impl Render for CatalogPlaylist {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timing = profile::render("catalog-playlist");
        let empty = !self.loading
            && self.error.is_none()
            && self.keys.is_empty()
            && !self.loading_more
            && self.stalled.is_none();
        let header = self.header(cx);
        components::page()
            .pb_8()
            .when(::theme::mobile::is_compact(cx), |page| page.px_4().pt_4())
            .child(header)
            .map(|page| {
                if self.loading {
                    page.child(Loading::new())
                } else if let Some(failure) = self.error.clone() {
                    page.child(failure.state(cx.listener(|this, _, _, cx| this.load(cx))))
                } else if empty {
                    page.child(EmptyState::new(t("catalog_page_empty")).icon(icons::LIST))
                } else {
                    page.child(div().flex_1().min_h_0().child(self.list.clone()))
                        .when(self.loading_more, |page| {
                            page.child(Loading::new().label(t("discover_more_loading")).compact())
                        })
                        .when(self.stalled.is_some() && !self.loading_more, |page| {
                            page.child(
                                EmptyState::failed(
                                    t("discover_more_failed"),
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(cursor) = this
                                            .stalled
                                            .take()
                                            .and_then(|cursor| this.pager.retry(cursor))
                                        {
                                            this.load_more(cursor, cx);
                                        }
                                    }),
                                )
                                .compact(),
                            )
                        })
                }
            })
    }
}

/// A remote artist profile: the source's own page for an artist the library does not hold.
pub struct CatalogArtist {
    key: String,
    detail: Option<CatalogDetail>,
    shelves: Entity<Shelves>,
    loading: bool,
    error: Option<states::Failure>,
    generation: u64,
    scroll: ScrollHandle,
    banner_height: Option<Pixels>,
    pinned: bool,
    _load: Option<Task<()>>,
}

impl CatalogArtist {
    pub fn new(key: String, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let mut page = Self {
            shelves: cx.new(|cx| Shelves::new(scroll.clone(), cx).artist(key.clone())),
            key,
            detail: None,
            loading: false,
            error: None,
            generation: 0,
            scroll,
            banner_height: None,
            pinned: false,
            _load: None,
        };
        page.load(cx);
        page
    }

    /// Blank until the daemon answers: the key carries no display name.
    fn name(&self) -> SharedString {
        self.detail
            .as_ref()
            .map(|detail| SharedString::from(detail.title.clone()))
            .unwrap_or_default()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let request = CatalogDetailRequest::artist(&self.key);
        self.generation += 1;
        let generation = self.generation;
        self.loading = true;
        self.error = None;
        cx.notify();
        let call =
            Link::global(cx).call(move |api| async move { api.catalog_detail(request).await });
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(detail) => {
                        let shelves = detail.shelves.clone();
                        this.shelves.update(cx, |held, cx| held.set(shelves, cx));
                        this.detail = Some(detail);
                    }
                    Err(error) => this.error = Some(states::Failure::of(&error, cx)),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn banner(&self, detail: &CatalogDetail, cx: &mut Context<Self>) -> AnyElement {
        // The artist's shuffle and mix are radios the source issues, not playlists it can list.
        let shuffle = detail.shuffle_radio.clone();
        let mix = detail.mix_radio.clone();
        let legacy = detail.playback_id.clone().filter(|_| shuffle.is_none());
        let top = top_songs(detail);
        let bar = (!top.is_empty() || shuffle.is_some() || mix.is_some() || legacy.is_some()).then(
            || {
                let mut bar = DetailActions::new("catalog-artist", Rc::<[String]>::from([]))
                    .look(Look::Banner);
                if !top.is_empty() {
                    bar = bar.play_with(move |_, _, cx| actions::play_listing(top.clone(), 0, cx));
                }
                if let Some(id) = shuffle {
                    bar = bar.shuffle_with(move |_, _, cx| {
                        actions::start_playlist_radio(id.clone(), cx)
                    });
                }
                if let Some(id) = legacy {
                    bar = bar.shuffle_with(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.shelves.update(cx, |shelves, cx| {
                            shelves.play(CatalogItemKind::Playlist, id, cx)
                        });
                    }));
                }
                if let Some(id) = mix {
                    bar = bar.radio(move |_, _, cx| actions::start_playlist_radio(id.clone(), cx));
                }
                bar
            },
        );
        let menu =
            Some(Target::catalog_page(detail)).filter(|target| commands::has_menu(target, cx));
        DetailHeader::new(detail.title.clone())
            .layout(HeaderLayout::Portrait)
            .artwork(detail.artwork.as_ref())
            .when_some(detail.subtitle.clone(), |header, subtitle| {
                header.meta(subtitle)
            })
            .when_some(bar, |header, bar| header.action(bar))
            .when_some(menu, |header, target| {
                header.action(
                    MenuButton::new("catalog-artist-menu", menus::menu_for(target))
                        .variant(MenuVariant::Scrim),
                )
            })
            .into_any_element()
    }
}

impl Render for CatalogArtist {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timing = profile::render("catalog-artist");
        components::scroll::smooth("catalog-artist-scroll", &self.scroll, window, cx);
        let compact = ::theme::mobile::is_compact(cx);
        let top = match compact {
            true => px(16.),
            false => style::to_px(skin::arrangement().pages.padding, window),
        };
        let owner = cx.entity().downgrade();
        let banner = self.detail.clone().map(|detail| self.banner(&detail, cx));
        let banner = banner.map(|banner| {
            let owner = owner.clone();
            div()
                .w_full()
                .child(banner)
                .on_prepaint(move |bounds, _, cx| {
                    owner
                        .update(cx, |this, cx| {
                            if this.banner_height != Some(bounds.size.height) {
                                this.banner_height = Some(bounds.size.height);
                                cx.notify();
                            }
                        })
                        .ok();
                })
        });
        let about = self
            .detail
            .as_ref()
            .and_then(|detail| detail.description.clone())
            .filter(|text| !text.trim().is_empty())
            .map(|text| about(text, cx));
        let top_keys = self.detail.as_ref().map(top_songs).unwrap_or_default();
        let slim = (self.pinned && !top_keys.is_empty()).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .px(top)
                .bg(cx.theme().background)
                .border_b_1()
                .border_color(style::white(style::BORDER_SOFT, cx))
                .child(components::phone::slim_header(
                    "catalog-artist-slim",
                    self.name(),
                    self.detail
                        .as_ref()
                        .and_then(|detail| detail.artwork.as_ref()),
                    true,
                    move |_, cx| actions::play_listing(top_keys.clone(), 0, cx),
                    cx,
                ))
        });
        let scroll = self.scroll.clone();
        let scroller = div()
            .id("catalog-artist")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                v_flex()
                    .w_full()
                    .px(skin::arrangement().pages.padding)
                    .pt(skin::arrangement().pages.padding)
                    .pb_10()
                    .gap_8()
                    .when(compact, |column| column.px_4().pt_4().gap_6())
                    .when(banner.is_none(), |page| {
                        page.child(PageHeader::new(self.name()))
                    })
                    .when(self.loading, |page| {
                        page.child(crate::page::placeholder_bands(cx))
                    })
                    .when_some(self.error.clone(), |page, failure| {
                        page.child(failure.state(cx.listener(|this, _, _, cx| this.load(cx))))
                    })
                    .children(banner)
                    .child(self.shelves.clone())
                    .children(about),
            );
        div()
            .relative()
            .size_full()
            .child(scroller)
            .child(components::scroll::bar(
                "catalog-artist-scrollbar",
                &self.scroll,
            ))
            .on_prepaint(move |_, _, cx| {
                let scrolled = -scroll.offset().y;
                owner
                    .update(cx, |this, cx| {
                        let pinned = pinned(scrolled, top, this.banner_height);
                        if this.pinned != pinned {
                            this.pinned = pinned;
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .children(slim)
            .into_any_element()
    }
}

/// Whether the banner has scrolled wholly out from under `top`, so the slim header stands in for it.
fn pinned(scrolled: Pixels, top: Pixels, banner: Option<Pixels>) -> bool {
    banner.is_some_and(|banner| banner > px(0.) && scrolled >= top + banner)
}

fn top_songs(detail: &CatalogDetail) -> Vec<String> {
    detail
        .shelves
        .iter()
        .find(|shelf| {
            !shelf.items.is_empty() && shelf.items.iter().all(|item| item.track.is_some())
        })
        .map(|shelf| {
            shelf
                .items
                .iter()
                .filter_map(|item| item.track.as_ref().map(|track| track.key.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn about(text: String, cx: &App) -> AnyElement {
    v_flex()
        .w_full()
        .gap_4()
        .child(SectionHeading::new(t("artist_about")))
        .child(
            div()
                .w_full()
                .max_w(rems(56.))
                .p_6()
                .rounded(style::radius_xl())
                .bg(style::white(style::RAISED, cx))
                .border_1()
                .border_color(style::white(style::BORDER_SOFT, cx))
                .text_sm()
                .line_height(relative(1.7))
                .text_color(style::white(style::TEXT_SECONDARY, cx))
                .child(SharedString::from(text.trim().to_string())),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slim_header_waits_for_the_whole_banner() {
        assert!(!pinned(px(299.), px(32.), Some(px(268.))));
        assert!(pinned(px(300.), px(32.), Some(px(268.))));
    }

    #[test]
    fn an_unmeasured_banner_never_pins() {
        assert!(!pinned(px(10_000.), px(32.), None));
    }

    fn track_row(key: &str) -> TrackInfo {
        TrackInfo {
            key: key.to_string(),
            uid: key.to_string(),
            title: key.to_string(),
            ..TrackInfo::default()
        }
    }

    #[test]
    fn playlist_pager_accumulates_pages_dedupes_seam_and_stops_on_repeat_or_empty() {
        let mut pager = PlaylistPager::default();
        let next = pager.reset(
            vec![track_row("t1"), track_row("t2")],
            Some("cursor-2".to_string()),
        );
        assert_eq!(next.as_deref(), Some("cursor-2"));

        let (appended, next) = pager.append(
            vec![track_row("t2"), track_row("t3"), track_row("t4")],
            Some("cursor-3".to_string()),
        );
        assert!(appended);
        assert_eq!(next.as_deref(), Some("cursor-3"));

        let (appended, next) = pager.append(vec![track_row("t5")], Some("cursor-2".to_string()));
        assert!(appended);
        assert_eq!(next, None);

        let keys: Vec<&str> = pager.tracks.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["t1", "t2", "t3", "t4", "t5"]);
    }

    #[test]
    fn playlist_pager_allows_retrying_a_stalled_cursor_and_enforces_page_cap() {
        let mut pager = PlaylistPager::default();
        let first = pager
            .reset(vec![track_row("t1")], Some("cursor-2".to_string()))
            .expect("first cursor");
        assert_eq!(pager.retry(first.clone()).as_deref(), Some("cursor-2"));

        let (appended, next) = pager.append(vec![track_row("t1")], Some("cursor-3".to_string()));
        assert!(!appended);
        assert_eq!(next, None);
        assert!(pager.is_incomplete());

        let mut capped = PlaylistPager::default();
        let mut cursor = capped.reset(vec![track_row("t0")], Some("c1".to_string()));
        let mut idx = 1usize;
        while cursor.is_some() {
            idx += 1;
            let (_, next) =
                capped.append(vec![track_row(&format!("t{idx}"))], Some(format!("c{idx}")));
            cursor = next;
        }
        assert_eq!(capped.pages_loaded, MAX_PLAYLIST_PAGES);
        assert!(capped.is_incomplete());
        assert_eq!(capped.retry("c-extra".to_string()), None);
    }
}
