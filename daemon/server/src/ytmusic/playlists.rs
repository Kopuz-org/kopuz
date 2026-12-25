//! Browse the user's saved playlists and read their entries via
//! `/browse?browseId=FEmusic_liked_playlists` and `/browse?browseId=VL<id>`.
//!
//! YT Music distinguishes:
//! - **Liked Music** (`VLLM`) — the auto-playlist of liked songs. Handled
//!   separately by [`super::mod`]'s `get_liked_songs`.
//! - **User playlists** — anything else under "Library → Playlists." The
//!   browseId for the list itself is `FEmusic_liked_playlists`; each entry's
//!   nav endpoint carries `browseId = VL<playlistId>` for its contents.

use reader::models::Track;
use serde_json::Value;

use super::discover::BrowsePage;
use super::innertube;
use super::search::walk_playlist_shelf;

#[derive(Debug, Clone)]
pub struct YtPlaylistSummary {
    pub id: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
}

const MAX_PLAYLIST_PAGES: usize = 100;

/// List the signed-in user's playlists (everything under
/// "Library → Playlists"). Returns just metadata — call
/// [`get_playlist_entries`] to fetch each one's tracks lazily.
#[tracing::instrument(name = "yt.list_playlists", skip(cookies))]
pub async fn list_playlists(cookies: &str) -> Result<Vec<YtPlaylistSummary>, String> {
    let resp: Value = innertube::browse("FEmusic_liked_playlists", cookies).await?;
    if has_sign_in_endpoint(&resp) || innertube::answered_signed_out(&resp) {
        return Err(innertube::SIGNED_OUT.to_string());
    }

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let (first, mut next) = parse_playlist_grid(&resp);
    for pl in first {
        if seen.insert(pl.id.clone()) {
            out.push(pl);
        }
    }

    let mut pages = 1usize;
    while let Some(token) = next.take() {
        if pages >= MAX_PLAYLIST_PAGES {
            break;
        }
        let resp = innertube::browse_continuation(&token, cookies).await?;
        if has_sign_in_endpoint(&resp) || innertube::answered_signed_out(&resp) {
            return Err(innertube::SIGNED_OUT.to_string());
        }
        let (more, next_token) = parse_playlist_grid_continuation(&resp);
        let before = out.len();
        for pl in more {
            if seen.insert(pl.id.clone()) {
                out.push(pl);
            }
        }
        if out.len() == before || next_token.as_deref() == Some(token.as_str()) {
            break;
        }
        pages += 1;
        next = next_token;
    }
    Ok(out)
}

fn parse_playlist_grid(resp: &Value) -> (Vec<YtPlaylistSummary>, Option<String>) {
    let section_list = resp
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
        .or_else(|| {
            resp.pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer")
        });
    let Some(section_list) = section_list else {
        return (Vec::new(), None);
    };
    let Some(grid) = section_list["contents"]
        .as_array()
        .and_then(|arr| arr.iter().find_map(|entry| entry.get("gridRenderer")))
    else {
        return (Vec::new(), None);
    };
    let (playlists, mut cont) = parse_playlist_items(grid["items"].as_array());
    if cont.is_none() {
        cont = grid_continuation_token(grid).or_else(|| grid_continuation_token(section_list));
    }
    (playlists, cont)
}

fn parse_playlist_grid_continuation(resp: &Value) -> (Vec<YtPlaylistSummary>, Option<String>) {
    if let Some(grid) = resp.pointer("/continuationContents/gridContinuation") {
        let (playlists, mut cont) = parse_playlist_items(grid["items"].as_array());
        if cont.is_none() {
            cont = grid_continuation_token(grid);
        }
        return (playlists, cont);
    }
    if let Some(actions) = resp
        .pointer("/onResponseReceivedActions")
        .and_then(|v| v.as_array())
    {
        let mut out = Vec::new();
        let mut cont = None;
        for action in actions {
            let items = action
                .pointer("/appendContinuationItemsAction/continuationItems")
                .or_else(|| action.pointer("/reloadContinuationItemsCommand/continuationItems"))
                .and_then(|v| v.as_array());
            let (page, page_cont) = parse_playlist_items(items);
            out.extend(page);
            if cont.is_none() {
                cont = page_cont;
            }
        }
        return (out, cont);
    }
    (Vec::new(), None)
}

