//! Browse catalogs from the active source. Tracks are registered in the library
//! so clients can queue them by key; tile images are served through `ArtworkApi`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use api::{
    ApiError, ArtworkRef, ArtworkTarget, CatalogActions, CatalogChip, CatalogDetail,
    CatalogDetailRequest, CatalogHeader, CatalogItem, CatalogItemKind, CatalogPage, CatalogShelf,
    DiscoverRows, ForYou, ForYouUnavailable, ShelfLayout, Table,
};
use rand::seq::SliceRandom;
use server::source::{MixSeed, RadioPage};
use server::ytmusic::discover::{
    BrowsePage, DiscoverHome, DiscoverItem, DiscoverShelf, ItemActions, LinkKind, PageHeader,
};
use tokio::sync::OnceCell;

use server::source::MediaSource;

use crate::error::db_error;
use crate::library::LibraryService;
use crate::session::SessionHandle;
use crate::sources::source_error;

mod artist_info;

/// Roughly a few pages of browsing; the oldest tiles fall out.
const MAX_REMEMBERED_TILES: usize = 4096;

/// How many liked tracks seed the "For you" mix.
/// Songs a sonic path steps through, both ends included.
const SONIC_PATH_LEN: u32 = 25;

const FOR_YOU_SEEDS: usize = 5;
/// How many songs from the top of each seed's radio join it.
const FOR_YOU_PER_RADIO: usize = 3;

/// How many tiles a Discover row picks from the library.
const DISCOVER_ROW_LIMIT: usize = 24;
/// A favorite neither played nor liked for this long is forgotten.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(90 * 24 * 60 * 60);
/// How many of the most played tracks count as favorites beside the liked ones.
const MOST_PLAYED: usize = 100;

/// One build per source, shared by every caller that asks while it runs.
type Build<T> = Arc<OnceCell<Result<T, ApiError>>>;
type Builds<T> = Mutex<HashMap<config::Source, Build<T>>>;
type ForYouMixes = Builds<Vec<reader::Track>>;
type DiscoverPicks = Builds<DiscoverPick>;

/// A source's Discover rows as the source and the library gave them, made wire rows on each ask.
#[derive(Debug, Clone, Default)]
struct DiscoverPick {
    mixes: Vec<DiscoverItem>,
    never_played: Vec<reader::Album>,
    forgotten: Vec<reader::Track>,
}

pub struct CatalogService {
    db: db::Db,
    session: SessionHandle,
    library: Arc<LibraryService>,
    thumbnails: Mutex<Thumbnails>,
    for_you: ForYouMixes,
    discover: DiscoverPicks,
}

#[derive(Default)]
struct Thumbnails {
    by_id: HashMap<String, String>,
    order: VecDeque<String>,
}

impl CatalogService {
    pub fn new(db: db::Db, session: SessionHandle, library: Arc<LibraryService>) -> Arc<Self> {
        Arc::new(Self {
            db,
            session,
            library,
            thumbnails: Mutex::new(Thumbnails::default()),
            for_you: Mutex::default(),
            discover: Mutex::default(),
        })
    }

    /// The active source to read the catalog from; offline mode on a source across the internet refuses every such read.
    fn source(&self) -> Result<server::source::ActiveSource, ApiError> {
        if self.library.offline_reads() {
            return Err(offline_refusal());
        }
        Ok(Arc::from(server::source::active(
            self.db.clone(),
            &self.session.sources(),
        )))
    }

    /// The image for a tile, if one was remembered from a page this session
    /// served. Used by the artwork service, which is why it is public.
    pub fn thumbnail(&self, id: &str) -> Option<String> {
        self.thumbnails.lock().ok()?.by_id.get(id).cloned()
    }

    fn remember_thumbnail(&self, id: &str, url: Option<&str>) -> Option<ArtworkRef> {
        let url = url.filter(|url| !url.is_empty())?;
        let mut cache = self.thumbnails.lock().ok()?;
        cache.order.retain(|saved| saved != id);
        cache.order.push_back(id.to_string());
        cache.by_id.insert(id.to_string(), url.to_string());
        while cache.order.len() > MAX_REMEMBERED_TILES {
            if let Some(oldest) = cache.order.pop_front() {
                cache.by_id.remove(&oldest);
            }
        }
        Some(crate::artwork::url_ref(
            ArtworkTarget::Catalog(id.to_string()),
            url,
        ))
    }

    /// Convert a browse page `source` served, registering its songs and tile images so later requests resolve them.
    fn page(&self, home: DiscoverHome, source: &dyn MediaSource) -> CatalogPage {
        CatalogPage {
            shelves: self.shelves(home.shelves, source),
            continuation: home.continuation,
        }
    }

