//! Windows taskbar: Previous, Play/Pause and Next buttons, and playback progress.

use gpui_kit::{App, Window};

#[cfg(any(target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GlyphShape {
    Previous,
    Play,
    Pause,
    Next,
}

/// Rasterize a 16×16 antialiased white media glyph into bottom-up BGRA pixels for a Win32 HICON.
#[cfg(any(target_os = "windows", test))]
fn rasterize_glyph(shape: GlyphShape) -> Vec<u32> {
    const SIZE: usize = 16;
    let mut pixels = vec![0u32; SIZE * SIZE];
    let inside = |x: f64, y: f64| -> bool {
        let triangle = |left: f64, right: f64, points_right: bool| -> bool {
            if x < left || x > right {
                return false;
            }
            let t = if points_right {
                (x - left) / (right - left)
            } else {
                (right - x) / (right - left)
            };
            let half = 6.0 * (1.0 - t);
            (y - 8.0).abs() <= half
        };
        match shape {
            GlyphShape::Play => triangle(4.0, 13.0, true),
            GlyphShape::Pause => {
                (2.0..=14.0).contains(&y) && ((3.5..=6.5).contains(&x) || (9.5..=12.5).contains(&x))
            }
            GlyphShape::Next => {
                triangle(2.5, 10.5, true)
                    || ((11.0..=13.0).contains(&x) && (2.0..=14.0).contains(&y))
            }
            GlyphShape::Previous => {
                triangle(5.5, 13.5, false)
                    || ((3.0..=5.0).contains(&x) && (2.0..=14.0).contains(&y))
            }
        }
    };
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut hits = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    if inside(
                        x as f64 + (sx as f64 + 0.5) / 4.0,
                        y as f64 + (sy as f64 + 0.5) / 4.0,
                    ) {
                        hits += 1;
                    }
                }
            }
            let alpha = hits * 255 / 16;
            pixels[(SIZE - 1 - y) * SIZE + x] =
                (alpha << 24) | (alpha << 16) | (alpha << 8) | alpha;
        }
    }
    pixels
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{GlyphShape, rasterize_glyph};
    use components::format::t;
    use futures::StreamExt as _;
    use futures::channel::mpsc;
    use gpui_kit::{App, Global, Subscription, Task, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};
    use store::{ConfigModel, PlayerModel, Playhead};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TBPF_NOPROGRESS,
        TBPF_NORMAL, TBPF_PAUSED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED,
        THBN_CLICKED, THUMBBUTTON, TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, HICON, ICONINFO, RegisterWindowMessageW, WM_COMMAND,
        WM_NCDESTROY,
    };
    use windows::core::w;

    const SUBCLASS_ID: usize = 0x4B4F;
    const BTN_PREVIOUS: u32 = 1;
    const BTN_TOGGLE: u32 = 2;
    const BTN_NEXT: u32 = 3;

    #[derive(Clone, Copy)]
    enum Click {
        Previous,
        Toggle,
        Next,
    }

    struct SubclassState {
        created_msg: u32,
        clicks: mpsc::UnboundedSender<Click>,
        recreate_tx: mpsc::UnboundedSender<()>,
    }

    static SUBCLASS_STATE: OnceLock<Mutex<Option<SubclassState>>> = OnceLock::new();

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid: usize,
        _ref_data: usize,
    ) -> LRESULT {
        if msg == WM_NCDESTROY {
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(wnd_proc), SUBCLASS_ID) };
            return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        }
        if let Some(lock) = SUBCLASS_STATE.get()
            && let Ok(guard) = lock.lock()
            && let Some(state) = guard.as_ref()
        {
            if msg == state.created_msg {
                let _ = state.recreate_tx.unbounded_send(());
            } else if msg == WM_COMMAND && ((wparam.0 >> 16) & 0xFFFF) as u32 == THBN_CLICKED {
                let cmd = (wparam.0 & 0xFFFF) as u32;
                let click = match cmd {
                    BTN_PREVIOUS => Some(Click::Previous),
                    BTN_TOGGLE => Some(Click::Toggle),
                    BTN_NEXT => Some(Click::Next),
                    _ => None,
                };
                if let Some(click) = click {
                    let _ = state.clicks.unbounded_send(click);
                    return LRESULT(0);
                }
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    fn make_icon(shape: GlyphShape) -> HICON {
        let pixels = rasterize_glyph(shape);
        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 16,
            biHeight: 16,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let bmi = BITMAPINFO {
            bmiHeader: header,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: CreateDIBSection allocates a 16×16 32bpp buffer; we copy exactly 16×16 u32s.
        unsafe {
            let color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .unwrap_or_default();
            if !color.is_invalid() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
            }
            let mask_bits = [0u8; 32];
            let mask = CreateBitmap(16, 16, 1, 1, Some(mask_bits.as_ptr().cast()));
            let info = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: color,
            };
            let icon = CreateIconIndirect(&info).unwrap_or_default();
            if !color.is_invalid() {
                let _ = DeleteObject(color.into());
            }
            if !mask.is_invalid() {
                let _ = DeleteObject(mask.into());
            }
            icon
        }
    }

    fn make_button(id: u32, icon: HICON, tip: &str, enabled: bool) -> THUMBBUTTON {
        let mut sz_tip = [0u16; 260];
        for (slot, unit) in sz_tip.iter_mut().zip(tip.encode_utf16().take(259)) {
            *slot = unit;
        }
        THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: id,
            iBitmap: 0,
            hIcon: icon,
            szTip: sz_tip,
            dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED },
        }
    }

    struct Taskbar {
        hwnd: HWND,
        list: Option<ITaskbarList3>,
        added: bool,
        playing: bool,
        enabled: bool,
        language: String,
        previous_icon: HICON,
        play_icon: HICON,
        pause_icon: HICON,
        next_icon: HICON,
        _subscriptions: Vec<Subscription>,
        _tasks: Vec<Task<()>>,
    }

    impl Global for Taskbar {}

    impl Taskbar {
        fn new(hwnd: HWND) -> Self {
            let mut this = Self {
                hwnd,
                list: None,
                added: false,
                playing: false,
                enabled: false,
                language: String::new(),
                previous_icon: make_icon(GlyphShape::Previous),
                play_icon: make_icon(GlyphShape::Play),
                pause_icon: make_icon(GlyphShape::Pause),
                next_icon: make_icon(GlyphShape::Next),
                _subscriptions: Vec::new(),
                _tasks: Vec::new(),
            };
            this.create();
            this
        }

        fn buttons(&self) -> [THUMBBUTTON; 3] {
            [
                make_button(
                    BTN_PREVIOUS,
                    self.previous_icon,
                    &t("previous_track"),
                    self.enabled,
                ),
                make_button(
                    BTN_TOGGLE,
                    if self.playing {
                        self.pause_icon
                    } else {
                        self.play_icon
                    },
                    &t(if self.playing { "pause" } else { "play" }),
                    self.enabled,
                ),
                make_button(BTN_NEXT, self.next_icon, &t("next_track"), self.enabled),
            ]
        }

        fn create(&mut self) {
            unsafe {
                if self.list.is_none() {
                    self.list = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok();
                }
                let Some(list) = &self.list else { return };
                let _ = list.HrInit();
                if self.added {
                    return;
                }
                let buttons = self.buttons();
                if list.ThumbBarAddButtons(self.hwnd, &buttons).is_ok() {
                    self.added = true;
                }
            }
        }

        fn update_buttons(&mut self, playing: bool, enabled: bool, language: String) {
            if self.playing == playing
                && self.enabled == enabled
                && self.language == language
                && self.added
            {
                return;
            }
            self.playing = playing;
            self.enabled = enabled;
            self.language = language;
            if !self.added {
                self.create();
                return;
            }
            if let Some(list) = &self.list {
                let buttons = self.buttons();
                unsafe {
                    let _ = list.ThumbBarUpdateButtons(self.hwnd, &buttons);
                }
            }
        }

        fn update_progress(&self, position_ms: u64, duration_ms: u64, playing: bool) {
            let Some(list) = &self.list else { return };
            unsafe {
                if duration_ms == 0 {
                    let _ = list.SetProgressState(self.hwnd, TBPF_NOPROGRESS);
                    return;
                }
                let state = if playing { TBPF_NORMAL } else { TBPF_PAUSED };
                let _ = list.SetProgressState(self.hwnd, state);
                let _ = list.SetProgressValue(self.hwnd, position_ms.min(duration_ms), duration_ms);
            }
        }
    }

    impl Drop for Taskbar {
        fn drop(&mut self) {
            unsafe {
                let _ = RemoveWindowSubclass(self.hwnd, Some(wnd_proc), SUBCLASS_ID);
                for icon in [
                    self.previous_icon,
                    self.play_icon,
                    self.pause_icon,
                    self.next_icon,
                ] {
                    if !icon.is_invalid() {
                        let _ = DestroyIcon(icon);
                    }
                }
            }
        }
    }

    pub(super) fn attach(window: &Window, cx: &mut App) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(win32.hwnd.get() as *mut c_void);
        let created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
        let (click_tx, mut click_rx) = mpsc::unbounded::<Click>();
        let (recreate_tx, mut recreate_rx) = mpsc::unbounded::<()>();

        let lock = SUBCLASS_STATE.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(SubclassState {
                created_msg,
                clicks: click_tx,
                recreate_tx,
            });
        }
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(wnd_proc), SUBCLASS_ID, 0);
        }

        let mut bar = Taskbar::new(hwnd);
        let player = PlayerModel::global(cx);
        let config = ConfigModel::global(cx);
        let playhead = Playhead::global(cx);
        bar._subscriptions
            .push(cx.observe(&player, |_, cx| sync_state(cx)));
        bar._subscriptions
            .push(cx.observe(&config, |_, cx| sync_state(cx)));
        bar._subscriptions
            .push(cx.observe(&playhead, |_, cx| sync_progress(cx)));

        let window_id = window.window_handle().window_id();
        // Held by the bar, so a window that replaced this one keeps its own when this one closes.
        bar._subscriptions
            .push(cx.on_window_closed(move |cx, closed_id| {
                if closed_id == window_id {
                    cx.remove_global::<Taskbar>();
                    if let Some(lock) = SUBCLASS_STATE.get()
                        && let Ok(mut guard) = lock.lock()
                    {
                        *guard = None;
                    }
                }
            }));

        let click_task = cx.spawn(async move |cx| {
            while let Some(click) = click_rx.next().await {
                cx.update(|cx| {
                    let player = PlayerModel::global(cx);
                    player.update(cx, |player, cx| match click {
                        Click::Previous => player.previous(cx),
                        Click::Toggle => player.toggle(cx),
                        Click::Next => player.next(cx),
                    });
                });
            }
        });
        let recreate_task = cx.spawn(async move |cx| {
            while recreate_rx.next().await.is_some() {
                cx.update(|cx| {
                    if cx.has_global::<Taskbar>() {
                        let bar = cx.global_mut::<Taskbar>();
                        let was_added = bar.added;
                        bar.added = false;
                        bar.create();
                        if !bar.added && was_added {
                            bar.added = true;
                        }
                    }
                    sync_state(cx);
                    sync_progress(cx);
                });
            }
        });
        bar._tasks.push(click_task);
        bar._tasks.push(recreate_task);
        cx.set_global(bar);
        sync_state(cx);
        sync_progress(cx);
    }

    fn sync_state(cx: &mut App) {
        let player = PlayerModel::global(cx).read(cx);
        let playing = player.is_playing();
        let enabled = player.track().is_some();
        let language = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .language
            .clone();
        if cx.has_global::<Taskbar>() {
            cx.global_mut::<Taskbar>()
                .update_buttons(playing, enabled, language);
        }
    }

    fn sync_progress(cx: &mut App) {
        let player = PlayerModel::global(cx).read(cx);
        let playing = player.is_playing();
        let duration_ms = player.track().and_then(|t| t.duration_ms).unwrap_or(0);
        let position_ms = player.position_ms();
        if let Some(bar) = cx.try_global::<Taskbar>() {
            bar.update_progress(position_ms, duration_ms, playing);
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use gpui_kit::{App, Window};

    pub(super) fn attach(_window: &Window, _cx: &mut App) {}
}

/// Give the main window its taskbar buttons and progress; a no-op off Windows.
pub fn attach(window: &Window, cx: &mut App) {
    platform::attach(window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_glyph_icons_render_non_empty_antialiased_pixels() {
        for shape in [
            GlyphShape::Previous,
            GlyphShape::Play,
            GlyphShape::Pause,
            GlyphShape::Next,
        ] {
            let pixels = rasterize_glyph(shape);
            assert_eq!(pixels.len(), 16 * 16);
            assert!(
                pixels.iter().any(|&p| (p >> 24) == 255),
                "{shape:?} should have solid foreground pixels"
            );
            assert!(
                pixels.contains(&0),
                "{shape:?} should have transparent background pixels"
            );
        }
    }
}
