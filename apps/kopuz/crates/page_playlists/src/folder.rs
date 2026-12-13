//! The playlists inside one folder.

use components::format::t;
use components::{EmptyState, Link, Loading, MenuButton, Tone, icons, menus, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
};
use store::{Navigator, PlaylistsModel, Route, Target};

use crate::cards::playlist_card;
use components::tile_grid as card_grid;

pub struct PlaylistFolder {
    id: SharedString,
    scroll: gpui_kit::ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl PlaylistFolder {
    pub fn new(id: SharedString, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![cx.observe(&PlaylistsModel::global(cx), |_, _, cx| cx.notify())];
        Self {
            id,
            scroll: gpui_kit::ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }
}

impl Render for PlaylistFolder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = PlaylistsModel::global(cx);
        let loaded = model.read(cx).is_loaded();
        let failure = model.read(cx).error().map(store::human);
        let folder = model
            .read(cx)
            .folders()
            .iter()
            .find(|folder| folder.id == self.id.as_ref())
            .cloned();
        let playlists = model.read(cx).playlists().to_vec();
        let compact = ::theme::mobile::is_compact(cx);
        let Some(folder) = folder else {
            return components::page()
                .when(compact, |page| page.px_4().pt_4())
                .child(if let Some(reason) = failure.filter(|_| !loaded) {
                    EmptyState::failed(t("library_read_failed"), |_, _, cx| {
                        PlaylistsModel::global(cx).update(cx, |model, cx| model.refetch(cx))
                    })
                    .detail(reason)
                    .flex()
                    .into_any_element()
                } else if loaded {
                    EmptyState::new(t("playlist_folder_missing"))
                        .icon(icons::FOLDER)
                        .action(t("playlists"), |_, _, cx| {
                            Navigator::navigate(Route::Playlists, cx)
                        })
                        .flex()
                        .into_any_element()
                } else {
                    Loading::new().flex().into_any_element()
                });
        };
        let inside: Vec<_> = folder
            .playlist_ids
            .iter()
            .filter_map(|id| playlists.iter().find(|playlist| &playlist.id == id))
            .cloned()
            .collect();

        components::page()
            .when(compact, |page| page.px_4().pt_4())
            .child(breadcrumb(self.id.clone(), folder.name.clone(), cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("folder-body")
                            .size_full()
                            .pb_20()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(if inside.is_empty() {
                                EmptyState::new(t("playlist_folder_empty"))
                                    .icon(icons::FOLDER)
                                    .detail(t("playlist_folder_empty_detail"))
                                    .flex()
                                    .into_any_element()
                            } else {
                                card_grid()
                                    .children(inside.iter().map(playlist_card))
                                    .into_any_element()
                            }),
                    )
                    .child(components::scroll::bar(
                        "folder-body-scrollbar",
                        &self.scroll,
                    )),
            )
    }
}

/// Back, a Playlists link, a dim slash, the folder's name, and its menu.
fn breadcrumb(id: SharedString, name: String, cx: &App) -> impl IntoElement {
    let menu = menus::menu_for(Target::Folder {
        id,
        name: name.clone().into(),
    });
    let compact = ::theme::mobile::is_compact(cx);
    h_flex()
        .gap_3()
        .items_center()
        .pb_8()
        .when(compact, |trail| trail.pb_4())
        .child(
            Button::new("folder-back")
                .custom(style::quiet_button(style::slate_400(cx), cx))
                .icon(icons::icon(icons::CHEVRON_LEFT))
                .tooltip(t("go_back"))
                .when(compact, |back| {
                    back.min_w(::theme::mobile::TOUCH_TARGET)
                        .min_h(::theme::mobile::TOUCH_TARGET)
                })
                .on_click(|_, _, cx| Navigator::navigate(Route::Playlists, cx)),
        )
        .child(
            Link::new("folder-crumb-playlists")
                .label(t("playlists"))
                .route(Some(Route::Playlists))
                .tone(Tone::Quiet),
        )
        .child(
            div()
                .text_color(style::white(style::TEXT_DIM, cx))
                .child("/"),
        )
        .child(
            div()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .when(compact, |title| title.text_xl())
                .child(name),
        )
        .child(MenuButton::new("folder-menu", menu))
}