    fn shelves(
        &self,
        mut shelves: Vec<DiscoverShelf>,
        source: &dyn MediaSource,
    ) -> Vec<CatalogShelf> {
        let songs = shelves
            .iter_mut()
            .flat_map(|shelf| shelf.items.iter_mut())
            .filter_map(|item| match item {
                DiscoverItem::Song(track, _)
                | DiscoverItem::Video(track, _)
                | DiscoverItem::Episode { track, .. } => Some(&mut **track),
                _ => None,
            });
        crate::wire::listed_by(source.source(), songs);
        let songs: Vec<reader::Track> = shelves
            .iter()
            .flat_map(|shelf| shelf.items.iter())
            .filter_map(|item| match item {
                DiscoverItem::Song(track, _)
                | DiscoverItem::Video(track, _)
                | DiscoverItem::Episode { track, .. } => Some((**track).clone()),
                _ => None,
            })
            .collect();
        self.library.register_transient(&songs);
        shelves
            .into_iter()
            .map(|shelf| {
                let layout = layout(shelf.layout);
                let (more_ref, more_kind) = match shelf.more {
                    Some(link) => (Some(link.id), link_kind(link.kind)),
                    None => (None, CatalogItemKind::Unknown),
                };
                CatalogShelf {
                    title: shelf.title,
                    strapline: shelf.strapline,
                    more_ref,
                    more_kind,
                    layout,
                    continuation: shelf.continuation,
                    search_filter: shelf.search_filter.map(str::to_string),
                    items: shelf
                        .items
                        .into_iter()
                        .map(|item| self.item(item, source))
                        .collect(),
                }
            })
            .collect()
    }

    fn item(&self, item: DiscoverItem, source: &dyn MediaSource) -> CatalogItem {
        match item {
            // A song's artwork is the track's own, so the tile and the queue
            // row cannot disagree about which picture belongs to it.
            DiscoverItem::Song(track, item_actions) => CatalogItem {
                kind: CatalogItemKind::Track,
                id: track.id.key().into_owned(),
                title: track.title.clone(),
                subtitle: Some(track.artist.clone()),
                artwork: crate::artwork::track_ref(&track),
                explicit: track.explicit,
                web_url: source.web_url(&track),
                track: Some(crate::wire::track_info(&track, self.session.offline())),
                accent: None,
                actions: actions(item_actions),
            },
            DiscoverItem::Playlist {
                playlist_id,
                title,
                subtitle,
                thumbnail,
                actions: item_actions,
            } => CatalogItem {
                artwork: self.remember_thumbnail(&playlist_id, thumbnail.as_deref()),
                kind: CatalogItemKind::Playlist,
                web_url: source.playlist_web_url(&playlist_id),
                id: playlist_id,
                title,
                subtitle: Some(subtitle),
                track: None,
                accent: None,
                actions: actions(item_actions),
                ..CatalogItem::default()
            },
            DiscoverItem::Album {
                browse_id,
                title,
                subtitle,
                thumbnail,
                actions: item_actions,
                explicit,
            } => CatalogItem {
                artwork: self.remember_thumbnail(&browse_id, thumbnail.as_deref()),
                kind: CatalogItemKind::Album,
                web_url: source.album_web_url(&browse_id),
                id: browse_id,
                title,
                subtitle: Some(subtitle),
                track: None,
                accent: None,
                actions: actions(item_actions),
                explicit,
            },
            DiscoverItem::Artist {
                channel_id,
                name,
                subtitle,
                thumbnail,
                actions: item_actions,
            } => CatalogItem {
                artwork: self.remember_thumbnail(&channel_id, thumbnail.as_deref()),
                kind: CatalogItemKind::Artist,
                web_url: source.artist_web_url(&channel_id),
                id: channel_id,
                title: name,
                subtitle,
                track: None,
                accent: None,
                actions: actions(item_actions),
                ..CatalogItem::default()
            },
            DiscoverItem::Mood {
                browse_id,
                title,
                thumbnail,
                accent,
            } => CatalogItem {
                artwork: self.remember_thumbnail(&browse_id, thumbnail.as_deref()),
                kind: CatalogItemKind::Mood,
                id: browse_id,
                title,
                accent: accent.map(|argb| format!("#{:06x}", argb & 0x00ff_ffff)),
                actions: CatalogActions::default(),
                ..CatalogItem::default()
            },
            DiscoverItem::Video(track, item_actions) => CatalogItem {
                kind: CatalogItemKind::Video,
                ..self.item(DiscoverItem::Song(track, item_actions), source)
            },
            DiscoverItem::Episode {
                track,
                browse_id,
                published,
            } => {
                let item = self.item(DiscoverItem::Song(track, ItemActions::default()), source);
                let subtitle: Vec<&str> = [published.as_deref(), item.subtitle.as_deref()]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect();
                CatalogItem {
                    kind: CatalogItemKind::Episode,
                    id: browse_id,
                    subtitle: (!subtitle.is_empty()).then(|| subtitle.join(" • ")),
                    ..item
                }
            }
            DiscoverItem::Podcast {
                browse_id,
                title,
                subtitle,
                thumbnail,
            } => CatalogItem {
                artwork: self.remember_thumbnail(&browse_id, thumbnail.as_deref()),
                kind: CatalogItemKind::Podcast,
                web_url: source.album_web_url(&browse_id),
                id: browse_id,
                title,
                subtitle: Some(subtitle),
                track: None,
                accent: None,
                actions: CatalogActions::default(),
                ..CatalogItem::default()
            },
            DiscoverItem::Page { page_id, title } => CatalogItem {
                kind: CatalogItemKind::Page,
                id: page_id,
                title,
                ..CatalogItem::default()
            },
        }
    }

    pub async fn catalog(&self, continuation: Option<&str>) -> Result<CatalogPage, ApiError> {
        let source = self.source()?;
        let home = match continuation {
            Some(token) => source.discover_continuation(token).await,
            None => source.discover_home().await,
        }
        .map_err(source_error)?;
        Ok(self.page(home, &*source))
    }

