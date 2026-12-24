//! Full-size cover art lightbox modal with Copy and Save actions.

use api::ArtworkRef;
use components::dialogs::{DialogSize, FormDialog, FormFooter};
use components::format::t;
use components::{icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ObjectFit, ParentElement as _, Pixels, Render,
    SharedString, Styled, StyledImage as _, Window, div, img, px,
};
use store::Pictured;

/// What the dialog keeps clear beside itself, and around its contents.
const MARGINS: Pixels = px(48.);
const PADDING: Pixels = px(32.);
/// Everything above and below the picture: the title, the caption, the buttons and the space between them.
const CHROME: Pixels = px(200.);

struct CoverLightbox {
    artwork: ArtworkRef,
    of: Pictured,
}

impl Render for CoverLightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let width = (DialogSize::Sheet.width().min(viewport.width - MARGINS) - PADDING).max(px(0.));
        // The dialog starts a tenth of the way down the window.
        let height = (viewport.height * 0.9 - CHROME).max(px(48.));
        // The mini player's window is narrower than the buttons at their usual size.
        let narrow = viewport.width < DialogSize::Form.width();
        let caption: SharedString = match &self.of {
            Pictured::Track { artist, title } | Pictured::Album { artist, title }
                if !artist.is_empty() =>
            {
                SharedString::from(format!("{artist} — {title}"))
            }
            Pictured::Track { title, .. } | Pictured::Album { title, .. } => title.clone(),
            Pictured::Artist(name) | Pictured::Playlist(name) => name.clone(),
        };
        let radius = style::to_px(style::radius_xl(), window);
        let copy_target = self.artwork.target.clone();
        let save_target = self.artwork.target.clone();
        let save_of = self.of.clone();

        v_flex()
            .w_full()
            .items_center()
            .gap_4()
            .child(
                img(store::artwork_source(&self.artwork, true))
                    .w(width)
                    .h(height.min(width))
                    .rounded(radius)
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(caption),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_center()
                    .gap_2()
                    .child(
                        Button::new("lightbox-copy")
                            .outline()
                            .when(narrow, |button| button.small())
                            .icon(icons::icon(icons::COPY))
                            .label(t("copy_image"))
                            .on_click(move |_, _, cx| store::copy_picture(copy_target.clone(), cx)),
                    )
                    .child(
                        Button::new("lightbox-save")
                            .outline()
                            .when(narrow, |button| button.small())
                            .icon(icons::icon(icons::DOWNLOAD))
                            .label(t("save_image"))
                            .on_click(move |_, _, cx| {
                                store::save_picture(save_target.clone(), save_of.clone(), cx)
                            }),
                    )
                    .child(
                        Button::new("lightbox-close")
                            .ghost()
                            .when(narrow, |button| button.small())
                            .label(t("close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

pub(crate) fn register(cx: &mut App) {
    store::COVER_LIGHTBOX.register(
        |(artwork, of), window, cx| {
            let view = cx.new(|_| CoverLightbox { artwork, of });
            FormDialog::new(t("view_full_cover"))
                .size(DialogSize::Sheet)
                .closable(true)
                .footer(FormFooter::None)
                .open(view, window, cx);
        },
        cx,
    );
}
