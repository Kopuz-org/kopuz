//! The dialog shell every form uses, and the confirmation that guards what cannot be taken back.

use std::rc::Rc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::{
    DialogButtonProps, DialogClose, DialogDescription, DialogFooter,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyView, App, InteractiveElement as _, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::bidi::wrapped;
use crate::format::{t, t_with};

/// Ask for a rename through whichever feature registered the prompt.
pub fn open_rename(
    title: impl Into<SharedString>,
    value: impl Into<SharedString>,
    save: impl Fn(String, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    NamePrompt::rename(title, value, save).open(window, cx);
}

type SaveName = Rc<dyn Fn(String, &mut App)>;

/// A one-field name prompt: what it is for, and the error shown when it is submitted empty.
pub struct NamePrompt {
    title: SharedString,
    value: SharedString,
    save: SaveName,
    intent: store::NameIntent,
    required: Option<SharedString>,
}

impl NamePrompt {
    fn with(
        intent: store::NameIntent,
        title: impl Into<SharedString>,
        value: impl Into<SharedString>,
        save: impl Fn(String, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            value: value.into(),
            save: Rc::new(save),
            intent,
            required: None,
        }
    }

    /// The value is the current name: submitting it unchanged only closes.
    pub fn rename(
        title: impl Into<SharedString>,
        value: impl Into<SharedString>,
        save: impl Fn(String, &mut App) + 'static,
    ) -> Self {
        Self::with(store::NameIntent::Rename, title, value, save)
    }

    /// The value is a suggested default: submitting it unchanged creates with it.
    pub fn create(
        title: impl Into<SharedString>,
        value: impl Into<SharedString>,
        save: impl Fn(String, &mut App) + 'static,
    ) -> Self {
        Self::with(store::NameIntent::Create, title, value, save)
    }

    /// A free answer with no starting value: whatever is typed is sent.
    pub fn ask(title: impl Into<SharedString>, save: impl Fn(String, &mut App) + 'static) -> Self {
        Self::with(store::NameIntent::Answer, title, "", save)
    }

    /// The error shown when it is submitted empty; `playlist_name_required` when unset.
    pub fn required(mut self, copy: impl Into<SharedString>) -> Self {
        self.required = Some(copy.into());
        self
    }

    pub fn open(self, window: &mut Window, cx: &mut App) {
        let rename = store::Rename {
            title: self.title,
            value: self.value,
            save: self.save,
            intent: self.intent,
            required: self.required.unwrap_or_else(|| t("playlist_name_required")),
        };
        store::RENAME.open(rename, window, cx);
    }
}

/// What a compact dialog's body may take: the window less margins, the keyboard or tab bar, and the dialog's chrome.
pub fn body_room(window: &Window, cx: &App) -> Option<Pixels> {
    if !crate::phone::is_compact(cx) {
        return None;
    }
    let top = theme::mobile::safe_insets(cx).top + px(16.);
    let room = window.viewport_size().height
        - top
        - theme::mobile::bottom_clearance(cx)
        - px(16.)
        - DIALOG_CHROME;
    Some(room.max(px(120.)))
}

/// The dialog's own title, footer and padding, estimated: verify live on a phone with the keyboard up.
const DIALOG_CHROME: Pixels = px(148.);

/// What a confirmation is asking leave to do; it names the button that says yes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    /// Throw away edits that were never saved.
    Discard,
    /// Remove something for good; the description should name what goes.
    Delete,
    /// Empty something that refills, such as a cache; the description should say how much goes.
    Clear,
    /// Put settings back to their defaults; the description should say which.
    Reset,
    /// Join a Jam a link named; nothing is lost by it.
    Join,
}

impl ConfirmKind {
    fn ok_text(self) -> SharedString {
        match self {
            ConfirmKind::Discard => t("discard_changes"),
            ConfirmKind::Delete => t("delete"),
            ConfirmKind::Clear => t("clear"),
            ConfirmKind::Reset => t("reset_home"),
            ConfirmKind::Join => t("hub_jam_join"),
        }
    }

    fn ok_variant(self) -> ButtonVariant {
        match self {
            ConfirmKind::Join => ButtonVariant::Primary,
            _ => ButtonVariant::Danger,
        }
    }
}

/// What a track delete says it will do: the file or just the library entry, one track by name or a count.
pub fn delete_tracks_body(name: &SharedString, count: usize, from_disk: bool) -> SharedString {
    let key = match from_disk {
        true => "delete_tracks_disk_body",
        false => "delete_tracks_library_body",
    };
    t_with(
        key,
        &[("count", count.into()), ("name", name.as_str().into())],
    )
}

/// Ask before something that cannot be taken back; `go` runs only when the answer is yes.
pub fn confirm(
    kind: ConfirmKind,
    title: SharedString,
    description: impl Into<SharedString>,
    go: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let description = description.into();
    let go = Rc::new(go);
    if crate::phone::is_compact(cx) {
        return confirm_on_phone(kind, title, description, go, window, cx);
    }
    window.open_alert_dialog(cx, move |alert, _, _| {
        let go = go.clone();
        alert
            .title(title.clone())
            .description(wrapped(description.clone()))
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .ok_text(kind.ok_text())
                    .ok_variant(kind.ok_variant())
                    .cancel_text(t("cancel")),
            )
            .on_ok(move |_, window, cx| {
                go(window, cx);
                true
            })
    });
}