    pub async fn detail(&self, request: CatalogDetailRequest) -> Result<CatalogDetail, ApiError> {
        if request.id.is_empty() {
            return Err(ApiError::invalid_input(
                "a catalog entity is opened by its id",
            ));
        }
        if request.kind == CatalogItemKind::Artist && self.library.offline_reads() {
            return self.offline_artist(&request.id).await;
        }
        let offline = self.session.offline();
        let source = self.source()?;
        match request.kind {
            CatalogItemKind::Album => {
                let album = self.remote_album(&*source, &request.id).await?;
                let artwork = self.remember_thumbnail(&album.browse_id, album.thumbnail.as_deref());
                let artist_key = album.artist_id.as_deref().map(str::to_string);
                Ok(CatalogDetail {
                    kind: CatalogItemKind::Album,
                    // A source with albums but no album pages shares the first track's.
                    web_url: source
                        .album_web_url(&album.browse_id)
                        .or_else(|| album.tracks.first().and_then(|track| source.web_url(track))),
                    id: album.browse_id,
                    title: album.title,
                    artist_key,
                    subtitle: album.artist,
                    description: album.description,
                    artwork,
                    playback_id: album.audio_playlist_id,
                    year: album.year,
                    header: CatalogHeader::Detail,
                    actions: actions(album.actions),
                    release_kind: album.kind.map(|kind| match kind {
                        server::source::ReleaseKind::Album => api::ReleaseKind::Album,
                        server::source::ReleaseKind::Single => api::ReleaseKind::Single,
                        server::source::ReleaseKind::Ep => api::ReleaseKind::Ep,
                        server::source::ReleaseKind::Audiobook => api::ReleaseKind::Audiobook,
                    }),
                    tracks: album
                        .tracks
                        .iter()
                        .map(|track| crate::wire::track_info(track, offline))
                        .collect(),
                    ..Default::default()
                })
            }
            CatalogItemKind::Playlist => {
                let page = self
                    .playlist_page(&*source, &request.id, request.continuation)
                    .await?;
                let header = page.header.unwrap_or_default();
                let artwork = self
                    .remember_thumbnail(&request.id, header.thumbnail.as_deref())
                    .or_else(|| {
                        self.thumbnail(&request.id).map(|url| {
                            crate::artwork::url_ref(
                                ArtworkTarget::Catalog(request.id.clone()),
                                &url,
                            )
                        })
                    })
                    .or_else(|| page.tracks.first().and_then(crate::artwork::track_ref));
                let title = match header.title.trim() {
                    "" => request.id.clone(),
                    _ => header.title,
                };
                Ok(CatalogDetail {
                    kind: CatalogItemKind::Playlist,
                    web_url: source.playlist_web_url(&request.id),
                    id: request.id,
                    title,
                    owner: header.owner,
                    description: header.description,
                    plays: header.plays,
                    actions: actions(header.actions),
                    privacy: header.privacy.map(privacy),
                    artwork,
                    tracks: page
                        .tracks
                        .iter()
                        .map(|track| crate::wire::track_info(track, offline))
                        .collect(),
                    continuation: page.next,
                    header: CatalogHeader::Detail,
                    ..Default::default()
                })
            }
            CatalogItemKind::Artist => {
                let key = request.id;
                let filed = crate::artist_row::find(&self.db, source.source(), &key).await?;
                // An artist the library hasn't filed is one the source just listed, by the id it issued.
                let channel_id = match filed {
                    Some(row) => match row.source_id {
                        Some(id) => id,
                        None => return self.library_artist(&key).await,
                    },
                    None => key,
                };
                let artist = source
                    .fetch_artist(&channel_id)
                    .await
                    .map_err(source_error)?;
                if source
                    .name_artist(&channel_id, &artist.name)
                    .await
                    .unwrap_or(false)
                {
                    self.session.invalidate(api::Table::Artists);
                    self.session.invalidate(api::Table::Tracks);
                }
                let page = self.page(
                    DiscoverHome {
                        shelves: artist.sections,
                        continuation: None,
                    },
                    &*source,
                );
                let artwork =
                    self.remember_thumbnail(&artist.channel_id, artist.banner_thumbnail.as_deref());
                Ok(CatalogDetail {
                    kind: CatalogItemKind::Artist,
                    web_url: source.artist_web_url(&artist.channel_id),
                    id: artist.channel_id,
                    title: artist.name,
                    subtitle: artist.subscribers,
                    monthly_listeners: artist.monthly_listeners,
                    description: artist.description,
                    artwork,
                    shuffle_radio: artist.shuffle_ref,
                    mix_radio: artist.mix_ref,
                    shelves: page.shelves,
                    continuation: page.continuation,
                    header: CatalogHeader::Artist,
                    actions: actions(artist.actions),
                    ..Default::default()
                })
            }
            CatalogItemKind::Page
            | CatalogItemKind::Mood
            | CatalogItemKind::Podcast
            | CatalogItemKind::Episode => {
                let page = source
                    .browse_page(&request.id, request.continuation.as_deref())
                    .await
                    .map_err(source_error)?;
                Ok(self.browse_detail(request, page, &*source))
            }
            // A song's own page is what the source relates to it.
            CatalogItemKind::Track | CatalogItemKind::Video => {
                let page = source.related(&request.id).await.map_err(source_error)?;
                Ok(self.browse_detail(request, page, &*source))
            }
            CatalogItemKind::Unknown => Err(ApiError::unsupported(
                "this catalog kind has no detail page",
            )),
        }
    }

