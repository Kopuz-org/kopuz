#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{
    HelperAppEvent, SystemEvent, init, park_main_loop_until, refresh_now_playing,
    register_helper_app, set_background_handler, set_playing, set_tokio_waker, update_now_playing,
    wake_run_loop,
};

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::{
    RepeatMode, SystemEvent, poll_event, set_identity, update_modes, update_now_playing,
    update_position, update_volume, wait_event,
};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use windows::{SystemEvent, attach_window, init, poll_event, update_now_playing, wait_event};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod android_auto;

#[cfg(target_os = "android")]
pub use android::{
    RepeatMode, SystemEvent, await_media_permission, capture_event_loop, get_android_music_dir,
    get_files_dir, has_media_permission, init, login_close, login_cookies, login_is_open,
    login_open, move_task_to_back, pick_folder, request_permissions, set_background_handler,
    set_keepalive, set_tokio_waker, spotify_installed, spotify_open, spotify_wake_quietly,
    stop_session, take_back_pressed, update_modes, update_now_playing, wait_back_pressed,
    wake_run_loop,
};
#[cfg(target_os = "android")]
pub use android_auto::{BrowseItem, CarRequest, set_car_handler};

#[cfg(not(target_os = "android"))]
pub fn request_permissions() {}

#[cfg(not(target_os = "android"))]
pub fn get_android_music_dir() -> Option<String> {
    None
}

use std::sync::OnceLock;
use tokio::sync::Notify;

fn back_notify() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}

/// Wake the Android back-handling loop now. Sync, any thread.
pub fn back_wake() {
    back_notify().notify_one();
}
