//! The username/password sign-in a server asks for when its `SignInKind` is `Password`.

use api::SourceLoginRequest;
use components::dialogs::{DialogSize, FormDialog};
use components::format::{t, t_with};
use components::{ErrorBanner, FieldProblem, LabeledInput, tag_fields};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputContentType, InputState};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, Global, IntoElement, ParentElement as _, Render,
    SharedString, Styled, Window,
};
use link::Link;
use store::SourcesModel;

/// What a link said to sign in with, for the one source it added.
struct Expected {
    server_id: String,
    username: Option<String>,
    password: Option<String>,
}

impl Global for Expected {}

/// Fill the next sign-in form for `server_id` from a link; any other form drops it unused.
pub(crate) fn expect(
    server_id: String,
    username: Option<String>,
    password: Option<String>,
    cx: &mut gpui_kit::App,
) {
    cx.set_global(Expected {
        server_id,
        username,
        password,
    });
}

/// Open the sign-in dialog for `server_id` on a fresh form, so it works without the settings page open.
pub fn open(server_id: String, service: SharedString, window: &mut Window, cx: &mut gpui_kit::App) {
    let expected = cx
        .has_global::<Expected>()
        .then(|| cx.remove_global::<Expected>())
        .filter(|expected| expected.server_id == server_id);
    // Saving the offered source was the go-ahead, so a link that brought both signs in without a second press.
    let complete = expected
        .as_ref()
        .is_some_and(|expected| expected.username.is_some() && expected.password.is_some());
    let form = cx.new(|cx| LoginForm::new(window, cx));
    form.update(cx, |form, cx| {
        form.reset(server_id, service, window, cx);
        if let Some(expected) = expected {
            form.fill(expected.username, expected.password, window, cx);
        }
    });
    let (title, submit, held) = (form.clone(), form.clone(), form.clone());
    FormDialog::new(SharedString::default())
        .title_with(move |cx| title.read(cx).title())
        .size(DialogSize::Wide)
        .on_submit(move |window, cx| submit.update(cx, |form, cx| form.submit(window, cx)))
        .open(form, window, cx);
    held.update(cx, |form, cx| {
        form.focus(window, cx);
        if complete {
            form.submit(window, cx);
        }
    });
}

pub struct LoginForm {
    server_id: String,
    service: SharedString,
    username: Entity<InputState>,
    password: Entity<InputState>,
    username_problem: Option<SharedString>,
    password_problem: Option<SharedString>,
    error: Option<SharedString>,
    loading: bool,
}

impl LoginForm {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            server_id: String::new(),
            service: SharedString::default(),
            username: cx.new(|cx| InputState::new(window, cx)),
            password: cx.new(|cx| InputState::new(window, cx).masked(true)),
            username_problem: None,
            password_problem: None,
            error: None,
            loading: false,
        }
    }

    /// Point the form at a server and clear it; a password is never carried over.
    pub fn reset(
        &mut self,
        server_id: String,
        service: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.server_id = server_id;
        self.service = service;
        self.username
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.password
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.error = None;
        self.username_problem = None;
        self.password_problem = None;
        self.loading = false;
        cx.notify();
    }

    fn fill(
        &mut self,
        username: Option<String>,
        password: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(username) = username {
            self.username
                .update(cx, |state, cx| state.set_value(username, window, cx));
        }
        if let Some(password) = password {
            self.password
                .update(cx, |state, cx| state.set_value(password, window, cx));
        }
    }

    /// Opening a dialog focuses the dialog itself, so this runs once it is open.
    fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.username
            .update(cx, |state, cx| state.focus(window, cx));
    }

    pub fn title(&self) -> SharedString {
        t_with(
            "login_to_service",
            &[("service", self.service.to_string().into())],
        )
    }

    /// Send the sign-in; it closes the dialog itself on success, so a caller must not close it too.
    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let request = SourceLoginRequest {
            server_id: self.server_id.clone(),
            username: self.username.read(cx).value().to_string(),
            password: self.password.read(cx).value().to_string(),
        };
        self.username_problem = request.username.is_empty().then(|| t("username_required"));
        self.password_problem = request.password.is_empty().then(|| t("password_required"));
        if self.username_problem.is_some() || self.password_problem.is_some() {
            let first = match self.username_problem.is_some() {
                true => &self.username,
                false => &self.password,
            };
            first.update(cx, |state, cx| state.focus(window, cx));
            cx.notify();
            return;
        }
        self.error = None;
        self.loading = true;
        cx.notify();
        let call = Link::global(cx).call(move |api| async move { api.login_source(request).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                cx.notify();
            })
            .ok();
            match result {
                Ok(_) => {
                    cx.update(|window, cx| {
                        SourcesModel::global(cx).update(cx, |sources, cx| sources.refetch(cx));
                        store::Notices::info(t("signed_in"), cx);
                        window.close_dialog(cx);
                    })
                    .ok();
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.error = Some(t_with(
                            "login_failed",
                            &[("error", store::human(&error).to_string().into())],
                        ));
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
    }
}

impl Render for LoginForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let loading = self.loading;
        v_flex()
            .w_full()
            .gap_3()
            .child(
                LabeledInput::new(t("username"), &self.username)
                    .disabled(loading)
                    .problem(self.username_problem.clone()),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(tag_fields::caption(t("password"), cx))
                    .child(
                        Input::new(&self.password)
                            .content_type(InputContentType::Password)
                            .mask_toggle()
                            .disabled(loading),
                    )
                    .children(self.password_problem.clone().map(FieldProblem::new)),
            )
            .when_some(self.error.clone(), |form, message| {
                form.child(ErrorBanner::new(message))
            })
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cancel-login")
                            .outline()
                            .label(t("cancel"))
                            .disabled(loading)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("submit-login")
                            .primary()
                            .label(if loading { t("logging_in") } else { t("login") })
                            .loading(loading)
                            .disabled(loading)
                            .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                                this.submit(window, cx)
                            })),
                    ),
            )
    }
}
