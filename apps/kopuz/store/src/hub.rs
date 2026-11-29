//! App-wide mirror of the daemon's Kopuzer hub sign-in status.

use api::{HubStatus, Table};
use gpui_kit::{App, Context, Entity, Subscription, Task};
use link::Link;

use crate::{Invalidation, TablesChanged};

pub struct HubModel {
    status: HubStatus,
    _fetch: Option<Task<()>>,
    _invalidation: Subscription,
}

impl HubModel {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let invalidation = Invalidation::global(cx);
        let sub = cx.subscribe(&invalidation, |this, _, changed: &TablesChanged, cx| {
            if changed.touches(&[Table::Hub]) {
                this.reload(cx);
            }
        });
        let mut model = Self {
            status: HubStatus::default(),
            _fetch: None,
            _invalidation: sub,
        };
        model.reload(cx);
        model
    }

    pub fn status(&self) -> &HubStatus {
        &self.status
    }

    pub fn signed_in(&self) -> bool {
        self.status.signed_in
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let call = Link::global(cx).call(|api| async move { api.hub_status().await });
        self._fetch = Some(cx.spawn(async move |this, cx| match call.await {
            Ok(status) => {
                this.update(cx, |this, cx| {
                    if this.status != status {
                        this.status = status;
                        crate::notify(cx);
                    }
                })
                .ok();
            }
            Err(error) => {
                tracing::debug!(%error, "could not read Kopuzer hub status");
            }
        }));
    }
}