    /// A saved album from a source that stores no browse id is found by name,
    /// which is why the id alone is enough here.
    async fn remote_album(
        &self,
        source: &dyn MediaSource,
        id: &str,
    ) -> Result<server::source::RemoteAlbum, ApiError> {
        let mut album = match source.fetch_album_by_ref(id).await.map_err(source_error)? {
            Some(album) => album,
            None => source.fetch_album(id).await.map_err(source_error)?,
        };
        crate::wire::listed_by(source.source(), &mut album.tracks);
        self.library.register_transient(&album.tracks);
        Ok(album)
    }

    async fn playlist_page(
        &self,
        source: &dyn MediaSource,
        id: &str,
        continuation: Option<String>,
    ) -> Result<server::source::PlaylistPage, ApiError> {
        let mut page = source
            .fetch_playlist_entries_page(id, continuation)
            .await
            .map_err(source_error)?;
        crate::wire::listed_by(source.source(), &mut page.tracks);
        self.library.register_transient(&page.tracks);
        Ok(page)
    }

    pub async fn album_tracks(&self, id: &str) -> Result<Vec<reader::Track>, ApiError> {
        let tracks = self.remote_album(&*self.source()?, id).await?.tracks;
        match tracks.is_empty() {
            true => Err(ApiError::not_found("that album has no tracks to play")),
            false => Ok(tracks),
        }
    }

    /// A page with nothing new past its seam, or a token handed out before,
    /// ends the walk.
    pub async fn playlist_tracks(&self, id: &str) -> Result<Vec<reader::Track>, ApiError> {
        let source = self.source()?;
        let mut tracks = Vec::new();
        let mut tokens = std::collections::HashSet::new();
        let mut cursor = None;
        loop {
            let page = self.playlist_page(&*source, id, cursor).await?;
            let repeated = seam_overlap(&tracks, &page.tracks);
            let fresh = page.tracks.len() - repeated;
            tracks.extend(page.tracks.into_iter().skip(repeated));
            match page.next {
                Some(next) if fresh > 0 && tokens.insert(next.clone()) => cursor = Some(next),
                _ => break,
            }
        }
        match tracks.is_empty() {
            true => Err(ApiError::not_found("that playlist has no tracks to play")),
            false => Ok(tracks),
        }
    }

    /// Looks up a key no listing this session served.
    pub async fn track(&self, key: &str) -> Result<Option<reader::Track>, ApiError> {
        let source = self.source()?;
        let Some(mut track) = source.fetch_track(key).await.map_err(source_error)? else {
            return Ok(None);
        };
        crate::wire::listed_by(source.source(), [&mut track]);
        self.library
            .register_transient(std::slice::from_ref(&track));
        Ok(Some(track))
    }

    fn browse_detail(
        &self,
        request: CatalogDetailRequest,
        page: BrowsePage,
        source: &dyn MediaSource,
    ) -> CatalogDetail {
        let id = request.id;
        let artwork = self.remember_thumbnail(&id, page.thumbnail.as_deref());
        CatalogDetail {
            kind: request.kind,
            title: page.title,
            subtitle: page.subtitle,
            description: page.description,
            artwork,
            playback_id: page.playback_id,
            header: match page.header {
                PageHeader::None => CatalogHeader::None,
                PageHeader::Title => CatalogHeader::Title,
                PageHeader::Detail => CatalogHeader::Detail,
                PageHeader::Artist => CatalogHeader::Artist,
            },
            chips: page
                .chips
                .into_iter()
                .map(|chip| CatalogChip {
                    id: chip.page_id,
                    label: chip.title,
                    selected: chip.selected,
                })
                .collect(),
            web_url: match request.kind {
                CatalogItemKind::Podcast => source.album_web_url(&id),
                _ => None,
            },
            owner: page.owner,
            plays: page.plays,
            shelves: self.shelves(page.shelves, source),
            continuation: page.continuation,
            actions: actions(page.actions),
            privacy: page.privacy.map(privacy),
            id,
            ..Default::default()
        }
    }

    /// Filtered search only; the plain search is the library's.
    pub async fn search(
        &self,
        request: api::SearchRequest,
    ) -> Result<api::SearchResults, ApiError> {
        let source = self.source()?;
        // A continuation page is parsed as its filter's kind, so it travels with it.
        let filter = request
            .filter
            .as_deref()
            .ok_or_else(|| ApiError::invalid_input("a search continuation needs its filter"))?;
        let page = source
            .search_shelves(&request.query, filter, request.continuation.as_deref())
            .await
            .map_err(source_error)?;
        Ok(api::SearchResults {
            shelves: self.shelves(page.shelves, &*source),
            continuation: page.continuation,
            correction: page.correction,
            ..Default::default()
        })
    }

