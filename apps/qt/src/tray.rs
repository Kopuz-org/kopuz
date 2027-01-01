// QSystemTrayIcon has no title, and only X11 delivers its wheel events.
#[cfg(target_os = "macos")]
use std::cell::RefCell;

#[derive(Clone, serde::Deserialize)]
struct Menu {
    title: String,
    tooltip: String,
    entries: Vec<Entry>,
}

#[derive(Clone, serde::Deserialize)]
struct Entry {
    action: String,
    label: String,
    enabled: bool,
    checked: Option<bool>,
}

type Callback = Box<dyn Fn(String) + Send + Sync>;

#[cfg(target_os = "macos")]
use macos::Icon;

#[cfg(target_os = "macos")]
thread_local! {
    static TRAY: RefCell<Option<Icon>> = const { RefCell::new(None) };
}

#[cfg(target_os = "macos")]
pub fn update(json: &str, action: impl Fn(String) + Send + Sync + 'static) -> bool {
    TRAY.with_borrow_mut(|icon| {
        if json.is_empty() {
            *icon = None;
            return false;
        }
        let Ok(menu) = serde_json::from_str::<Menu>(json) else {
            tracing::warn!("invalid tray menu");
            return false;
        };
        if let Some(current) = icon
            && current.update(&menu)
        {
            return true;
        }
        *icon = Icon::new(menu, Box::new(action));
        icon.is_some()
    })
}

#[cfg(target_os = "linux")]
pub fn update(json: &str, action: impl Fn(String) + Send + Sync + 'static) -> bool {
    linux::enqueue(json, Box::new(action))
}

fn logo() -> Option<image::RgbaImage> {
    let image = image::load_from_memory(include_bytes!("../assets/logo.png")).ok()?;
    Some(image.thumbnail(64, 64).to_rgba8())
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{Callback, Menu};
    use tray_icon::menu::{
        CheckMenuItem, Menu as NativeMenu, MenuEvent, MenuItem, PredefinedMenuItem,
    };
    use tray_icon::{TrayIcon, TrayIconBuilder};

    pub(super) struct Icon(TrayIcon);

    fn build(menu: &Menu) -> Option<NativeMenu> {
        let native = NativeMenu::new();
        for entry in &menu.entries {
            if entry.action == "separator" {
                native.append(&PredefinedMenuItem::separator()).ok()?;
            } else if let Some(checked) = entry.checked {
                native
                    .append(&CheckMenuItem::with_id(
                        entry.action.clone(),
                        &entry.label,
                        entry.enabled,
                        checked,
                        None,
                    ))
                    .ok()?;
            } else {
                native
                    .append(&MenuItem::with_id(
                        entry.action.clone(),
                        &entry.label,
                        entry.enabled,
                        None,
                    ))
                    .ok()?;
            }
        }
        Some(native)
    }

    impl Icon {
        pub(super) fn new(menu: Menu, action: Callback) -> Option<Self> {
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| action(event.id.0)));
            let image = super::logo()?;
            let (w, h) = image.dimensions();
            let icon = tray_icon::Icon::from_rgba(image.into_raw(), w, h).ok()?;
            TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip(&menu.tooltip)
                .with_title(&menu.title)
                .with_menu(Box::new(build(&menu)?))
                .build()
                .map(Self)
                .map_err(|error| tracing::warn!(%error, "could not show menu bar item"))
                .ok()
        }

        pub(super) fn update(&self, menu: &Menu) -> bool {
            let Some(native) = build(menu) else {
                return false;
            };
            self.0.set_title(Some(&menu.title));
            self.0.set_menu(Some(Box::new(native)));
            self.0.set_tooltip(Some(&menu.tooltip)).is_ok()
        }
    }
}

#[cfg(any(target_os = "linux", test))]
mod linux {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{Callback, Menu};
    use ksni::{
        MenuItem, Tray,
        menu::{CheckmarkItem, StandardItem},
    };

