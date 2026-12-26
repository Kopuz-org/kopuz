//! Continue: the queue the last session was interrupted in, and the one button that picks it up.

use api::TrackInfo;
use components::ResumeCard;
use gpui_kit::{AnyElement, App, IntoElement as _};
use store::{PlayerModel, QueueModel};

/// The queue left behind, as the banner draws it.
#[derive(Clone)]
pub(crate) struct Resume {
    pub(crate) track: TrackInfo,
    left: usize,
    playing: bool,
    loading: bool,
}

impl Resume {
    /// Nothing when no queue was left behind.
    pub(crate) fn read(playing: bool, cx: &App) -> Option<Self> {
        let queue = QueueModel::global(cx).read(cx);
        let track = queue.current()?.clone();
        let left = queue
            .len()
            .saturating_sub(queue.position().unwrap_or(0) as usize + 1);
        let loading = PlayerModel::global(cx).read(cx).is_loading();
        Some(Self {
            track,
            left,
            playing,
            loading,
        })
    }
}

/// The banner the page opens with.
pub(crate) fn banner(resume: &Resume) -> AnyElement {
    ResumeCard::new("home-continue", &resume.track)
        .left(resume.left)
        .playing(resume.playing)
        .loading(resume.loading)
        .on_toggle(|_, cx| PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx)))
        .into_any_element()
}
