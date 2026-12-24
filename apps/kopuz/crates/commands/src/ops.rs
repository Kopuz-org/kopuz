//! What the registry's `run` bodies do, over `store`'s verbs and models.

use api::{QueueContext, SourceCapabilities, TrackInfo};
use gpui_kit::{App, SharedString, Window};
use link::Link;
use store::{
    Chrome, DownloadsModel, FavoritesModel, Navigator, Notices, PlayerModel, PlaylistsModel,
    QueueModel, Route, SidePanel, SourcesModel, Target, actions,
};

/// How far one seek step moves, and how much one volume step is worth.
pub const SEEK_STEP_MS: u64 = 5_000;
pub const VOLUME_STEP: f32 = 0.05;

pub fn caps(cx: &App) -> SourceCapabilities {
    SourcesModel::global(cx).read(cx).capabilities()
}

/// The track keys a target stands for; a queue row is one track like any other.
pub fn track_keys(target: &Target) -> Vec<String> {
    match target {
        Target::Tracks { keys, .. } => keys.iter().map(|key| key.to_string()).collect(),
        Target::QueueItems(rows) => rows.iter().map(|(_, key)| key.to_string()).collect(),
        _ => Vec::new(),
    }
}

pub fn first_key(target: &Target) -> Option<String> {
    track_keys(target).into_iter().next()
}

pub fn album_id(target: &Target) -> Option<String> {
    match target {
        Target::Album { id, .. } => Some(id.to_string()),
        _ => None,
    }
}

pub fn playlist_id(target: &Target) -> Option<String> {
    match target {
        Target::Playlist { id, .. } => Some(id.to_string()),
        _ => None,
    }
}

pub fn folder_id(target: &Target) -> Option<String> {
    match target {
        Target::Folder { id, .. } => Some(id.to_string()),
        _ => None,
    }
}

/// The queue row a target stands for, when it is only the one.
pub fn queue_index(target: &Target) -> Option<u32> {
    match target {
        Target::QueueItems(rows) => match rows.as_slice() {
            [(index, _)] => Some(*index),
            _ => None,
        },
        _ => None,
    }
}

pub fn all_favorite(keys: &[String], cx: &App) -> bool {
    let favorites = FavoritesModel::global(cx).read(cx);
    !keys.is_empty() && keys.iter().all(|key| favorites.is_favorite(key))
}

pub fn all_stored(keys: &[String], cx: &App) -> bool {
    DownloadsModel::global(cx).read(cx).offline(keys).stored
}

pub fn toggle_favorite(target: &Target, cx: &mut App) {
    let keys = track_keys(target);
    let favorite = !all_favorite(&keys, cx);
    store::actions::set_favorites(keys, favorite, cx);
}

pub fn rate(target: &Target, stars: u8, cx: &mut App) {
    actions::set_star_rating(track_keys(target), stars, cx);
}

pub fn toggle_download(target: &Target, cx: &mut App) {
    let keys = track_keys(target);
    let stored = all_stored(&keys, cx);
    DownloadsModel::global(cx).update(cx, |downloads, cx| downloads.set_offline(keys, !stored, cx));
}

/// Album order: by disc, then by track number.
fn in_album_order(tracks: &mut [TrackInfo]) {
    tracks.sort_by(|left, right| {
        left.disc_number
            .unwrap_or(1)
            .cmp(&right.disc_number.unwrap_or(1))
            .then_with(|| {
                left.track_number
                    .unwrap_or(0)
                    .cmp(&right.track_number.unwrap_or(0))
            })
    });
}

fn keys_of(tracks: &[TrackInfo]) -> Vec<String> {
    tracks
        .iter()
        .filter(|track| !track.key.is_empty())
        .map(|track| track.key.clone())
        .collect()
}

/// Read an album's tracks in play order, then hand their keys to `then`.
pub fn with_album_keys(
    id: String,
    cx: &mut App,
    then: impl FnOnce(Vec<String>, &mut App) + 'static,
) {
    let call =
        Link::global(cx).call(move |api| async move { api.album_tracks(id, store::all()).await });
    cx.spawn(async move |cx| match call.await {
        Ok(page) => {
            let mut tracks = page.items;
            in_album_order(&mut tracks);
            let keys = keys_of(&tracks);
            cx.update(|cx| then(keys, cx));
        }
        Err(error) => {
            cx.update(|cx| Notices::failed(&error, cx));
        }
    })
    .detach();
}

pub fn with_artist_keys(
    artist: String,
    cx: &mut App,
    then: impl FnOnce(Vec<String>, &mut App) + 'static,
) {
    let call = Link::global(cx)
        .call(move |api| async move { api.artist_tracks(artist, store::all()).await });
    cx.spawn(async move |cx| match call.await {
        Ok(page) => {
            let keys = keys_of(&page.items);
            cx.update(|cx| then(keys, cx));
        }
        Err(error) => {
            cx.update(|cx| Notices::failed(&error, cx));
        }
    })
    .detach();
}

