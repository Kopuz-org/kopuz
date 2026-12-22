//! Full-size cover art lightbox modal with Copy and Save actions.

use api::ArtworkRef;
use components::dialogs::{DialogSize, FormDialog, FormFooter};
use components::format::t;
use components::{Cover, icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString, Styled,
    Window, div, px,
};
use store::Pictured;

struct CoverLightbox {
    artwork: ArtworkRef,
    of: Pictured,
}

impl Render for CoverLightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        // DialogSize::Wide is 512px wide with 32px horizontal padding (~480px inner),
        // and reserve vertical budget for the caption and action buttons.
        let side = (viewport.width.min(viewport.height) * 0.56).clamp(px(220.), px(460.));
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
                div()
                    .rounded(style::radius_xl())
                    .overflow_hidden()
                    .shadow_lg()
                    .child(
                        Cover::new(Some(&self.artwork))
                            .size(side)
                            .rounded(radius)
                            .hq(true),
                    ),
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
                            .icon(icons::icon(icons::COPY))
                            .label(t("copy_image"))
                            .on_click(move |_, _, cx| store::copy_picture(copy_target.clone(), cx)),
                    )
                    .child(
                        Button::new("lightbox-save")
                            .outline()
                            .icon(icons::icon(icons::DOWNLOAD))
                            .label(t("save_image"))
                            .on_click(move |_, _, cx| {
                                store::save_picture(save_target.clone(), save_of.clone(), cx)
                            }),
                    )
                    .child(
                        Button::new("lightbox-close")
                            .ghost()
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
                .size(DialogSize::Wide)
                .closable(true)
                .footer(FormFooter::None)
                .open(view, window, cx);
        },
        cx,
    );
}
