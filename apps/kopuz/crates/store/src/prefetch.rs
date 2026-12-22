//! Lightweight hover prefetching for album, artist, and playlist routes so clicks open immediately.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::{App, Global, Task};
use link::Link;

use crate::{PlaylistsModel, Route, SourcesModel};

const DWELL: Duration = Duration::from_millis(180);
const TTL: Duration = Duration::from_secs(60);
const MAX_ENTRIES: usize = 96;

#[derive(Default)]
struct PrefetchState {
    warmed: HashMap<String, Instant>,
    armed: Option<(String, Task<()>)>,
}

impl Global for PrefetchState {}

fn route_key(source_id: &str, route: &Route) -> Option<String> {
    match route {
        Route::Album(id) => Some(format!("{source_id}:album:{id}")),
        Route::Artist(key) => Some(format!("{source_id}:artist:{key}")),
        Route::Playlist(id) => Some(format!("{source_id}:playlist:{id}")),
        _ => None,
    }
}

fn active_source_id(cx: &App) -> String {
    SourcesModel::global(cx)
        .read(cx)
        .active()
        .map(|source| source.id.clone())
        .unwrap_or_default()
}

/// Arm a debounced background prefetch when the pointer hovers over a navigable route link.
pub fn on_hover(route: &Route, cx: &mut App) {
    let source_id = active_source_id(cx);
    let Some(key) = route_key(&source_id, route) else {
        return;
    };
    let state = cx.default_global::<PrefetchState>();
    if state.warmed.get(&key).is_some_and(|at| at.elapsed() < TTL) {
        return;
    }
    if state.armed.as_ref().is_some_and(|(armed, _)| *armed == key) {
        return;
    }
    let route = route.clone();
    let key_clone = key.clone();
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(DWELL).await;
        let call = cx.update(|cx| {
            let state = cx.default_global::<PrefetchState>();
            if state.warmed.len() >= MAX_ENTRIES {
                state.warmed.retain(|_, at| at.elapsed() < TTL);
                while state.warmed.len() >= MAX_ENTRIES {
                    let Some(oldest) = state
                        .warmed
                        .iter()
                        .min_by_key(|(_, at)| *at)
                        .map(|(k, _)| k.clone())
                    else {
                        break;
                    };
                    state.warmed.remove(&oldest);
                }
            }
            state.warmed.insert(key_clone, Instant::now());
            let link = Link::global(cx);
            match route {
                Route::Album(id) => {
                    let id = id.to_string();
                    Some(link.call(move |api| async move {
                        let _ = api.album(id).await;
                        Ok::<(), api::ApiError>(())
                    }))
                }
                Route::Artist(artist_key) => {
                    let artist_key = artist_key.to_string();
                    Some(link.call(move |api| async move {
                        let _ = api.artist(artist_key).await;
                        Ok::<(), api::ApiError>(())
                    }))
                }
                Route::Playlist(id) => {
                    let keys = PlaylistsModel::global(cx)
                        .read(cx)
                        .playlist(&id)
                        .map(|playlist| playlist.track_keys.clone())
                        .unwrap_or_default();
                    (!keys.is_empty()).then(|| {
                        link.call(move |api| async move {
                            let _ = api.tracks_by_keys(keys).await;
                            Ok::<(), api::ApiError>(())
                        })
                    })
                }
                _ => None,
            }
        });
        if let Some(call) = call {
            let _ = call.await;
        }
    });
    cx.default_global::<PrefetchState>().armed = Some((key, task));
}

/// Cancel a pending hover dwell when the pointer leaves the link that armed it.
pub fn disarm(route: &Route, cx: &mut App) {
    if !cx.has_global::<PrefetchState>() {
        return;
    }
    let source_id = active_source_id(cx);
    let Some(key) = route_key(&source_id, route) else {
        return;
    };
    let state = cx.global_mut::<PrefetchState>();
    if state.armed.as_ref().is_some_and(|(armed, _)| *armed == key) {
        state.armed = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_key_covers_detail_routes() {
        assert_eq!(
            route_key("src-1", &Route::Album("alb-1".into())).as_deref(),
            Some("src-1:album:alb-1")
        );
        assert_eq!(
            route_key("src-1", &Route::Artist("art-2".into())).as_deref(),
            Some("src-1:artist:art-2")
        );
        assert_eq!(
            route_key("src-1", &Route::Playlist("pl-3".into())).as_deref(),
            Some("src-1:playlist:pl-3")
        );
        assert_eq!(route_key("src-1", &Route::Home), None);
    }
}