/// Look one track up and hand it over; the menu knows a key, not an artist or an album.
fn with_track(key: String, cx: &mut App, then: impl FnOnce(TrackInfo, &mut App) + 'static) {
    let call = Link::global(cx).call(move |api| async move { api.tracks_by_keys(vec![key]).await });
    cx.spawn(async move |cx| match call.await {
        Ok(tracks) => {
            if let Some(track) = tracks.into_iter().next() {
                cx.update(|cx| then(track, cx));
            }
        }
        Err(error) => {
            cx.update(|cx| Notices::failed(&error, cx));
        }
    })
    .detach();
}

pub fn go_to_artist(target: &Target, cx: &mut App) {
    let Some(key) = first_key(target) else { return };
    with_track(key, cx, |track, cx| {
        if let Some(route) = Route::artist_of(&track) {
            Navigator::navigate(route, cx);
        }
    });
}

pub fn go_to_album(target: &Target, cx: &mut App) {
    let Some(key) = first_key(target) else { return };
    with_track(key, cx, |track, cx| {
        if track.album_id.is_empty() {
            return;
        }
        Navigator::navigate(Route::Album(track.album_id.into()), cx);
    });
}

pub fn playlist_keys(id: &str, cx: &App) -> Vec<String> {
    PlaylistsModel::global(cx)
        .read(cx)
        .playlist(id)
        .map(|playlist| playlist.track_keys.clone())
        .unwrap_or_default()
}

/// Whether a playlist currently sits inside a folder, so "remove from folder" is worth offering.
pub fn in_folder(id: &str, cx: &App) -> bool {
    PlaylistsModel::global(cx)
        .read(cx)
        .folders()
        .iter()
        .any(|folder| folder.playlist_ids.iter().any(|member| member == id))
}

pub fn play_album(target: &Target, cx: &mut App) {
    if let Some(id) = album_id(target) {
        actions::play_context(QueueContext::Album { id }, None, cx);
    }
}

pub fn play_artist(target: &Target, cx: &mut App) {
    if let Target::Artist { key, .. } = target {
        actions::play_context(
            QueueContext::Artist {
                artist: key.clone(),
            },
            None,
            cx,
        );
    }
}

pub fn play_playlist(target: &Target, cx: &mut App) {
    if let Some(id) = playlist_id(target) {
        actions::play_context(QueueContext::Playlist { id }, None, cx);
    }
}

pub fn delete_playlist(target: &Target, cx: &mut App) {
    let Some(id) = playlist_id(target) else {
        return;
    };
    let sent = id.clone();
    let call = Link::global(cx).call(move |api| async move { api.delete_playlist(sent).await });
    leave_once_gone(
        call,
        move |route| matches!(route, Route::Playlist(at) if *at == id),
        cx,
    );
}

pub fn delete_folder(target: &Target, cx: &mut App) {
    let Some(id) = folder_id(target) else { return };
    let sent = id.clone();
    let call =
        Link::global(cx).call(move |api| async move { api.delete_playlist_folder(sent).await });
    leave_once_gone(
        call,
        move |route| matches!(route, Route::PlaylistFolder(at) if *at == id),
        cx,
    );
}

/// Once the delete lands, step back off the page that showed what is gone.
fn leave_once_gone(call: link::Call<()>, showing: impl Fn(&Route) -> bool + 'static, cx: &mut App) {
    cx.spawn(async move |cx| {
        let result = call.await;
        cx.update(|cx| match result {
            Ok(()) => {
                if showing(Navigator::global(cx).read(cx).current()) {
                    Navigator::back_or(Route::Library, cx);
                }
            }
            Err(error) => store::Notices::failed(&error, cx),
        });
    })
    .detach();
}

pub fn rename_playlist(target: &Target, window: &mut Window, cx: &mut App) {
    let Some(id) = playlist_id(target) else {
        return;
    };
    components::dialogs::open_rename(
        components::format::t("rename_playlist"),
        target.label(),
        move |name, cx| {
            let id = id.clone();
            actions::run(
                cx,
                move |api| async move { api.rename_playlist(id, name).await },
            );
        },
        window,
        cx,
    );
}

pub fn rename_folder(target: &Target, window: &mut Window, cx: &mut App) {
    let Some(id) = folder_id(target) else { return };
    components::dialogs::NamePrompt::rename(
        components::format::t("rename_folder"),
        target.label(),
        move |name, cx| {
            let id = id.clone();
            actions::run(cx, move |api| async move {
                api.rename_playlist_folder(id, name).await
            });
        },
    )
    .required(components::format::t("folder_name_required"))
    .open(window, cx);
}

