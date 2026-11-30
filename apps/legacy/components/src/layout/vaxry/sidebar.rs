#[cfg(target_os = "macos")]
use dioxus::desktop::window;
use dioxus::prelude::*;
use kopuz_route::Route;

use crate::sidebar::SidebarProps;

#[derive(PartialEq, Clone)]
struct NavItem {
    key: &'static str,
    route: Route,
    icon: &'static str,
}

const SECTIONS: &[(&str, &[NavItem])] = &[
    (
        "discover",
        &[
            NavItem {
                key: "home",
                route: Route::Home,
                icon: "fa-solid fa-house",
            },
            NavItem {
                key: "search",
                route: Route::Search,
                icon: "fa-solid fa-magnifying-glass",
            },
            NavItem {
                key: "discover",
                route: Route::Discover,
                icon: "fa-solid fa-compass",
            },
            NavItem {
                key: "radio",
                route: Route::Radio,
                icon: "fa-solid fa-radio",
            },
        ],
    ),
    (
        "library",
        &[
            NavItem {
                key: "library",
                route: Route::Library,
                icon: "fa-solid fa-music",
            },
            NavItem {
                key: "albums",
                route: Route::Album,
                icon: "fa-solid fa-record-vinyl",
            },
            NavItem {
                key: "artists",
                route: Route::Artist,
                icon: "fa-solid fa-user",
            },
            NavItem {
                key: "favorites",
                route: Route::Favorites,
                icon: "fa-solid fa-heart",
            },
            NavItem {
                key: "activity",
                route: Route::Activity,
                icon: "fa-solid fa-chart-simple",
            },
            NavItem {
                key: "playlists",
                route: Route::Playlists,
                icon: "fa-solid fa-list",
            },
        ],
    ),
];

const TOOL_ITEMS: &[NavItem] = &[
    NavItem {
        key: "downloader",
        route: Route::Downloader,
        icon: "fa-solid fa-download",
    },
    NavItem {
        key: "settings",
        route: Route::Settings,
        icon: "fa-solid fa-gear",
    },
];

#[component]
pub fn SidebarVaxry(props: SidebarProps) -> Element {
    let settings = use_context::<Signal<config::Settings>>();
    let mut width = use_signal(|| 200i32);
    let mut is_collapsed = use_signal(|| false);
    let mut is_resizing = use_signal(|| false);

    let current_width = if *is_collapsed.read() {
        56
    } else {
        *width.read()
    };

    let onmousemove = move |evt: MouseEvent| {
        if *is_resizing.read() {
            let new_width = evt.client_coordinates().x as i32;
            if *is_collapsed.read() {
                if new_width > 160 {
                    is_collapsed.set(false);
                    width.set(new_width);
                }
            } else if new_width < 130 {
                is_collapsed.set(true);
            } else if new_width < 400 {
                width.set(new_width);
            }
        }
    };
    let onmouseup = move |_| is_resizing.set(false);

    // Home shows the source's first catalog page, so Discover holds the rest
    // and only appears when the source lists more than one.
    let caps = hooks::sources::use_capabilities();
    let has_discover = use_memo(move || caps().pages.len() > 1);
    let collapsed = *is_collapsed.read();
    let current_route = *props.current_route.read();

    let root_class = "h-full flex flex-col shrink-0 select-none relative border-r border-white/5";
    let root_style = if settings.read().ui.theme == "album-art"
        || settings.read().background.cover_art_background
        || !settings.read().background.custom_background_path.is_empty()
    {
        format!(
            "width: {current_width}px; background: rgba(0, 0, 0, 0.4); --vaxry-sidebar-fg: #fff;"
        )
    } else {
        format!(
            "width: {current_width}px; background: var(--color-neutral-900); --vaxry-sidebar-fg: var(--color-white);"
        )
    };

    rsx! {
        if *is_resizing.read() {
            div {
                class: "fixed inset-0 z-[100] cursor-col-resize",
                onmousemove,
                onmouseup,
            }
        }
        div {
            class: "{root_class}",
            style: "{root_style}",

            if cfg!(target_os = "macos") {
                div {
                    class: "h-10 flex-shrink-0",
                    onmousedown: move |_| {
                        #[cfg(target_os = "macos")]
                        window().drag();
                    }
                }
            }

            if settings.read().ui.show_source_toggle {
                crate::source_switcher::SourceSwitcher {
                    collapsed,
                    on_manage: move |_| props.on_navigate.call(Route::Settings),
                }
            }

            div { class: "flex-1 overflow-y-auto overflow-x-hidden py-2",
                for (section_key, items) in SECTIONS {
                    div { class: "mb-2",
                        if !collapsed {
                            div { class: "px-4 pt-3 pb-1",
                                span {
                                    class: "text-[10px] font-bold",
                                    style: "color: color-mix(in oklab, var(--vaxry-sidebar-fg) 25%, transparent);",
                                    "{i18n::t(section_key)}"
                                }
                            }
                        }
                        for item in *items {
                            if item.route != Route::Discover || has_discover() {
                                VaxryNavItem {
                                    key: "{item.key}",
                                    item: item.clone(),
                                    active: current_route.sidebar_entry() == item.route,
                                    collapsed,
                                    onclick: move |_| props.on_navigate.call(item.route),
                                }
                            }
                        }
                    }
                }

                div { class: "mx-3 my-2 h-px", style: "background: color-mix(in oklab, var(--vaxry-sidebar-fg) 6%, transparent);" }
                for item in TOOL_ITEMS.iter() {
                    VaxryNavItem {
                        key: "{item.key}",
                        item: item.clone(),
                        active: current_route.sidebar_entry() == item.route,
                        collapsed,
                        onclick: move |_| props.on_navigate.call(item.route),
                    }
                }
            }

            div {
                class: "absolute top-0 right-0 w-2 h-full cursor-col-resize group/handle z-50",
                onmousedown: move |_| is_resizing.set(true),
                div { class: "absolute inset-y-0 right-0 w-px bg-white/0 group-hover/handle:bg-white/10 transition-colors" }
            }
        }
    }
}

#[component]
fn VaxryNavItem(
    item: NavItem,
    active: bool,
    collapsed: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    rsx! {
        a {
            class: "flex items-center gap-3 cursor-pointer transition-all hover:bg-white/10 active:bg-white/15 relative mx-1 rounded-lg",
            style: if active {
                "padding: 6px 10px; background: color-mix(in oklab, var(--color-indigo-500) 15%, transparent);"
            } else {
                "padding: 6px 10px;"
            },
            title: if collapsed { i18n::t(item.key) } else { String::new() },
            onclick: move |evt| onclick.call(evt),

            div {
                class: "w-5 h-5 flex items-center justify-center shrink-0 text-sm",
                style: if active {
                    "color: var(--color-indigo-500);"
                } else {
                    "color: color-mix(in oklab, var(--vaxry-sidebar-fg) 40%, transparent);"
                },
                i { class: "{item.icon}" }
            }

            if !collapsed {
                span {
                    class: "text-sm font-medium truncate",
                    style: if active {
                        "color: var(--color-indigo-500); font-weight: 600;"
                    } else {
                        "color: color-mix(in oklab, var(--vaxry-sidebar-fg) 70%, transparent);"
                    },
                    "{i18n::t(item.key)}"
                }
            }
        }
    }
}