    pub async fn search_suggestions(
        &self,
        query: &str,
    ) -> Result<Vec<api::SearchSuggestion>, ApiError> {
        use server::ytmusic::browse::search::Suggestion;
        let source = self.source()?;
        let suggestions = source
            .search_suggestions(query)
            .await
            .map_err(source_error)?;
        // Through the shelf conversion, so their songs are registered like any browse row's.
        let mut hits = Vec::new();
        let mut order = Vec::new();
        for suggestion in suggestions {
            match suggestion {
                Suggestion::Query { text, from_history } => order.push(Some((text, from_history))),
                Suggestion::Item(item) => {
                    hits.push(item);
                    order.push(None);
                }
            }
        }
        let shelf = DiscoverShelf {
            title: String::new(),
            strapline: None,
            more: None,
            items: hits,
            layout: server::ytmusic::discover::ShelfLayout::List,
            continuation: None,
            search_filter: None,
        };
        let mut hits = self
            .shelves(vec![shelf], &*source)
            .into_iter()
            .flat_map(|shelf| shelf.items);
        Ok(order
            .into_iter()
            .filter_map(|entry| match entry {
                Some((text, from_history)) => Some(api::SearchSuggestion {
                    text,
                    from_history,
                    item: None,
                }),
                None => hits.next().map(|item| api::SearchSuggestion {
                    text: item.title.clone(),
                    from_history: false,
                    item: Some(item),
                }),
            })
            .collect())
    }

    /// An artist the source issued no id for has no catalog page, so it is the tracks the library files under it.
    async fn library_artist(&self, key: &str) -> Result<CatalogDetail, ApiError> {
        let artist = self.library.artist(key).await?.info;
        let every = api::Page {
            offset: 0,
            limit: u32::MAX,
        };
        let tracks = self.library.artist_tracks(key, every).await?.items;
        Ok(CatalogDetail {
            kind: CatalogItemKind::Artist,
            id: key.to_string(),
            title: artist.name,
            artwork: artist.artwork,
            tracks,
            ..Default::default()
        })
    }

    /// In offline mode an artist is the library's page of the songs with a copy here, and one the library does not file has none.
    async fn offline_artist(&self, key: &str) -> Result<CatalogDetail, ApiError> {
        let source = self.session.sources().active.clone();
        match crate::artist_row::find(&self.db, &source, key).await? {
            Some(row) => self.library_artist(&row.key).await,
            None => Err(offline_refusal()),
        }
    }

    pub async fn follow(&self, artist_ref: &str, follow: bool) -> Result<(), ApiError> {
        if artist_ref.trim().is_empty() {
            return Err(ApiError::invalid_input("no artist to follow"));
        }
        // Follow state is read fresh from the source, so no table to invalidate.
        let source = self.source()?;
        if !source.capabilities().library_actions.follow {
            return Err(ApiError::unsupported("following"));
        }
        source
            .follow(artist_ref, follow)
            .await
            .map_err(source_error)
    }

    pub async fn save(&self, item_ref: &str, saved: bool) -> Result<(), ApiError> {
        if item_ref.trim().is_empty() {
            return Err(ApiError::invalid_input("nothing to save"));
        }
        let source = self.source()?;
        if !source.capabilities().library_actions.save {
            return Err(ApiError::unsupported("saving to the library"));
        }
        source.save(item_ref, saved).await.map_err(source_error)?;
        // A saved album or playlist joins the source's library listing.
        self.session.invalidate(Table::Albums);
        self.session.invalidate(Table::Playlists);
        Ok(())
    }

