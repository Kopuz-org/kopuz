use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::rc::Rc;
use std::time::Duration;

use api::{ApiEvent, NoticeLevel};
use gpui_kit::{App, Context, Entity, EventEmitter, SharedString, Subscription};
use link::Link;

/// How many past messages the notification centre keeps.
const HISTORY_MAX: usize = 100;

/// How long an undo stays offered unless its notice asks for longer.
pub const UNDO_WINDOW: Duration = Duration::from_secs(6);

/// What a toast offers to put back, and how.
#[derive(Clone)]
pub struct Undo {
    pub label: SharedString,
    action: Rc<dyn Fn(&mut App)>,
    lasts: Duration,
}

impl Undo {
    pub fn new(label: impl Into<SharedString>, action: impl Fn(&mut App) + 'static) -> Self {
        Self {
            label: label.into(),
            action: Rc::new(action),
            lasts: UNDO_WINDOW,
        }
    }

    pub fn lasting(mut self, lasts: Duration) -> Self {
        self.lasts = lasts;
        self
    }

    pub fn lasts(&self) -> Duration {
        self.lasts
    }

    pub fn run(&self, cx: &mut App) {
        (self.action)(cx);
    }
}

impl std::fmt::Debug for Undo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Undo").field("label", &self.label).finish()
    }
}

/// The kind of a notice saying the daemon could not be reached; retracted once it answers again.
pub const DAEMON_GONE: &str = "daemon_gone";

/// Notices taken back because what they said stopped being true; the chrome takes their toasts down.
#[derive(Debug, Clone)]
pub struct Retracted(pub Vec<SharedString>);

/// A transient message for the user; the chrome turns each into a toast and a centre entry.
#[derive(Debug, Clone)]
pub struct Notice {
    pub level: NoticeLevel,
    pub message: SharedString,
    /// The job kind it came from, which `layout.notifications.jobs` can silence.
    pub kind: Option<SharedString>,
    pub undo: Option<Undo>,
}

impl Notice {
    pub fn new(level: NoticeLevel, message: impl Into<SharedString>) -> Self {
        Self {
            level,
            message: message.into(),
            kind: None,
            undo: None,
        }
    }

    /// An error saying `message` about a failed call, kinded so an outage's notices can be retracted.
    pub fn failure(error: &api::ApiError, message: impl Into<SharedString>) -> Self {
        let notice = Self::new(NoticeLevel::Error, message);
        match error.code {
            api::ErrorCode::DaemonGone => notice.kind(DAEMON_GONE),
            _ => notice,
        }
    }

    pub fn kind(mut self, kind: impl Into<SharedString>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    pub fn with_undo(mut self, undo: Undo) -> Self {
        self.undo = Some(undo);
        self
    }

    /// The same sentence is the same notification, so a repeat replaces instead of stacking.
    pub fn id(&self) -> SharedString {
        let mut hasher = DefaultHasher::new();
        self.message.hash(&mut hasher);
        SharedString::from(format!("notice-{:016x}", hasher.finish()))
    }
}

/// One line of the notification centre.
#[derive(Debug, Clone)]
pub struct Record {
    pub id: SharedString,
    pub level: NoticeLevel,
    pub message: SharedString,
    pub kind: Option<SharedString>,
    /// How many times this exact message has arrived.
    pub repeats: usize,
}

/// The toast channel and the history behind the bell: anything can push, the chrome renders.
pub struct Notices {
    history: Vec<Record>,
    /// Active kinded toast ids kept off `history` so `clear()` does not prevent a later `retract`.
    active_kinds: Vec<(SharedString, SharedString)>,
    unseen: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Notice> for Notices {}

impl EventEmitter<Retracted> for Notices {}

impl Notices {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let connection = Link::connection(cx);
        let attached = cx.observe(&connection, |this, connection, cx| {
            if connection.read(cx).is_connected() {
                this.retract(DAEMON_GONE, cx);
            }
        });
        let subscription = cx.subscribe(&connection, |this, _, event: &ApiEvent, cx| {
            if let ApiEvent::Notice {
                level,
                code,
                message,
            } = event
            {
                if code == "spotify_pairing_done" {
                    this.retract("spotify_pairing", cx);
                    return;
                }
                let text = message.clone().unwrap_or_else(|| match i18n::t(code) {
                    // A code this build has no sentence for reads as a generic failure, not a raw key.
                    said if said == *code => i18n::t_with(
                        "error_code_internal",
                        &[("detail", code.replace('_', " ").into())],
                    ),
                    said => said,
                });
                let mut notice = Notice::new(*level, text);
                if code == "spotify_pairing" {
                    notice = notice.kind("spotify_pairing");
                }
                this.say(notice, cx);
            }
        });
        Self {
            history: Vec::new(),
            active_kinds: Vec::new(),
            unseen: 0,
            _subscriptions: vec![attached, subscription],
        }
    }

