//! App-wide mirror of the daemon's Kopuzer hub sign-in and Jam room status.

use api::{HubStatus, JamStatus, Table};
use gpui_kit::{App, Context, Entity, Subscription, Task};
use link::Link;

use crate::{Invalidation, TablesChanged};

pub struct HubModel {
    status: HubStatus,
    jam: JamStatus,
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
            jam: JamStatus::default(),
            _fetch: None,
            _invalidation: sub,
        };
        model.reload(cx);
        model
    }

    pub fn status(&self) -> &HubStatus {
        &self.status
    }

    pub fn jam(&self) -> &JamStatus {
        &self.jam
    }

    pub fn signed_in(&self) -> bool {
        self.status.signed_in
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let call = Link::global(cx).call(|api| async move {
            let status = api.hub_status().await?;
            let jam = api.jam_status().await.unwrap_or_default();
            Ok((status, jam))
        });
        self._fetch = Some(cx.spawn(async move |this, cx| match call.await {
            Ok((status, jam)) => {
                this.update(cx, |this, cx| {
                    if this.status != status || this.jam != jam {
                        this.status = status;
                        this.jam = jam;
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