    pub async fn remove_from_history(&self, token: &str) -> Result<(), ApiError> {
        if token.trim().is_empty() {
            return Err(ApiError::invalid_input("no history token"));
        }
        let source = self.source()?;
        if !source.capabilities().library_actions.remove_from_history {
            return Err(ApiError::unsupported("history removal"));
        }
        source
            .remove_from_history(token)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Recents);
        Ok(())
    }

    /// A source's mix seeded by one track, with the seed pinned to the front.
    ///
    /// Sources return the seed somewhere in the list, or not at all; a caller
    /// that asked to start from this track means it should play first.
    pub async fn track_radio(&self, key: &str) -> Result<RadioPage, ApiError> {
        let source = self.source()?;
        let mut page = source.start_radio(key).await.map_err(source_error)?;
        crate::wire::listed_by(source.source(), &mut page.tracks);
        self.library.register_transient(&page.tracks);
        let seed = match take_seed(&mut page.tracks, key) {
            Some(seed) => seed,
            None => self.seed_track(key).await?,
        };
        page.tracks.insert(0, seed);
        Ok(page)
    }

    pub async fn playlist_radio(&self, id: &str) -> Result<RadioPage, ApiError> {
        let source = self.source()?;
        let page = source
            .start_playlist_radio(id)
            .await
            .map_err(source_error)?;
        Ok(self.listed_page(&*source, page))
    }

    pub async fn album_radio(&self, id: &str) -> Result<RadioPage, ApiError> {
        self.mix(MixSeed::Album, &[id.to_string()]).await
    }

    pub async fn artist_radio(&self, artist: &str) -> Result<RadioPage, ApiError> {
        let row = self.library.artist_row(artist).await?;
        let source_id = row
            .source_id
            .ok_or_else(|| ApiError::not_found("the source does not know that artist"))?;
        self.mix(MixSeed::Artist, &[source_id]).await
    }

    pub async fn mix_radio(&self, keys: &[String]) -> Result<RadioPage, ApiError> {
        self.mix(MixSeed::Tracks, keys).await
    }

    pub async fn sonic_path(&self, from_key: &str, to_key: &str) -> Result<RadioPage, ApiError> {
        let source = self.source()?;
        let page = source
            .sonic_path(from_key, to_key, SONIC_PATH_LEN)
            .await
            .map_err(source_error)?;
        self.mix_page(&*source, page)
    }

    async fn mix(&self, seed: MixSeed, refs: &[String]) -> Result<RadioPage, ApiError> {
        let source = self.source()?;
        let page = source.start_mix(seed, refs).await.map_err(source_error)?;
        self.mix_page(&*source, page)
    }

    /// A mix that found nothing is an error: an empty page would replace the queue with nothing.
    fn mix_page(&self, source: &dyn MediaSource, page: RadioPage) -> Result<RadioPage, ApiError> {
        if page.tracks.is_empty() {
            return Err(ApiError::not_found("nothing to build a mix from"));
        }
        Ok(self.listed_page(source, page))
    }

    fn listed_page(&self, source: &dyn MediaSource, mut page: RadioPage) -> RadioPage {
        crate::wire::listed_by(source.source(), &mut page.tracks);
        self.library.register_transient(&page.tracks);
        page
    }

    pub async fn more_radio(&self, cursor: &str) -> Result<RadioPage, ApiError> {
        let source = self.source()?;
        let mut page = source.more_radio(cursor).await.map_err(source_error)?;
        crate::wire::listed_by(source.source(), &mut page.tracks);
        self.library.register_transient(&page.tracks);
        Ok(page)
    }

    /// The seed itself, when the mix did not include it.
    async fn seed_track(&self, key: &str) -> Result<reader::Track, ApiError> {
        if let Some(track) = self
            .db
            .tracks_by_keys(&self.session.sources().active, &[key.to_string()])
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?
            .into_iter()
            .next()
        {
            return Ok(track);
        }
        self.library
            .transient_track(key)
            .ok_or_else(|| ApiError::not_found("unknown radio seed"))
    }

    pub async fn for_you(&self) -> Result<ForYou, ApiError> {
        self.for_you_mix(false).await
    }

    pub async fn refresh_for_you(&self) -> Result<ForYou, ApiError> {
        self.for_you_mix(true).await
    }

    async fn for_you_mix(&self, fresh: bool) -> Result<ForYou, ApiError> {
        let source = self.source()?;
        let track_radio = source.capabilities().radio.track;
        let likes = match track_radio {
            true => source.favorites().await.map_err(source_error)?,
            false => Vec::new(),
        };
        if let Some(reason) = for_you_unavailable(track_radio, &likes) {
            return Ok(ForYou::Unavailable(reason));
        }
        let build = held_build(&self.for_you, source.source(), fresh);
        let built = build
            .get_or_init(|| {
                mix_for_you(likes, |seed| {
                    let source = &source;
                    async move { self.radio_songs(source.as_ref(), &seed).await }
                })
            })
            .await
            .clone();
        match built {
            Ok(tracks) => {
                self.library.register_transient(&tracks);
                let offline = self.session.offline();
                Ok(ForYou::Mix(
                    tracks
                        .iter()
                        .map(|track| crate::wire::track_info(track, offline))
                        .collect(),
                ))
            }
            Err(error) => {
                forget_failed(&self.for_you, source.source(), &build);
                Err(error)
            }
        }
    }

    pub async fn discover_rows(&self) -> Result<DiscoverRows, ApiError> {
        self.discover(false).await
    }

    pub async fn refresh_discover_rows(&self) -> Result<DiscoverRows, ApiError> {
        self.discover(true).await
    }

    async fn discover(&self, fresh: bool) -> Result<DiscoverRows, ApiError> {
        let source = self.source()?;
        let build = held_build(&self.discover, source.source(), fresh);
        let built = build
            .get_or_init(|| pick_discover(source.as_ref(), &self.db, utils::unix_now()))
            .await
            .clone();
        match built {
            Ok(pick) => {
                let offline = self.session.offline();
                Ok(DiscoverRows {
                    mixes: pick
                        .mixes
                        .into_iter()
                        .map(|item| self.item(item, source.as_ref()))
                        .collect(),
                    never_played: pick
                        .never_played
                        .iter()
                        .map(crate::library::album_info)
                        .collect(),
                    forgotten_favorites: pick
                        .forgotten
                        .iter()
                        .map(|track| crate::wire::track_info(track, offline))
                        .collect(),
                })
            }
            Err(error) => {
                forget_failed(&self.discover, source.source(), &build);
                Err(error)
            }
        }
    }

    /// A seed's radio as its source ranks it; unlike [`Self::track_radio`] the seed is not pinned, since the mix drops it.
    async fn radio_songs(
        &self,
        source: &dyn MediaSource,
        seed: &str,
    ) -> Result<Vec<reader::Track>, ApiError> {
        let mut page = source.start_radio(seed).await.map_err(source_error)?;
        crate::wire::listed_by(source.source(), &mut page.tracks);
        Ok(page.tracks)
    }
}

fn offline_refusal() -> ApiError {
    ApiError::new(
        api::ErrorCode::SourceUnreachable,
        "offline mode is on, and this needs the source across the internet",
    )
    .because(api::ErrorReason::OfflineMode)
}

