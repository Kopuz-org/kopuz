//! Planned mixes: what a transition plugin plans for the track that plays and
//! the one after it, asked off the actor and kept per pair.
//!
//! ```text
//!  track starts ─▶ prefetch_mix ─▶ plugin_transition task ─▶ SessionCmd::MixPlanned
//!  files on disk ─▶ prefetch_mix (once more)                   │ kept per (from, to)
//!  again elapsed ─▶ MixAskAgain ─▶ prefetch_mix                │ a later plan replaces it
//!  Position ─▶ try_arm_mix: plan_outgoing(A) + start_load(B, mix)
//!          └─▶ no plan: the crossfade window as before
//! ```
//! A pair is asked once its tracks are known, again once both are files on
//! disk when a plugin reads audio, and again whenever the plugins ask to be,
//! until the mix is under way.

use std::collections::{HashMap, HashSet, VecDeque};

use player::engine::IncomingMix;

use super::smart_fade::{self, PlannedMix};
use super::*;
use crate::transition::{TransitionAnswer, TransitionPlan};

/// Pairs whose answer is kept, oldest out first.
const PLAN_ENTRIES: usize = 64;

/// The outgoing and the incoming track key.
pub(super) type Pair = (String, String);

/// The incoming deck on its way into `start_load`.
pub(super) struct StagedMix {
    pub key: String,
    pub entry: Duration,
    pub length: Duration,
    pub deck: player::engine::DeckMix,
}

#[derive(Default)]
pub(super) struct MixPlans {
    /// `None` for a pair no plugin planned, or whose plan the engine cannot play.
    plans: HashMap<Pair, Option<PlannedMix>>,
    order: VecDeque<Pair>,
    asking: HashSet<Pair>,
    /// Pairs to ask once more, though they have an answer.
    again: HashSet<Pair>,
    /// Pairs asked before both tracks were on disk; asked again once they are.
    blind: HashSet<Pair>,
    /// Counts the plugin changes, so an answer from before one is not kept.
    revision: u64,
    /// The session whose plan the engine will not play.
    pub missed: Option<u64>,
    /// The session whose plan came too late; a replacement in time lifts it.
    pub late: Option<u64>,
    pub staged: Option<StagedMix>,
    /// The incoming deck of the load with this token.
    pub incoming: Option<(u64, IncomingMix)>,
    /// The load carrying a mix and the session whose plan it answers, until it settles.
    pub loading: Option<(u64, u64)>,
}

impl MixPlans {
    pub fn plan(&self, pair: &Pair) -> Option<&PlannedMix> {
        self.plans.get(pair)?.as_ref()
    }

    /// The staged deck, when it is for the track with `key`.
    pub fn take_staged(&mut self, key: &str) -> Option<StagedMix> {
        self.staged.take().filter(|staged| staged.key == key)
    }

    /// The incoming deck, when it belongs to the load with `token`.
    pub fn take_incoming(&mut self, token: u64) -> Option<IncomingMix> {
        let (owner, _) = self.incoming.as_ref()?;
        if *owner != token {
            return None;
        }
        self.incoming.take().map(|(_, mix)| mix)
    }

    /// The session whose plan the load with `token` answers; clears it.
    pub fn settle(&mut self, token: u64) -> Option<u64> {
        let (owner, from_token) = self.loading?;
        if owner != token {
            return None;
        }
        self.loading = None;
        Some(from_token)
    }

    /// Forget every answer and ask: the plugins that plan are not the ones that did.
    fn invalidate(&mut self) {
        self.revision += 1;
        self.plans.clear();
        self.order.clear();
        self.asking.clear();
        self.again.clear();
        self.blind.clear();
    }

    fn should_ask(&self, pair: &Pair) -> bool {
        let answered = self.plans.contains_key(pair) && !self.again.contains(pair);
        !answered && !self.asking.contains(pair)
    }

    /// Whether a mix is on its way into the next track, past replacing its plan.
    fn under_way(&self) -> bool {
        self.loading.is_some() || self.staged.is_some() || self.incoming.is_some()
    }

    fn remember(&mut self, pair: Pair, plan: Option<PlannedMix>) {
        self.order.retain(|held| *held != pair);
        self.order.push_back(pair.clone());
        self.plans.insert(pair, plan);
        while self.order.len() > PLAN_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.plans.remove(&oldest);
            }
        }
    }
}

/// A plugin's plan the engine can play; one it cannot is logged and dropped.
fn playable(plan: Option<TransitionPlan>) -> Option<PlannedMix> {
    match smart_fade::planned_mix(&plan?) {
        Ok(mix) => Some(mix),
        Err(error) => {
            tracing::debug!(%error, "the planned mix cannot play");
            None
        }
    }
}

/// Track keys are what plugins know songs by.
fn pair_of(current: &Track, next: &Track) -> Pair {
    (current.id.key().into_owned(), next.id.key().into_owned())
}

