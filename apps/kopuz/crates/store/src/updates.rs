use api::{ApiEvent, UpdateStatus};
use gpui_kit::{App, Context, Entity, Subscription, Task};
use link::Link;

use crate::config::ConfigModel;

static CURRENT: UpdateStatus = UpdateStatus::Current;

/// What the daemon's release check found, and the install this app asked it for.
pub struct UpdateModel {
    status: UpdateStatus,
    // Only the app that asked quits for the update; any other client keeps its window.
    asked: bool,
    // Manual checks surface an available update even when auto-check is turned off.
    manual: bool,
    checking: bool,
    _read: Option<Task<()>>,
    _check: Option<Task<()>>,
    _install: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl UpdateModel {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.subscribe(
                &Link::connection(cx),
                |this, _, event: &ApiEvent, cx| match event {
                    ApiEvent::Update(status) => this.adopt(status.clone(), cx),
                    ApiEvent::Resync => this.read(cx),
                    _ => {}
                },
            ),
            cx.observe(&ConfigModel::global(cx), |_, _, cx| crate::notify(cx)),
        ];
        Self {
            status: UpdateStatus::Current,
            asked: false,
            manual: false,
            checking: false,
            _read: None,
            _check: None,
            _install: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_checking(&self) -> bool {
        self.checking
    }

    /// What to say now: nothing while checks are off, unless an install or manual check is active.
    pub fn status(&self, cx: &App) -> &UpdateStatus {
        let checking = self.manual
            || ConfigModel::global(cx)
                .read(cx)
                .config()
                .system
                .auto_check_updates;
        match &self.status {
            UpdateStatus::Downloading { .. } | UpdateStatus::Ready { .. } => &self.status,
            _ if checking => &self.status,
            _ => &CURRENT,
        }
    }

    /// Ask the daemon to check for a newer release now, regardless of `auto_check_updates`.
    pub fn check_now(&mut self, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.manual = true;
        crate::notify(cx);
        let call = Link::global(cx).call(|api| async move { api.check_for_update().await });
        self._check = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.checking = false;
                match result {
                    Ok(status) => {
                        match &status {
                            UpdateStatus::Current => {
                                crate::Notices::info(i18n::t("update_up_to_date"), cx);
                            }
                            UpdateStatus::Available(update) => {
                                crate::Notices::info(
                                    i18n::t_with(
                                        "update_banner_message",
                                        &[("version", update.version.clone().into())],
                                    ),
                                    cx,
                                );
                            }
                            _ => {}
                        }
                        this.adopt(status, cx);
                    }
                    Err(error) => {
                        crate::Notices::failed(&error, cx);
                        crate::notify(cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// Download and stage the update; the app quits once it is staged, and the daemon starts it again.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        self.asked = true;
        let pid = std::process::id();
        let call =
            Link::global(cx).call(move |api| async move { api.install_update(Some(pid)).await });
        self._install = Some(cx.spawn(async move |this, cx| {
            if let Err(error) = call.await {
                tracing::warn!(%error, "the daemon would not install the update");
                cx.update(|cx| crate::Notices::failed(&error, cx));
                this.update(cx, |this, cx| this.read(cx)).ok();
            }
        }));
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let call = Link::global(cx).call(|api| async move { api.update_status().await });
        self._read = Some(cx.spawn(async move |this, cx| {
            // An older daemon, or one inside the legacy app, has no updater: nothing to say.
            let status = call.await.unwrap_or_default();
            this.update(cx, |this, cx| this.adopt(status, cx)).ok();
        }));
    }

    fn adopt(&mut self, status: UpdateStatus, cx: &mut Context<Self>) {
        let ready = matches!(status, UpdateStatus::Ready { .. });
        self.status = status;
        crate::notify(cx);
        if ready && self.asked {
            cx.quit();
        }
    }
}