/// What a confirmation runs once it is confirmed.
type Confirmed = Rc<dyn Fn(&mut Window, &mut App)>;

/// The same question as a plain dialog, since an alert takes no top margin: on a phone it clears the
/// status bar and keeps 16px clear at each side, as [`FormDialog`] does.
fn confirm_on_phone(
    kind: ConfirmKind,
    title: SharedString,
    description: SharedString,
    go: Confirmed,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let room = (window.viewport_size().width - px(32.)).max(px(0.));
        let go = go.clone();
        dialog
            .title(title.clone())
            .close_button(false)
            .overlay_closable(false)
            .margin_top(theme::mobile::safe_insets(cx).top + px(16.))
            .w(DialogSize::Form.width().min(room))
            .child(DialogDescription::new().child(wrapped(description.clone())))
            .footer(
                DialogFooter::new()
                    .gap_2()
                    .child(DialogClose::new().child(crate::phone::touch_height(
                        Button::new("cancel").label(t("cancel")),
                        cx,
                    )))
                    .child(crate::phone::touch_height(
                        Button::new("confirm")
                            .with_variant(kind.ok_variant())
                            .label(kind.ok_text())
                            .on_click(move |_, window, cx| {
                                go(window, cx);
                                window.close_dialog(cx);
                            }),
                        cx,
                    )),
            )
    });
}

/// How wide a dialog is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DialogSize {
    /// `w-80`: a one-field prompt or a short pick.
    Prompt,
    /// The dialog's own 448px: a short form.
    #[default]
    Form,
    /// `max-w-lg`: a form in sections, such as a source definition or a track's tags.
    Wide,
    /// A reference sheet that lays its contents out in columns.
    Sheet,
}

impl DialogSize {
    pub fn width(self) -> Pixels {
        match self {
            DialogSize::Prompt => px(320.),
            DialogSize::Form => px(448.),
            DialogSize::Wide => px(512.),
            DialogSize::Sheet => px(720.),
        }
    }
}

/// What sits under a dialog's body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FormFooter {
    /// Nothing at all, for a dialog whose body ends flush.
    None,
    /// An empty band: the body carries its own buttons, and the dialog's OK and Cancel stay hidden.
    #[default]
    Empty,
    /// One Cancel that closes it.
    Cancel,
    /// Cancel, and a Save that submits.
    CancelSave,
}

type Submit = Rc<dyn Fn(&mut Window, &mut App)>;
type Read<T> = Rc<dyn Fn(&App) -> T>;

/// The one dialog opener: a title, a width, a body view, what submitting does, and the footer under it.
pub struct FormDialog {
    title: Read<SharedString>,
    size: DialogSize,
    closable: Read<bool>,
    footer: FormFooter,
    submit: Option<Submit>,
    dirty: Read<bool>,
    busy: Read<bool>,
}

impl FormDialog {
    pub fn new(title: impl Into<SharedString>) -> Self {
        let title = title.into();
        Self {
            title: Rc::new(move |_| title.clone()),
            size: DialogSize::Form,
            closable: Rc::new(|_| false),
            footer: FormFooter::Empty,
            submit: None,
            dirty: Rc::new(|_| false),
            busy: Rc::new(|_| false),
        }
    }