    struct Item {
        menu: Menu,
        action: Callback,
        icon: Vec<ksni::Icon>,
        ready: Arc<AtomicBool>,
    }

    impl Item {
        fn new(menu: Menu, ready: Arc<AtomicBool>, action: Callback) -> Self {
            let icon = super::logo()
                .into_iter()
                .map(|image| {
                    let (width, height) = image.dimensions();
                    let mut data = image.into_raw();
                    for pixel in data.chunks_exact_mut(4) {
                        pixel.rotate_right(1);
                    }
                    ksni::Icon {
                        width: width as i32,
                        height: height as i32,
                        data,
                    }
                })
                .collect();
            Self {
                menu,
                action,
                icon,
                ready,
            }
        }
    }

    impl Tray for Item {
        fn id(&self) -> String {
            config::flavor::Flavor::current().name().into()
        }
        fn title(&self) -> String {
            if self.menu.title.is_empty() {
                config::flavor::Flavor::current().display_name().into()
            } else {
                self.menu.title.clone()
            }
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon.clone()
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: config::flavor::Flavor::current().display_name().into(),
                description: self.menu.tooltip.clone(),
                ..Default::default()
            }
        }
        fn activate(&mut self, _: i32, _: i32) {
            (self.action)("window".into());
        }
        fn secondary_activate(&mut self, _: i32, _: i32) {
            (self.action)("play".into());
        }
        fn scroll(&mut self, delta: i32, orientation: ksni::Orientation) {
            if delta != 0 && orientation == ksni::Orientation::Vertical {
                (self.action)(if delta < 0 { "louder" } else { "quieter" }.into());
            }
        }
        fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
            self.ready.store(false, Ordering::Release);
            (self.action)("lost".into());
            false
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            self.menu
                .entries
                .iter()
                .map(|entry| {
                    let id = entry.action.clone();
                    let label = entry.label.replace('_', "__");
                    let enabled = entry.enabled;
                    let activate = Box::new(move |item: &mut Self| (item.action)(id.clone()));
                    if entry.action == "separator" {
                        MenuItem::Separator
                    } else if let Some(checked) = entry.checked {
                        CheckmarkItem {
                            label,
                            checked,
                            enabled,
                            activate,
                            ..Default::default()
                        }
                        .into()
                    } else {
                        StandardItem {
                            label,
                            enabled,
                            activate,
                            ..Default::default()
                        }
                        .into()
                    }
                })
                .collect()
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) struct Icon(ksni::blocking::Handle<Item>);

    #[cfg(target_os = "linux")]
    struct Worker {
        pending: std::sync::Mutex<Option<(Option<Menu>, Callback)>>,
        wake: std::sync::Condvar,
        ready: Arc<AtomicBool>,
    }

    #[cfg(target_os = "linux")]
    static WORKER: std::sync::Mutex<Option<Arc<Worker>>> = std::sync::Mutex::new(None);

    #[cfg(target_os = "linux")]
    fn worker() -> Option<Arc<Worker>> {
        let mut slot = WORKER.lock().ok()?;
        if let Some(existing) = slot.as_ref() {
            return Some(existing.clone());
        }
        let worker = Arc::new(Worker {
            pending: std::sync::Mutex::new(None),
            wake: std::sync::Condvar::new(),
            ready: Arc::new(AtomicBool::new(false)),
        });
        let bg = worker.clone();
        match std::thread::Builder::new()
            .name("kopuz-tray".into())
            .spawn(move || run_worker(bg))
        {
            Ok(_) => {
                *slot = Some(worker.clone());
                Some(worker)
            }
            Err(error) => {
                tracing::warn!(%error, "could not start tray worker thread");
                None
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn enqueue(json: &str, action: Callback) -> bool {
        let menu = if json.is_empty() {
            None
        } else {
            match serde_json::from_str::<Menu>(json) {
                Ok(menu) => Some(menu),
                Err(_) => {
                    tracing::warn!("invalid tray menu");
                    return false;
                }
            }
        };
        let Some(worker) = worker() else {
            return false;
        };
        let clearing = menu.is_none();
        if clearing {
            worker.ready.store(false, Ordering::Release);
        }
        if let Ok(mut pending) = worker.pending.lock() {
            *pending = Some((menu, action));
            worker.wake.notify_one();
        }
        !clearing && worker.ready.load(Ordering::Acquire)
    }

    #[cfg(target_os = "linux")]
    fn run_worker(worker: Arc<Worker>) {
        let mut icon: Option<Icon> = None;
        loop {
            let task = {
                let Ok(mut pending) = worker.pending.lock() else {
                    return;
                };
                while pending.is_none() {
                    pending = match worker.wake.wait(pending) {
                        Ok(guard) => guard,
                        Err(_) => return,
                    };
                }
                pending.take()
            };
            let Some((menu, action)) = task else {
                continue;
            };
            let Some(menu) = menu else {
                icon = None;
                worker.ready.store(false, Ordering::Release);
                continue;
            };
            if let Some(current) = &icon
                && current.update(&menu)
            {
                if !worker.ready.swap(true, Ordering::AcqRel) {
                    action("ready".into());
                }
                continue;
            }
            let notify = Arc::new(action);
            let cb_ref = notify.clone();
            icon = Icon::new(
                menu,
                worker.ready.clone(),
                Box::new(move |event| cb_ref(event)),
            );
            let is_ready = icon.is_some();
            worker.ready.store(is_ready, Ordering::Release);
            notify((if is_ready { "ready" } else { "lost" }).into());
        }
    }

    #[cfg(target_os = "linux")]
    impl Icon {
        pub(super) fn new(menu: Menu, ready: Arc<AtomicBool>, action: Callback) -> Option<Self> {
            use ksni::blocking::TrayMethods as _;
            Item::new(menu, ready, action)
                .disable_dbus_name(std::path::Path::new("/.flatpak-info").exists())
                .spawn()
                .map(Self)
                .map_err(|error| tracing::warn!(%error, "no status notifier host"))
                .ok()
        }

        pub(super) fn update(&self, menu: &Menu) -> bool {
            self.0.update(|item| item.menu = menu.clone()).is_some()
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for Icon {
        fn drop(&mut self) {
            drop(self.0.shutdown());
        }
    }

    #[test]
    fn notifier_routes_clicks_and_vertical_wheel_only() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let ready = Arc::new(AtomicBool::new(true));
        let menu = serde_json::from_str(r#"{"title":"Verse","tooltip":"Verse\nTrack","entries":[{"action":"shuffle","label":"Shuffle","checked":true,"enabled":true}]}"#).unwrap();
        let mut item = Item::new(
            menu,
            ready,
            Box::new(move |action| sender.send(action).unwrap()),
        );
        assert_eq!(item.title(), "Verse");
        assert_eq!(item.tool_tip().description, "Verse\nTrack");
        assert!(!item.icon_pixmap().is_empty());
        assert_eq!(item.menu().len(), 1);
        item.activate(0, 0);
        item.secondary_activate(0, 0);
        item.scroll(120, ksni::Orientation::Horizontal);
        item.scroll(-120, ksni::Orientation::Vertical);
        item.scroll(1, ksni::Orientation::Vertical);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            ["window", "play", "louder", "quieter"]
        );
    }

    #[test]
    fn watcher_offline_clears_ready_and_emits_lost() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let ready = Arc::new(AtomicBool::new(true));
        let menu =
            serde_json::from_str(r#"{"title":"Verse","tooltip":"Verse","entries":[]}"#).unwrap();
        let item = Item::new(
            menu,
            ready.clone(),
            Box::new(move |action| sender.send(action).unwrap()),
        );
        assert!(!item.watcher_offline(ksni::OfflineReason::No));
        assert!(!ready.load(Ordering::Acquire));
        assert_eq!(receiver.try_iter().collect::<Vec<_>>(), ["lost"]);
    }
}
