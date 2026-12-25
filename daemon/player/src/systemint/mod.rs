#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{
    HelperAppEvent, SystemEvent, init, park_main_loop_until, register_helper_app,
    set_background_handler, set_playing, update_now_playing, wake_run_loop,
};

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::{
    RepeatMode, SystemEvent, notify_seeked, set_identity, update_modes, update_now_playing,
    update_position, update_volume, wait_event,
};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use windows::{SystemEvent, init, update_now_playing, wait_event};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod android_auto;

#[cfg(target_os = "android")]
pub use android::{
    RepeatMode, SystemEvent, get_android_music_dir, get_files_dir, init, login_close,
    login_cookies, login_is_open, login_open, pick_folder, set_background_handler,
    spotify_installed, spotify_open, spotify_wake_quietly, stop_session, update_modes,
    update_now_playing,
};
#[cfg(target_os = "android")]
pub use android_auto::{BrowseItem, CarRequest, set_car_handler};

#[cfg(not(target_os = "android"))]
pub fn get_android_music_dir() -> Option<String> {
    None
}