    /// Take back every notice of `kind`: out of the centre, and its toast off the screen.
    pub fn retract(&mut self, kind: &str, cx: &mut Context<Self>) {
        let (gone, kept): (Vec<Record>, Vec<Record>) = std::mem::take(&mut self.history)
            .into_iter()
            .partition(|record| record.kind.as_deref() == Some(kind));
        self.history = kept;
        let mut ids: Vec<SharedString> = gone.into_iter().map(|record| record.id).collect();
        let (tracked, remaining): (Vec<_>, Vec<_>) = std::mem::take(&mut self.active_kinds)
            .into_iter()
            .partition(|(entry_kind, _)| entry_kind.as_ref() == kind);
        self.active_kinds = remaining;
        for (_, id) in tracked {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return;
        }
        self.unseen = self.unseen.min(self.history.len());
        crate::notify(cx);
        cx.emit(Retracted(ids));
    }

    pub fn history(&self) -> &[Record] {
        &self.history
    }

    pub fn unseen(&self) -> usize {
        self.unseen
    }

    pub fn mark_seen(&mut self, cx: &mut Context<Self>) {
        if self.unseen > 0 {
            self.unseen = 0;
            crate::notify(cx);
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if !self.history.is_empty() || self.unseen > 0 {
            self.history.clear();
            self.unseen = 0;
            crate::notify(cx);
        }
    }

    pub fn dismiss(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.history.len();
        self.history.retain(|record| record.id != id);
        if self.history.len() != before {
            self.unseen = self.unseen.min(self.history.len());
            crate::notify(cx);
        }
    }

    /// Record it, then hand it to whoever draws toasts.
    pub fn say(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.record(&notice, cx);
        cx.emit(notice);
    }

    fn record(&mut self, notice: &Notice, cx: &mut Context<Self>) {
        let id = notice.id();
        if let Some(kind) = notice.kind.clone()
            && matches!(kind.as_ref(), DAEMON_GONE | "spotify_pairing")
            && !self
                .active_kinds
                .iter()
                .any(|(k, existing)| k == &kind && existing == &id)
        {
            self.active_kinds.push((kind, id.clone()));
        }
        let repeats = match self.history.iter().position(|record| record.id == id) {
            Some(index) => self.history.remove(index).repeats + 1,
            None => 1,
        };
        self.history.insert(
            0,
            Record {
                id,
                level: notice.level,
                message: notice.message.clone(),
                kind: notice.kind.clone(),
                repeats,
            },
        );
        self.history.truncate(HISTORY_MAX);
        self.unseen = (self.unseen + 1).min(self.history.len());
        crate::notify(cx);
    }

    pub fn info(message: impl Into<SharedString>, cx: &mut App) {
        Self::push(Notice::new(NoticeLevel::Info, message), cx);
    }

    pub fn error(message: impl Into<SharedString>, cx: &mut App) {
        Self::push(Notice::new(NoticeLevel::Error, message), cx);
    }

    /// Say why a daemon call failed, the way [`crate::human`] words it.
    pub fn failed(error: &api::ApiError, cx: &mut App) {
        Self::push(Notice::failure(error, crate::human(error)), cx);
    }

    /// An action that can be taken back for a few seconds, rather than confirmed beforehand.
    pub fn undo(
        message: impl Into<SharedString>,
        action: impl Fn(&mut App) + 'static,
        cx: &mut App,
    ) {
        let undo = Undo::new(i18n::t("undo"), action);
        Self::push(Notice::new(NoticeLevel::Info, message).with_undo(undo), cx);
    }

    /// Push a notice built elsewhere, from anywhere holding an `App`.
    pub fn push(notice: Notice, cx: &mut App) {
        Self::global(cx).update(cx, |this, cx| this.say(notice, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_sentence_is_the_same_notification() {
        let one = Notice::new(NoticeLevel::Error, "could not reach the daemon");
        let two = Notice::new(NoticeLevel::Info, "could not reach the daemon");
        let other = Notice::new(NoticeLevel::Error, "something else");
        assert_eq!(one.id(), two.id());
        assert_ne!(one.id(), other.id());
    }

    #[test]
    fn only_an_unreachable_daemon_is_kinded_for_retraction() {
        let gone = api::ApiError::new(api::ErrorCode::DaemonGone, "socket closed");
        let refused = api::ApiError::invalid_input("no");
        assert_eq!(
            Notice::failure(&gone, "x").kind.as_deref(),
            Some(DAEMON_GONE)
        );
        assert_eq!(Notice::failure(&refused, "x").kind, None);
    }
}
