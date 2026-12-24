//! App-wide mirrors of daemon state, each a GPUI entity reachable through `Model::global(cx)`.

pub mod actions;
pub mod ambient;
mod artwork;
mod artwork_edit;
mod backdrop;
mod catalog_cache;
mod catalog_marks;
mod chrome;
mod config;
mod debounce;
pub mod deep_link;
mod downloads;
mod favorites;
mod file_dialog;
mod for_you;
mod freeze;
mod hub;
mod invalidation;
mod jobs;
pub mod layout;
mod nav;
mod notices;
mod opener;
pub mod paging;
pub mod palette;
mod picture;
mod player;
mod playing;
mod playlist_io;
mod playlists;
pub mod plugin_actions;
mod query;
mod queue;
mod settings_filter;
mod settings_section;
mod setup;
mod signin;
mod sleep;
mod sonic_path;
mod sources;
mod target;
mod updates;

use gpui_kit::{App, AppContext as _, Entity, Global};

pub use artwork::{
    Arrival, ArtworkBytes, ArtworkKey, Residents, artwork_source, artwork_source_at, decode_edge,
    prefetch_artwork,
};
pub use artwork_edit::{content_type_for, pick_and_upload, pick_image, remove_artwork};
pub use backdrop::{blurred_backdrop, is_gif_source, resolve_backdrop, stop_gif_backdrop};
pub use catalog_cache::{Cached, CatalogCache, Ticket};
pub use catalog_marks::CatalogMarks;
pub use chrome::{
    Chrome, SidePanel, register_mini_player, register_stage, toggle_mini_player, toggle_stage,
};
pub use config::{ConfigModel, lock_cause};
pub use debounce::Debounce;
pub use downloads::{BatchFinished, DownloadItem, DownloadsModel, ItemState, Offline};
pub use favorites::FavoritesModel;
pub use file_dialog::picked;
pub use for_you::{ForYouModel, ForYouState};
pub use freeze::Freeze;
pub use hub::HubModel;
pub use invalidation::{Invalidation, TablesChanged};
pub use jobs::{Finished, JobEvent, JobProgressed, JobsModel, kind_key, kind_label};
pub use layout::{Layout, LayoutModel};
pub use link::{Link, api};
pub use nav::{Navigator, Route};
pub use notices::{DAEMON_GONE, Notice, Notices, Record, Retracted, Undo};
pub use opener::{
    ADD_SOURCE_OFFER, BATCH_METADATA, COVER_LIGHTBOX, FOLDER_PICKER, NameIntent, Opener, RENAME,
    Rename, SHORTCUTS, TRACK_METADATA, URL_DOWNLOAD,
};
pub use paging::Pager;
pub use palette::Swatches;
pub use picture::{PictureError, Pictured, copy_picture, extension, file_name, save_picture};
pub use player::{PlayerModel, Playhead};
pub use playing::Playing;
pub use playlist_io::{
    export_m3u as export_playlist_m3u, import_file as import_playlist_file,
    import_link as import_playlist_link,
};
pub use playlists::PlaylistsModel;
pub use query::{FirstRead, Query};
pub use queue::{QueueModel, QueuePlace, QueueSummary, Removal};
pub use settings_filter::SettingsFilter;
pub use settings_section::{SettingsSection, ask_settings_section};
pub use setup::{Decision, SetupModel};
pub use signin::{
    SignInWait, browser as browser_sign_in, register_password_form, register_session_chooser,
    sign_in_again, sign_in_wait, start_sign_in,
};
pub use sleep::{SleepAfter, SleepTimer};
pub use sonic_path::SonicPathStart;
pub use sources::{NetworkNotice, SourceStatus, SourcesModel, SwitchStarted};
pub use target::{CatalogEntry, Kind, RowEdit, RowScope, Target, TrackActions};
pub use updates::UpdateModel;

/// `cx.notify()`, counted: a shared model's notify dirties every ancestor, so the profiler wants it.
pub(crate) fn notify<T: 'static>(cx: &mut gpui_kit::Context<T>) {
    profile::notifies::record();
    cx.notify();
}

/// How the app is meant to look, for a view that only reads it.
pub fn layout(cx: &App) -> &Layout {
    LayoutModel::global(cx).read(cx).get()
}

/// Whether the battery saver pauses idle animation now.
pub fn is_idle_throttled(window: &gpui_kit::Window, cx: &App) -> bool {
    layout(cx).interface.battery_saver
        && (!window.is_window_active() || !PlayerModel::global(cx).read(cx).is_playing())
}

/// Every row of a listing, the way the Dioxus frontend asks for "all".
pub fn all() -> api::Page {
    api::Page {
        offset: 0,
        limit: u32::MAX,
    }
}

/// The daemon's own sentence for a failed call; `ApiError`'s Display opens with a Rust enum variant.
pub fn human(error: &api::ApiError) -> gpui_kit::SharedString {
    match error.code {
        // The one failure the message cannot explain, because there is nobody to write it.
        api::ErrorCode::DaemonGone => gpui_kit::SharedString::from(i18n::t("daemon_unreachable")),
        _ => said(error.code, &error.message, error.reason),
    }
}

/// A failure the daemon reported inside a message, said the same way as [`human`].
pub fn human_body(error: &api::ErrorBody) -> gpui_kit::SharedString {
    said(error.code, &error.message, error.reason)
}

fn said(
    code: api::ErrorCode,
    message: &str,
    reason: Option<api::ErrorReason>,
) -> gpui_kit::SharedString {
    match reason {
        Some(reason) => gpui_kit::SharedString::from(i18n::t(reason.message_key())),
        None => gpui_kit::SharedString::from(i18n::t_with(
            code.message_key(),
            &[("detail", message.to_string().into())],
        )),
    }
}

struct Handle<T>(Entity<T>);

impl<T: 'static> Global for Handle<T> {}

fn handle<T: 'static>(cx: &App) -> Entity<T> {
    cx.global::<Handle<T>>().0.clone()
}

fn register<T: 'static>(cx: &mut App, build: impl FnOnce(&mut gpui_kit::Context<T>) -> T) {
    let entity = cx.new(build);
    cx.set_global(Handle(entity));
}

/// Create every model; call once after `link::init`, before opening a window.
pub fn init(cx: &mut App) {
    register(cx, LayoutModel::new);
    register(cx, Notices::new);
    register(cx, Invalidation::new);
    register(cx, ConfigModel::new);
    register(cx, HubModel::new);
    register(cx, SourcesModel::new);
    register(cx, PlayerModel::new);
    register(cx, Playhead::new);
    register(cx, SleepTimer::new);
    register(cx, QueueModel::new);
    register(cx, FavoritesModel::new);
    register(cx, PlaylistsModel::new);
    register(cx, CatalogMarks::new);
    register(cx, ForYouModel::new);
    register(cx, JobsModel::new);
    register(cx, DownloadsModel::new);
    register(cx, Navigator::new);
    register(cx, Chrome::new);
    register(cx, SettingsFilter::new);
    register(cx, SetupModel::new);
    register(cx, UpdateModel::new);
    register(cx, plugin_actions::PluginActions::new);
    register(cx, SonicPathStart::new);
}
