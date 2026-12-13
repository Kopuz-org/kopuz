//! What the app's phone layout (`theme::mobile`) follows from the system: the safe-area insets, the
//! soft keyboard's height, the window's form factor (phone or tablet, which rotation and split
//! screen change), and the IME being closed with back.
//!
//! gpui-pre-mobile updates the platform window's insets from the activity's content rect on
//! `InitWindow` and `WindowResized`, after it has fired GPUI's resize callback, so a GPUI bounds
//! observer would read the old ones. The keyboard's height arrives from the host activity on its UI
//! thread. So the follower polls both, as `lifecycle.rs` polls the surface, and hands a change to
//! `theme::mobile::set_mobile`, which redraws the shell.
//!
//! Lock rule (see `lifecycle.rs`): `primary_window()` locks the platform state, so the window is
//! looked up once, from the `Application::run` callback. `safe_area_insets_logical` locks only the
//! window's own state, which nothing holds while tasks run, so the task may read it.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyWindowHandle, App, Pixels, px};
use gpui_mobile::android::jni;
use gpui_mobile::android::window::AndroidWindow;
use theme::mobile::{FormFactor, Host, Insets, Mobile};

use crate::material::{self, SystemConfig};

/// Short enough that the layout keeps pace with the keyboard sliding in.
const TICK: Duration = Duration::from_millis(50);

/// The platform window's safe-area insets, the keyboard's height and its form factor, in logical
/// pixels. Some phones shrink the content rect for the keyboard, which makes it the bottom inset
/// too; then the bottom is `resting`, the system bars' inset last seen with the keyboard down.
fn read(
    window: Option<&AndroidWindow>,
    resting: &mut Pixels,
    sys: SystemConfig,
    sys_insets: Option<Insets>,
) -> Mobile {
    let mut insets = window
        .map(|window| {
            let insets = window.safe_area_insets_logical();
            Insets {
                top: px(insets.top),
                bottom: px(insets.bottom),
                left: px(insets.left),
                right: px(insets.right),
            }
        })
        .unwrap_or_default();
    // Under true edge-to-edge, NativeActivity's contentRect fills the whole screen; merge Android's WindowInsets.
    if let Some(sys_insets) = sys_insets {
        insets.top = insets.top.max(sys_insets.top);
        insets.bottom = insets.bottom.max(sys_insets.bottom);
        insets.left = insets.left.max(sys_insets.left);
        insets.right = insets.right.max(sys_insets.right);
    }
    let keyboard = px(gpui_mobile::keyboard_height());
    if keyboard > px(0.) && insets.bottom + px(1.) >= keyboard {
        insets.bottom = *resting;
    } else if keyboard <= px(0.) {
        *resting = insets.bottom;
    }
    let form_factor = window
        .map(|window| {
            // gpui-pre-mobile's own Pixels, not GPUI's.
            let size = window.logical_size();
            FormFactor::of(px(size.width.0), px(size.height.0))
        })
        .unwrap_or_default();
    Mobile {
        insets,
        keyboard,
        form_factor,
        font_scale: sys.font_scale,
        system_reduce_motion: sys.reduce_motion,
    }
}

fn log(reason: &str, mobile: Mobile) {
    let insets = mobile.insets;
    log::info!(
        "KOPUZ insets {reason} top={:?} bottom={:?} left={:?} right={:?} keyboard={:?} {:?}",
        insets.top,
        insets.bottom,
        insets.left,
        insets.right,
        mobile.keyboard,
        mobile.form_factor
    );
}

/// The platform window, looked up while no platform lock is held.
pub struct Follower {
    window: Option<Arc<AndroidWindow>>,
}

impl Follower {
    /// Call from the `Application::run` callback, never from a task. gpui-pre-mobile opens its
    /// one window on `InitWindow`, before that callback, and keeps it across surface loss.
    pub fn new() -> Self {
        let window = jni::platform().and_then(|platform| platform.primary_window());
        if window.is_none() {
            log::error!("KOPUZ error insets: no platform window");
        }
        Self { window }
    }

    /// Install the phone layout as it is now, the Android Material You palette, and the host's
    /// services: before the main window opens, so its first frame is already Material 3 Expressive.
    pub fn install(&self, cx: &mut App) {
        let sys = material::read_system_config();
        let sys_insets = material::read_safe_insets();
        let palette = material::read_palette(sys.contrast);
        log::info!(
            "KOPUZ m3e initial font_scale={} contrast={} reduce_motion={} dynamic_palette={}",
            sys.font_scale,
            sys.contrast,
            sys.reduce_motion,
            palette.dark.is_some()
        );
        theme::set_android_palette(palette, cx);
        let mobile = read(self.window.as_deref(), &mut px(0.), sys, sys_insets);
        log("initial", mobile);
        theme::mobile::set_mobile(mobile, cx);
        theme::mobile::set_host(
            Host {
                minimize: Rc::new(|| {
                    if let Err(error) = jni::move_task_to_back() {
                        log::error!("KOPUZ error minimize: {error}");
                    }
                }),
                haptic: Rc::new(material::perform_haptic),
                system_bars: Rc::new(material::update_system_bars),
            },
            cx,
        );
    }

    /// Follow the system through rotations, surface changes, wallpaper/config changes and the keyboard, redrawing `handle`.
    /// Back closing the keyboard blurs the input, so its next tap opens the keyboard again.
    pub fn spawn(self, cx: &mut App, handle: AnyWindowHandle) {
        let window = self.window;
        let mut shown = cx.try_global::<Mobile>().copied().unwrap_or_default();
        let mut resting = shown.insets.bottom;
        let mut sys = material::read_system_config();
        let mut sys_insets = material::read_safe_insets();
        let (mut config_gen, mut insets_gen) = material::generations();
        let mut tick_count: u8 = 0;
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if gpui_mobile::android::take_ime_dismissed() {
                    let blurred = handle.update(cx, |_, window, cx| window.blur(cx));
                    if let Err(error) = blurred {
                        log::error!("KOPUZ error blur: {error}");
                    }
                }
                tick_count = tick_count.wrapping_add(1);
                if tick_count.is_multiple_of(4) {
                    let (next_config, next_insets) = material::generations();
                    if next_insets != insets_gen {
                        insets_gen = next_insets;
                        sys_insets = material::read_safe_insets();
                    }
                    if next_config != config_gen {
                        config_gen = next_config;
                        sys = material::read_system_config();
                        sys_insets = material::read_safe_insets();
                        let palette = material::read_palette(sys.contrast);
                        let updated = handle.update(cx, |_, window, cx| {
                            theme::set_android_palette(palette, cx);
                            theme::reset_system(cx);
                            window.refresh();
                        });
                        if let Err(error) = updated {
                            log::error!("KOPUZ error m3e config update: {error}");
                            return;
                        }
                    }
                }
                let now = read(window.as_deref(), &mut resting, sys, sys_insets);
                if now == shown {
                    continue;
                }
                shown = now;
                log("changed", now);
                let updated = handle.update(cx, |_, window, cx| {
                    theme::mobile::set_mobile(now, cx);
                    window.refresh();
                });
                if let Err(error) = updated {
                    log::error!("KOPUZ error insets update: {error}");
                    return;
                }
            }
        })
        .detach();
    }
}
