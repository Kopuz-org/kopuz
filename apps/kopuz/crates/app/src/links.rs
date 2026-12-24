//! Links and local files from the command line, the system or a later launch.

use std::path::PathBuf;
use std::time::Instant;

use components::dialogs::ConfirmKind;
use components::format::{t, t_with};
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use futures::channel::oneshot;
use gpui_kit::component::Root;
use gpui_kit::{App, AppContext as _, AsyncApp, Entity, Window, WindowHandle};
use store::deep_link::DeepLink;

use crate::{args, instance};

enum Action {
    Link(String),
    Files(Vec<String>),
}

/// Give `items` to the app whose window is open, from a launch that opens none.
pub fn hand_off(address: &link::Address, items: &[String]) {
    let sent = link::relay::path(address).is_some_and(|path| link::relay::send(&path, items));
    if !sent {
        tracing::warn!("could not hand items to the open window");
    }
}

/// Open `first` and then each batch as it arrives; window actions wait for `boot`.
pub fn follow(
    first: Vec<String>,
    batches: UnboundedReceiver<Vec<String>>,
    boot: oneshot::Receiver<()>,
    cx: &mut App,
) {
    // Apart from the listen links, so one of those never waits behind a page that is waiting for the window.
    let (actions, mut held) = futures::channel::mpsc::unbounded();
    cx.spawn(async move |cx| {
        let initial = (!first.is_empty()).then_some(first);
        let mut incoming = futures::stream::iter(initial).chain(batches);
        while let Some(batch) = incoming.next().await {
            let mut files = Vec::new();
            for item in batch {
                if store::deep_link::is_listen(&item) {
                    cx.update(|cx| instance::open(item, cx));
                } else if let Some(path) = args::file_url_path(&item) {
                    files.push(path);
                } else {
                    let _ = actions.unbounded_send(Action::Link(item));
                }
            }
            if !files.is_empty() {
                let _ = actions.unbounded_send(Action::Files(files));
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let _ = boot.await;
        while let Some(action) = held.next().await {
            // A play or queue link sent before the daemon attaches is refused, not held.
            until(link::Link::connection, |held| held.is_connected(), cx).await;
            if matches!(&action, Action::Link(link) if names_theme(link)) {
                // The settings name the themes someone made.
                until(store::ConfigModel::global, |held| held.is_loaded(), cx).await;
            }
            cx.update(|cx| match action {
                Action::Link(link) => open(&link, cx),
                Action::Files(files) => open_files(files, cx),
            });
        }
    })
    .detach();
}

fn names_theme(link: &str) -> bool {
    matches!(store::deep_link::parse(link), Some(DeepLink::Theme(_)))
}

/// Wait until the model `global` finds is `ready`.
async fn until<T: 'static>(
    global: fn(&App) -> Entity<T>,
    ready: fn(&T) -> bool,
    cx: &mut AsyncApp,
) {
    loop {
        let (changed, change) = oneshot::channel();
        let watching = cx.update(|cx| {
            let model = global(cx);
            if ready(model.read(cx)) {
                return None;
            }
            let mut changed = Some(changed);
            Some(cx.observe(&model, move |_, _| {
                if let Some(changed) = changed.take() {
                    let _ = changed.send(());
                }
            }))
        });
        let Some(_watching) = watching else {
            return;
        };
        let _ = change.await;
    }
}

/// Whether `id` names a theme this app can draw.
fn has_theme(id: &str, cx: &App) -> bool {
    let config = store::ConfigModel::global(cx);
    theme::palette(id).is_some()
        || theme::is_dynamic(id)
        || id == theme::LIVE
        || config.read(cx).config().ui.custom_themes.contains_key(id)
}

/// Bring the main window forward, reopening it if it was hidden to the tray.
fn focus_window(cx: &mut App) -> Option<WindowHandle<Root>> {
    if crate::main_window(cx).is_none() {
        crate::open_main_window(Instant::now(), None, cx);
    }
    cx.activate(true);
    crate::main_window(cx)
}

fn open_files(files: Vec<String>, cx: &mut App) {
    if let Some(window) = focus_window(cx) {
        let _ = cx.update_window(window.into(), |_, window, _| {
            window.activate_window();
        });
    }
    now_playing::play_paths(files.into_iter().map(PathBuf::from).collect(), cx);
}

fn open(text: &str, cx: &mut App) {
    let window = focus_window(cx);
    let Some(link) = store::deep_link::parse(text) else {
        // Up to the query only: what follows it may be a password.
        let link = text.split('?').next().unwrap_or_default();
        tracing::warn!(link, "not a link this app opens");
        return store::Notices::error(i18n::t("link_unknown"), cx);
    };
    // Applying a theme nobody has would drop the one in use for the default colours.
    if matches!(&link, DeepLink::Theme(id) if !has_theme(id, cx)) {
        return store::Notices::error(i18n::t("link_unknown"), cx);
    }
    let Some(window) = window else {
        return;
    };
    // Through the untyped handle: the typed one holds the root, which opening a dialog needs.
    let opened = cx.update_window(window.into(), |_, window, cx| {
        window.activate_window();
        match &link {
            DeepLink::JoinJam(code) => ask_to_join(code, link.clone(), window, cx),
            _ => store::deep_link::open(link, window, cx),
        }
    });
    if let Err(error) = opened {
        tracing::warn!(%error, "could not open a link in the window");
    }
}

/// Any page can open a link, and a Jam puts the listener in a stranger's room.
fn ask_to_join(code: &str, link: DeepLink, window: &mut Window, cx: &mut App) {
    components::dialogs::confirm(
        ConfirmKind::Join,
        t("hub_jam_join"),
        t_with("jam_link_confirm", &[("code", code.into())]),
        move |window, cx| store::deep_link::open(link.clone(), window, cx),
        window,
        cx,
    );
}