pub fn remove_from_folder(target: &Target, cx: &mut App) {
    let Some(id) = playlist_id(target) else {
        return;
    };
    actions::run(
        cx,
        move |api| async move { api.move_playlist(id, None).await },
    );
}

/// `delete_from_disk` erases files; without it only the cached rows go and a re-sync restores them.
pub fn delete_album(target: &Target, cx: &mut App) {
    let Some(id) = album_id(target) else { return };
    let from_disk = caps(cx).delete_from_disk;
    actions::run(cx, move |api| async move {
        api.delete_album(id, from_disk).await
    });
}

pub fn delete_tracks(target: &Target, cx: &mut App) {
    let Some(scope) = target.row() else {
        tracing::warn!("nothing to delete: the menu did not come from a track row");
        return;
    };
    scope.delete(track_keys(target), cx);
}

pub fn queue_jump(target: &Target, cx: &mut App) {
    let Some(index) = queue_index(target) else {
        return;
    };
    QueueModel::global(cx).update(cx, |queue, cx| queue.jump(index, cx));
}

pub fn queue_move(target: &Target, step: i64, cx: &mut App) {
    let Some(index) = queue_index(target) else {
        return;
    };
    let to = index as i64 + step;
    let count = QueueModel::global(cx).read(cx).len() as i64;
    if to < 0 || to >= count {
        return;
    }
    QueueModel::global(cx).update(cx, |queue, cx| queue.move_item(index, to as u32, cx));
}

pub fn queue_remove(target: &Target, cx: &mut App) {
    if let Target::QueueItems(rows) = target {
        let rows: Vec<u32> = rows.iter().map(|(index, _)| *index).collect();
        actions::queue_remove_rows(&rows, cx);
    }
}

pub fn seek(step_ms: i64, cx: &mut App) {
    PlayerModel::global(cx).update(cx, |player, cx| {
        let position = player.position_ms() as i64 + step_ms;
        let capped = player
            .duration_ms()
            .map_or(position, |duration| position.min(duration as i64));
        player.seek(capped.max(0) as u64, cx);
    });
}

pub fn nudge_volume(step: f32, cx: &mut App) {
    PlayerModel::global(cx).update(cx, |player, cx| player.nudge_volume(step, cx));
}

pub fn toggle_panel(panel: SidePanel, cx: &mut App) {
    Chrome::global(cx).update(cx, |chrome, cx| chrome.toggle_panel(panel, cx));
}

pub fn toggle_fullscreen(cx: &mut App) {
    Chrome::global(cx).update(cx, |chrome, cx| {
        let open = chrome.is_fullscreen();
        chrome.set_fullscreen(!open, cx);
    });
}

/// The source a `Target::Source` stands for, as the sources model holds it now.
pub fn source(target: &Target, cx: &App) -> Option<api::SourceInfo> {
    let Target::Source { id, .. } = target else {
        return None;
    };
    SourcesModel::global(cx)
        .read(cx)
        .sources()
        .iter()
        .find(|source| source.id == id.as_ref())
        .cloned()
}

pub fn switch_source(target: &Target, window: &mut Window, cx: &mut App) {
    let Target::Source { id, .. } = target else {
        return;
    };
    let id = id.to_string();
    SourcesModel::global(cx).update(cx, |sources, cx| sources.switch(id, window, cx));
}

/// Put the sidebar's playlists back in the daemon's order, with an undo.
pub fn reset_panel_order(cx: &mut App) {
    let previous = store::layout(cx).panel.pinned.clone();
    store::LayoutModel::edit(cx, |layout| layout.panel.pinned.clear());
    Notices::undo(
        components::format::t("panel_order_reset"),
        move |cx| {
            let restore = previous.clone();
            store::LayoutModel::edit(cx, move |layout| layout.panel.pinned = restore.clone());
        },
        cx,
    );
}

/// What a destructive command's confirm says will happen, in place of just naming its target.
pub fn consequence(id: &str, target: &Target, cx: &App) -> Option<SharedString> {
    let name = target.label();
    let from_disk = caps(cx).delete_from_disk;
    match id {
        "track.delete" => Some(components::dialogs::delete_tracks_body(
            &name,
            track_keys(target).len(),
            from_disk,
        )),
        "album.delete" => Some(components::format::t_with(
            match from_disk {
                true => "album_delete_disk_body",
                false => "album_delete_cache_body",
            },
            &[("name", name.to_string().into())],
        )),
        "playlist.delete" => Some(components::format::t_with(
            "playlist_delete_local_body",
            &[("name", name.to_string().into())],
        )),
        "folder.delete" => Some(components::format::t_with(
            "folder_delete_body",
            &[("name", name.to_string().into())],
        )),
        _ => None,
    }
}

pub fn toggle_mini_player(cx: &mut App) {
    store::toggle_mini_player(cx);
}