fn for_you_unavailable(track_radio: bool, likes: &[String]) -> Option<ForYouUnavailable> {
    match (track_radio, likes.is_empty()) {
        (false, _) => Some(ForYouUnavailable::NoTrackRadio),
        (true, true) => Some(ForYouUnavailable::NoLikes),
        (true, false) => None,
    }
}

/// The build a request for `source`'s rows joins: the held one, or a new one when there is none or `fresh` asks to drop it.
fn held_build<T>(builds: &Builds<T>, source: &config::Source, fresh: bool) -> Build<T> {
    let mut builds = builds.lock().unwrap_or_else(PoisonError::into_inner);
    if fresh {
        builds.remove(source);
    }
    builds.entry(source.clone()).or_default().clone()
}

/// A failed build is not one to keep: the next request tries again, unless a refresh already replaced it.
fn forget_failed<T>(builds: &Builds<T>, source: &config::Source, build: &Build<T>) {
    let mut builds = builds.lock().unwrap_or_else(PoisonError::into_inner);
    if builds
        .get(source)
        .is_some_and(|held| Arc::ptr_eq(held, build))
    {
        builds.remove(source);
    }
}

/// The source's mixes, and where kopuz's play counts are its whole history, a pick of unplayed albums and forgotten favorites as of `now`.
async fn pick_discover(
    source: &dyn MediaSource,
    db: &db::Db,
    now: i64,
) -> Result<DiscoverPick, ApiError> {
    let mixes = source.personal_mixes().await.map_err(source_error)?;
    if !source.capabilities().complete_play_history {
        return Ok(DiscoverPick {
            mixes,
            ..DiscoverPick::default()
        });
    }
    let key = source.source();
    let mut never_played = db.unplayed_albums(key).await.map_err(db_error)?;
    never_played.shuffle(&mut rand::rng());
    never_played.truncate(DISCOVER_ROW_LIMIT);
    let likes = db
        .favorites_liked_at(key.as_str())
        .await
        .map_err(db_error)?;
    let plays = db.play_history(key).await.map_err(db_error)?;
    let cutoff = now.saturating_sub(FORGOTTEN_AFTER.as_secs() as i64);
    let keys = forgotten_keys(&likes, &plays, cutoff);
    let mut forgotten = db.tracks_by_keys(key, &keys).await.map_err(db_error)?;
    forgotten.shuffle(&mut rand::rng());
    forgotten.truncate(DISCOVER_ROW_LIMIT);
    Ok(DiscoverPick {
        mixes,
        never_played,
        forgotten,
    })
}

/// The liked tracks and the [`MOST_PLAYED`] most played whose last play or like came before `cutoff`.
fn forgotten_keys(likes: &[(String, i64)], plays: &[db::PlayRecord], cutoff: i64) -> Vec<String> {
    let played: HashMap<&str, Option<i64>> = plays
        .iter()
        .map(|record| (record.track_key.as_str(), record.last_played_at))
        .collect();
    let liked: HashMap<&str, i64> = likes.iter().map(|(key, at)| (key.as_str(), *at)).collect();
    let candidates = likes.iter().map(|(key, _)| key.as_str()).chain(
        plays
            .iter()
            .take(MOST_PLAYED)
            .map(|record| record.track_key.as_str()),
    );
    let mut seen = HashSet::new();
    let mut forgotten = Vec::new();
    for key in candidates {
        if !seen.insert(key) {
            continue;
        }
        // An undated play had left the recent history before times were kept, so it counts as long ago.
        let last_play = played.get(key).copied().flatten();
        let touched = last_play.max(liked.get(key).copied());
        if touched.is_none_or(|at| at < cutoff) {
            forgotten.push(key.to_string());
        }
    }
    forgotten
}

/// Radios from up to [`FOR_YOU_SEEDS`] random likes, the top [`FOR_YOU_PER_RADIO`] of each that are not liked, without repeats, shuffled.
async fn mix_for_you<F, Fut>(
    mut likes: Vec<String>,
    radio: F,
) -> Result<Vec<reader::Track>, ApiError>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<Vec<reader::Track>, ApiError>>,
{
    let liked: HashSet<String> = likes.iter().cloned().collect();
    likes.shuffle(&mut rand::rng());
    likes.truncate(FOR_YOU_SEEDS);
    let radios = futures_util::future::join_all(likes.iter().cloned().map(radio)).await;
    let mut seen = HashSet::new();
    let mut tracks = Vec::new();
    let mut failure = None;
    let mut answered = false;
    for (seed, outcome) in likes.iter().zip(radios) {
        match outcome {
            Ok(songs) => {
                answered = true;
                let top = songs
                    .into_iter()
                    .filter(|track| !liked.contains(track.id.key().as_ref()))
                    .take(FOR_YOU_PER_RADIO);
                tracks.extend(top.filter(|track| seen.insert(track.id.key().into_owned())));
            }
            Err(error) => {
                tracing::warn!(%error, seed, "a For you radio failed");
                failure.get_or_insert(error);
            }
        }
    }
    if let (false, Some(error)) = (answered, failure) {
        return Err(error);
    }
    tracks.shuffle(&mut rand::rng());
    Ok(tracks)
}