    /// Whether the form holds unsaved edits; closing it then asks before throwing them away.
    pub fn dirty_with(mut self, dirty: impl Fn(&App) -> bool + 'static) -> Self {
        self.dirty = Rc::new(dirty);
        self
    }

    /// Whether the form is mid-save; it cannot be closed until the work lands.
    pub fn busy_with(mut self, busy: impl Fn(&App) -> bool + 'static) -> Self {
        self.busy = Rc::new(busy);
        self
    }

    /// A title read each frame, for a dialog whose title follows its body's state.
    pub fn title_with(mut self, title: impl Fn(&App) -> SharedString + 'static) -> Self {
        self.title = Rc::new(title);
        self
    }

    pub fn size(mut self, size: DialogSize) -> Self {
        self.size = size;
        self
    }

    /// Whether a click on the backdrop closes it; off by default, since a stray click must not drop typed input.
    pub fn closable(self, closable: bool) -> Self {
        self.closable_with(move |_| closable)
    }

    /// The same, read each frame.
    pub fn closable_with(mut self, closable: impl Fn(&App) -> bool + 'static) -> Self {
        self.closable = Rc::new(closable);
        self
    }

    pub fn footer(mut self, footer: FormFooter) -> Self {
        self.footer = footer;
        self
    }

    /// What Enter and Save do; the dialog stays open, so `submit` closes it once its work lands.
    pub fn on_submit(mut self, submit: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.submit = Some(Rc::new(submit));
        self
    }

    pub fn open(self, body: impl Into<AnyView>, window: &mut Window, cx: &mut App) {
        let body = body.into();
        let FormDialog {
            title,
            size,
            closable,
            footer,
            submit,
            dirty,
            busy,
        } = self;
        window.open_dialog(cx, move |dialog, window, cx| {
            let (dirty, busy_now) = (dirty.clone(), busy.clone());
            let dialog = dialog
                .title(title(cx))
                .close_button(!busy(cx))
                .on_cancel(move |_, window, cx| {
                    if busy_now(cx) {
                        return false;
                    }
                    if dirty(cx) {
                        confirm(
                            ConfirmKind::Discard,
                            t("form_discard_title"),
                            t("form_discard_body"),
                            |window, cx| window.close_dialog(cx),
                            window,
                            cx,
                        );
                        return false;
                    }
                    true
                })
                .w(size.width())
                .when(crate::phone::is_compact(cx), |dialog| {
                    let room = (window.viewport_size().width - px(32.)).max(px(0.));
                    dialog
                        .margin_top(theme::mobile::safe_insets(cx).top + px(16.))
                        .w(size.width().min(room))
                })
                .overlay_closable(closable(cx))
                .when_some(body_room(window, cx), |dialog, room| {
                    dialog.child(
                        div()
                            .id("form-dialog-body")
                            .max_h(room)
                            .overflow_y_scroll()
                            .child(body.clone()),
                    )
                })
                .when(body_room(window, cx).is_none(), |dialog| {
                    dialog.child(body.clone())
                })
                .when_some(submit.clone(), |dialog, submit| {
                    dialog.on_ok(move |_, window, cx| {
                        submit(window, cx);
                        false
                    })
                });
            let cancel = || {
                DialogClose::new().child(crate::phone::touch_height(
                    Button::new("cancel").label(t("cancel")),
                    cx,
                ))
            };
            match footer {
                FormFooter::None => dialog,
                FormFooter::Empty => dialog.footer(div()),
                FormFooter::Cancel => dialog.footer(DialogFooter::new().child(cancel())),
                FormFooter::CancelSave => {
                    let submit = submit.clone();
                    let save = Button::new("save").primary().label(t("save")).on_click(
                        move |_, window, cx| {
                            if let Some(submit) = &submit {
                                submit(window, cx);
                            }
                        },
                    );
                    dialog.footer(
                        DialogFooter::new()
                            .gap_2()
                            .child(cancel())
                            .child(crate::phone::touch_height(save, cx)),
                    )
                }
            }
        });
    }
}