fn parse_playlist_items(items: Option<&Vec<Value>>) -> (Vec<YtPlaylistSummary>, Option<String>) {
    let Some(items) = items else {
        return (Vec::new(), None);
    };
    let mut out = Vec::new();
    let mut cont = None;
    for item in items {
        if let Some(renderer) = item.get("continuationItemRenderer") {
            if cont.is_none() {
                cont = renderer
                    .pointer("/continuationEndpoint/continuationCommand/token")
                    .or_else(|| {
                        renderer.pointer("/button/buttonRenderer/command/continuationCommand/token")
                    })
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            continue;
        }
        let Some(row) = item.get("musicTwoRowItemRenderer") else {
            continue;
        };
        let Some(raw) = row
            .pointer("/navigationEndpoint/browseEndpoint/browseId")
            .and_then(|v| v.as_str())
        else {
            continue;
        };
        let id = raw.strip_prefix("VL").unwrap_or(raw).to_string();
        if id.is_empty() || raw == "FEmusic_offline_storage" {
            continue;
        }
        let title = row
            .pointer("/title/runs/0/text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let thumbnail_url = row
            .pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter()
                    .max_by_key(|t| t.get("width").and_then(|v| v.as_u64()).unwrap_or(0))
            })
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(|s| s.to_string());

        out.push(YtPlaylistSummary {
            id,
            title,
            thumbnail_url,
        });
    }
    (out, cont)
}