/// The library's way to the catalog, so tests can build a queue from a catalog id offline.
#[async_trait::async_trait]
pub trait CatalogQueue: Send + Sync {
    async fn album_tracks(&self, id: &str) -> Result<Vec<reader::Track>, ApiError>;
    async fn playlist_tracks(&self, id: &str) -> Result<Vec<reader::Track>, ApiError>;
    async fn track(&self, key: &str) -> Result<Option<reader::Track>, ApiError>;
    async fn track_radio(&self, key: &str) -> Result<RadioPage, ApiError>;
    async fn playlist_radio(&self, id: &str) -> Result<RadioPage, ApiError>;
    async fn album_radio(&self, id: &str) -> Result<RadioPage, ApiError>;
    async fn artist_radio(&self, artist: &str) -> Result<RadioPage, ApiError>;
    async fn mix_radio(&self, keys: &[String]) -> Result<RadioPage, ApiError>;
    async fn sonic_path(&self, from_key: &str, to_key: &str) -> Result<RadioPage, ApiError>;
    async fn more_radio(&self, cursor: &str) -> Result<RadioPage, ApiError>;
}

#[async_trait::async_trait]
impl CatalogQueue for CatalogService {
    async fn album_tracks(&self, id: &str) -> Result<Vec<reader::Track>, ApiError> {
        CatalogService::album_tracks(self, id).await
    }

    async fn playlist_tracks(&self, id: &str) -> Result<Vec<reader::Track>, ApiError> {
        CatalogService::playlist_tracks(self, id).await
    }

    async fn track(&self, key: &str) -> Result<Option<reader::Track>, ApiError> {
        CatalogService::track(self, key).await
    }

    async fn track_radio(&self, key: &str) -> Result<RadioPage, ApiError> {
        CatalogService::track_radio(self, key).await
    }

    async fn playlist_radio(&self, id: &str) -> Result<RadioPage, ApiError> {
        CatalogService::playlist_radio(self, id).await
    }

    async fn album_radio(&self, id: &str) -> Result<RadioPage, ApiError> {
        CatalogService::album_radio(self, id).await
    }

    async fn artist_radio(&self, artist: &str) -> Result<RadioPage, ApiError> {
        CatalogService::artist_radio(self, artist).await
    }

    async fn mix_radio(&self, keys: &[String]) -> Result<RadioPage, ApiError> {
        CatalogService::mix_radio(self, keys).await
    }

    async fn sonic_path(&self, from_key: &str, to_key: &str) -> Result<RadioPage, ApiError> {
        CatalogService::sonic_path(self, from_key, to_key).await
    }

    async fn more_radio(&self, cursor: &str) -> Result<RadioPage, ApiError> {
        CatalogService::more_radio(self, cursor).await
    }
}

fn layout(layout: server::ytmusic::discover::ShelfLayout) -> ShelfLayout {
    use server::ytmusic::discover::ShelfLayout as Source;
    match layout {
        Source::Carousel => ShelfLayout::Carousel,
        Source::Grid => ShelfLayout::Grid,
        Source::List => ShelfLayout::List,
        Source::TrackGrid => ShelfLayout::TrackGrid,
        Source::Hero => ShelfLayout::Hero,
    }
}

fn rating(rating: server::ytmusic::discover::Rating) -> api::Rating {
    use server::ytmusic::discover::Rating;
    match rating {
        Rating::Indifferent => api::Rating::None,
        Rating::Like => api::Rating::Like,
        Rating::Dislike => api::Rating::Dislike,
    }
}

fn privacy(privacy: server::ytmusic::discover::Privacy) -> api::PlaylistPrivacy {
    use server::ytmusic::discover::Privacy;
    match privacy {
        Privacy::Private => api::PlaylistPrivacy::Private,
        Privacy::Unlisted => api::PlaylistPrivacy::Unlisted,
        Privacy::Public => api::PlaylistPrivacy::Public,
    }
}

fn actions(actions: ItemActions) -> CatalogActions {
    CatalogActions {
        rate_ref: actions.rate_ref,
        rating: actions.rating.map(rating),
        save_ref: actions.save_ref,
        saved: actions.saved,
        follow_ref: actions.follow_ref,
        followed: actions.followed,
        history_token: actions.history_token,
    }
}

fn link_kind(kind: LinkKind) -> CatalogItemKind {
    match kind {
        LinkKind::Album => CatalogItemKind::Album,
        LinkKind::Artist => CatalogItemKind::Artist,
        LinkKind::Playlist => CatalogItemKind::Playlist,
        LinkKind::Page => CatalogItemKind::Page,
    }
}

/// Lift the seed out of a mix, if the source put it there. Removing rather
/// than copying is what keeps it from appearing twice once it is pinned.
fn take_seed(tracks: &mut Vec<reader::Track>, key: &str) -> Option<reader::Track> {
    let index = tracks.iter().position(|track| track.id.key() == key)?;
    Some(tracks.remove(index))
}

/// How many of `page`'s leading rows repeat the end of `walked`, as pages do
/// at their seams. A song the playlist holds twice anywhere else is kept.
fn seam_overlap(walked: &[reader::Track], page: &[reader::Track]) -> usize {
    let same = |a: &reader::Track, b: &reader::Track| {
        a.id == b.id && a.playlist_item_id == b.playlist_item_id
    };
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

#[cfg(test)]
mod tests;
