//! One set of tags written across a whole selection: a blank field leaves that tag as it is.

use api::{ArtworkChange, TrackMetadataPatch};
use components::dialogs::{DialogSize, FormDialog};
use components::format::{t, t_with};
use components::{LabeledInput, TagFieldGrid, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled, Window, div,
};
use store::{Link, Notice, Notices};

pub(crate) fn open(keys: Vec<String>, window: &mut Window, cx: &mut App) {
    if keys.is_empty() {
        return;
    }
    let view = cx.new(|cx| BatchDialog::new(keys, window, cx));
    let (save, busy) = (view.clone(), view.clone());
    FormDialog::new(t("edit_metadata"))
        .size(DialogSize::Wide)
        .busy_with(move |cx| busy.read(cx).saving)
        .on_submit(move |window, cx| save.update(cx, |this, cx| this.save(window, cx)))
        .open(view, window, cx);
}

struct BatchDialog {
    keys: Vec<String>,
    artist: Entity<InputState>,
    album: Entity<InputState>,
    saving: bool,
    /// How many of the selection's writes have landed.
    progress: usize,
    failure: Option<SharedString>,
}

impl BatchDialog {
    fn new(keys: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            keys,
            artist: cx.new(|cx| InputState::new(window, cx).placeholder(t("metadata_batch_keep"))),
            album: cx.new(|cx| InputState::new(window, cx).placeholder(t("metadata_batch_keep"))),
            saving: false,
            progress: 0,
            failure: None,
        }
    }

    fn typed(&self, input: &Entity<InputState>, cx: &Context<Self>) -> Option<String> {
        let value = input.read(cx).value().trim().to_string();
        (!value.is_empty()).then_some(value)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let artist = self.typed(&self.artist, cx);
        let album = self.typed(&self.album, cx);
        if self.saving || (artist.is_none() && album.is_none()) {
            return;
        }
        let patches: Vec<TrackMetadataPatch> = self
            .keys
            .iter()
            .map(|key| TrackMetadataPatch {
                key: key.clone(),
                title: None,
                artist: artist.clone(),
                replace_artist: artist.is_some(),
                album: album.clone(),
                clear_track_number: false,
                track_number: None,
                clear_disc_number: false,
                disc_number: None,
                cover: ArtworkChange::Keep,
            })
            .collect();
        self.saving = true;
        self.progress = 0;
        self.failure = None;
        cx.notify();
        let total = patches.len();
        // Detached, so the writes in flight outlive the dialog.
        cx.spawn_in(window, async move |this, cx| {
            let mut failure = None;
            let mut saved = 0;
            for patch in patches {
                let Ok(call) = cx.update(|_, cx| {
                    Link::global(cx)
                        .call(move |api| async move { api.update_track_metadata(patch).await })
                }) else {
                    return;
                };
                match call.await {
                    Ok(_) => {
                        saved += 1;
                        this.update(cx, |this, cx| {
                            this.progress = saved;
                            cx.notify();
                        })
                        .ok();
                    }
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            // Said from here, so it still lands when the dialog was closed during the writes.
            if failure.is_none() {
                cx.update(|_, cx| {
                    Notices::info(
                        t_with("metadata_batch_saved", &[("count", saved.into())]),
                        cx,
                    )
                })
                .ok();
            }
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match failure {
                    // A write that failed partway leaves the rest untouched, so the box stays open.
                    Some(error) => {
                        let reason = match saved {
                            0 => store::human(&error),
                            _ => t_with(
                                "metadata_batch_partial",
                                &[
                                    ("saved", saved.into()),
                                    ("total", total.into()),
                                    ("error", store::human(&error).to_string().into()),
                                ],
                            ),
                        };
                        this.failure = Some(reason.clone());
                        Notices::push(Notice::failure(&error, reason), cx);
                        cx.notify();
                    }
                    None => window.close_dialog(cx),
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for BatchDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nothing =
            self.typed(&self.artist, cx).is_none() && self.typed(&self.album, cx).is_none();
        v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(style::slate_400(cx))
                    .child(t_with(
                        "metadata_batch_count",
                        &[("count", self.keys.len().into())],
                    )),
            )
            .child(
                TagFieldGrid::new()
                    .field(LabeledInput::new(t("artist"), &self.artist))
                    .field(LabeledInput::new(t("album"), &self.album))
                    .failure(self.failure.clone())
                    .note(t("metadata_edit_warning")),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("batch-cancel")
                            .ghost()
                            .label(t("cancel"))
                            .disabled(self.saving)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("batch-save")
                            .primary()
                            .label(match self.saving {
                                true => t_with(
                                    "metadata_batch_progress",
                                    &[
                                        ("done", self.progress.into()),
                                        ("total", self.keys.len().into()),
                                    ],
                                ),
                                false => t("save"),
                            })
                            .loading(self.saving)
                            .disabled(self.saving || nothing)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}