fn grid_continuation_token(container: &Value) -> Option<String> {
    container["continuations"]
        .as_array()?
        .iter()
        .find_map(|entry| {
            entry
                .as_object()?
                .values()
                .find_map(|data| data["continuation"].as_str())
        })
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Fetch every track inside a given playlist. `playlist_id` is the bare
/// playlist ID (without the `VL` prefix); we add it here. Follows
/// `nextContinuationData` until exhausted so playlists longer than the
/// first ~100-track page come through complete.
pub async fn get_playlist_entries(playlist_id: &str, cookies: &str) -> Result<Vec<Track>, String> {
    let mut out = Vec::new();
    stream_playlist_entries(playlist_id, cookies, |batch| out.extend(batch)).await?;
    Ok(out)
}

/// Same playlist walk as `get_playlist_entries`, but fires `on_batch`
/// the moment each page (initial + every continuation) returns instead
/// of buffering the entire playlist. Used by the discover play-on-hover
/// flow so audio can start streaming on the first ~100 rows without
/// waiting for the rest of a 1000-row playlist to paginate in.
#[tracing::instrument(name = "yt.playlist_entries", skip(cookies, on_batch), fields(playlist_id = %playlist_id))]
pub async fn stream_playlist_entries<F>(
    playlist_id: &str,
    cookies: &str,
    mut on_batch: F,
) -> Result<(), String>
where
    F: FnMut(Vec<Track>),
{
    let browse_id = if playlist_id.starts_with("VL") {
        playlist_id.to_string()
    } else {
        format!("VL{playlist_id}")
    };

    let auth = if cookies.is_empty() {
        None
    } else {
        Some(cookies)
    };
    let resp: Value = innertube::browse_maybe_auth(&browse_id, auth).await?;
    let (raw_first, mut next) = walk_playlist_shelf(&resp);
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let first: Vec<Track> = raw_first
        .into_iter()
        .filter(|t| keep_unique(t, &mut seen))
        .collect();
    if !first.is_empty() {
        on_batch(first);
    }
    let mut page = 1u32;
    while let Some(token) = next.take() {
        let resp = innertube::browse_continuation_maybe_auth(&token, auth).await?;
        let (more, next_token) = super::search::walk_playlist_continuation(&resp);
        let unique: Vec<Track> = more
            .into_iter()
            .filter(|t| keep_unique(t, &mut seen))
            .collect();

        if unique.is_empty() {
            break;
        }
        page += 1;
        tracing::debug!(
            page,
            new_tracks = unique.len(),
            total = seen.len(),
            "playlist continuation page"
        );
        on_batch(unique);
        next = next_token;
    }
    tracing::debug!(
        pages = page,
        total = seen.len(),
        "playlist pagination complete"
    );
    Ok(())
}

/// One page of a playlist walk: pass `continuation = None` for the first page
/// (an initial browse of `VL{playlist_id}`) and the returned token for each
/// subsequent page (`None` once exhausted). Stateless — cross-page dedup is the
/// caller's job — so it can back a `Send`-safe source method that a UI loop pulls
/// at its own pace (vs. `stream_playlist_entries`' non-`Send` callback).
/// The first page also answers with the playlist's header.
pub async fn playlist_page(
    playlist_id: &str,
    cookies: &str,
    continuation: Option<&str>,
) -> Result<PlaylistPage, String> {
    let auth = if cookies.is_empty() {
        None
    } else {
        Some(cookies)
    };
    let page = match continuation {
        None => {
            let browse_id = if playlist_id.starts_with("VL") {
                playlist_id.to_string()
            } else {
                format!("VL{playlist_id}")
            };
            let resp: Value = innertube::browse_maybe_auth(&browse_id, auth).await?;
            let (tracks, next) = walk_playlist_shelf(&resp);
            (tracks, next, super::browse::page_header(&resp))
        }
        Some(token) => {
            let resp = innertube::browse_continuation_maybe_auth(token, auth).await?;
            let (tracks, next) = super::search::walk_playlist_continuation(&resp);
            (tracks, next, None)
        }
    };
    Ok(page)
}

/// One page of a playlist: its tracks, the token for the next, and on the
/// first page its header.
pub type PlaylistPage = (Vec<Track>, Option<String>, Option<BrowsePage>);

/// Recursively look for a `signInEndpoint` object key in the response.
/// Cheaper and structurally correct vs. serialising the whole tree and
/// substring-searching the JSON.
fn has_sign_in_endpoint(v: &Value) -> bool {
    match v {
        Value::Object(map) => {
            map.contains_key("signInEndpoint") || map.values().any(has_sign_in_endpoint)
        }
        Value::Array(items) => items.iter().any(has_sign_in_endpoint),
        _ => false,
    }
}

fn keep_unique(t: &Track, seen: &mut std::collections::HashSet<String>) -> bool {
    let id = t.id.key().to_string();
    !id.is_empty() && seen.insert(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tile(browse_id: &str, title: &str) -> Value {
        json!({
            "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": title }] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": browse_id } }
            }
        })
    }

    #[test]
    fn parses_playlist_grid_and_continuation_tokens() {
        let page1 = json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "gridRenderer": {
                                            "items": [
                                                tile("VLPL1", "First"),
                                                tile("FEmusic_offline_storage", "Downloads"),
                                                {
                                                    "continuationItemRenderer": {
                                                        "continuationEndpoint": {
                                                            "continuationCommand": { "token": "TOK_PAGE_2" }
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let (list1, next1) = parse_playlist_grid(&page1);
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].id, "PL1");
        assert_eq!(next1.as_deref(), Some("TOK_PAGE_2"));

        let page2 = json!({
            "continuationContents": {
                "gridContinuation": {
                    "items": [tile("VLPL2", "Second")],
                    "continuations": [
                        { "nextContinuationData": { "continuation": "TOK_PAGE_3" } }
                    ]
                }
            }
        });
        let (list2, next2) = parse_playlist_grid_continuation(&page2);
        assert_eq!(list2.len(), 1);
        assert_eq!(list2[0].id, "PL2");
        assert_eq!(next2.as_deref(), Some("TOK_PAGE_3"));

        let page3 = json!({
            "onResponseReceivedActions": [{
                "appendContinuationItemsAction": {
                    "continuationItems": [tile("VLPL3", "Third")]
                }
            }]
        });
        let (list3, next3) = parse_playlist_grid_continuation(&page3);
        assert_eq!(list3.len(), 1);
        assert_eq!(list3[0].id, "PL3");
        assert_eq!(next3, None);
    }
}