impl Session {
    /// The next queue position and the pair a smart crossfade into it would mix.
    /// Radio and an album that carries on are never mixed.
    pub(super) fn mix_pair(&mut self) -> Option<(usize, Pair)> {
        if !self.settings.playback.smart_crossfade || self.settings.playback.crossfade_seconds == 0
        {
            return None;
        }
        let idx = self.peek_next_index()?;
        let current = self.model.current_track()?;
        let next = self.model.track_at(idx)?;
        let radio = |track: &Track| track.duration == u64::MAX;
        if radio(current) || radio(next) || smart_fade::continues_album(current, next) {
            return None;
        }
        Some((idx, pair_of(current, next)))
    }

    /// Ask the transition plugins about the pair as soon as both tracks are
    /// known, well before `ASK_BEFORE`, so a slow plugin is not cut short;
    /// once more when its files land, and whenever the plugins asked to be.
    pub(super) fn prefetch_mix(&mut self) {
        let Some((idx, pair)) = self.mix_pair() else {
            return;
        };
        if self.mixes.under_way() {
            return;
        }
        let files = self.mix_files_ready(idx);
        self.mixes.blind.retain(|blind| *blind == pair);
        if files && self.mixes.blind.remove(&pair) {
            self.mixes.again.insert(pair.clone());
        }
        if !self.mixes.should_ask(&pair) {
            return;
        }

        if !files {
            self.mixes.blind.insert(pair.clone());
        }
        self.mixes.again.remove(&pair);
        self.mixes.asking.insert(pair.clone());
        let token = self.intent.token();
        let revision = self.mixes.revision;
        let tx = self.cmd_tx.clone();
        let materializer = self.materializer.clone();
        tokio::spawn(async move {
            let answer = materializer.plugin_transition(&pair.0, &pair.1).await;
            let _ = tx.send(SessionCmd::MixPlanned {
                token,
                revision,
                pair,
                answer: Box::new(answer),
            });
        });
    }

    /// Pass `event` on; a plugin change also drops the plans its old answers made.
    pub(super) fn relay(&mut self, event: ApiEvent) {
        let plugins = ApiEvent::LibraryInvalidated {
            table: api::Table::Plugins,
        };
        if event == plugins {
            self.plugins_changed();
        }
        self.emit(event);
    }

    /// The plugins changed: drop what they planned and ask the next pair afresh.
    pub(super) fn plugins_changed(&mut self) {
        self.mixes.invalidate();
        self.prefetch_mix();
    }

    /// The plugins' ask-again for `pair` is due: ask, unless the mix is
    /// under way or the pair is no longer next.
    pub(super) fn ask_mix_again(&mut self, pair: Pair) {
        if self.mix_pair().is_none_or(|(_, next)| next != pair) {
            return;
        }
        self.mixes.again.insert(pair);
        self.prefetch_mix();
    }

    /// Keep the plan, replacing an earlier one unless the mix is under way,
    /// schedule the ask-again, and arm at once when the track it is for
    /// already plays.
    pub(super) fn handle_mix_planned(
        &mut self,
        token: u64,
        revision: u64,
        pair: Pair,
        answer: TransitionAnswer,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        if revision != self.mixes.revision {
            return;
        }
        self.mixes.asking.remove(&pair);
        if self.mixes.under_way() {
            return;
        }
        if let Some(again) = answer.again {
            let tx = self.cmd_tx.clone();
            let pair = pair.clone();
            tokio::spawn(async move {
                tokio::time::sleep(again).await;
                let _ = tx.send(SessionCmd::MixAskAgain { pair });
            });
        }
        let plan = playable(answer.plan);
        if plan.is_some() {
            self.mixes.late = None;
        }
        self.mixes.remember(pair.clone(), plan);
        // An ask that came in during the call was held back; ask now.
        if self.mixes.again.contains(&pair) {
            self.prefetch_mix();
        }

        if token != self.intent.token() {
            return;
        }
        let position = self.player.get_position();
        if self.try_arm_mix(position) {
            self.publish(state_tx, false);
        }
    }

    /// The engine would not mix the load with `token` and started nothing:
    /// the outgoing track plays on and its crossfade window takes over. One
    /// that ended meanwhile has moved the queue on, so the next track starts
    /// as an ordinary load.
    pub(super) fn mix_refused(&mut self, token: u64) -> bool {
        self.mixes.settle(token);
        let PlaybackIntent::Loading { from_token, .. } = self.intent else {
            return false;
        };
        if self.intent.token() != token {
            return false;
        }
        if self.phase == ApiPhase::Ended {
            tracing::debug!(token, "the engine refused the mix of an ended track");
            self.pending_transition = None;
            // Not `idx`: a removal since the load began moved the track.
            self.start_load(self.model.current_position(), false);
            return true;
        }
        tracing::debug!(token, "the engine refused the planned mix");
        self.mixes.missed = Some(from_token);
        self.pending_transition = None;
        self.set_intent(PlaybackIntent::Committed { token: from_token });
        true
    }

    /// A load carrying a mix that will not come: drop the plan that waits for it.
    pub(super) fn drop_mix_plan(&mut self, token: u64) {
        let Some(from_token) = self.mixes.settle(token) else {
            return;
        };
        self.player.cancel_plan(from_token);
        self.mixes.missed = Some(from_token);
    }
}
