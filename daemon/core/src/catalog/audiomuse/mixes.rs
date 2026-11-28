//! AudioMuse-AI's plans for the transition into the next song, asked in the
//! background so a plugin never waits on the server.
//!
//! ```text
//! plugin: transition(a, b) ─▶ known?  ─▶ ready / unavailable
//!                            pending? ─▶ pending
//!                            new pair ─▶ drop the pending one, ask the server ─▶ pending
//!   task: fade points ─▶ transition ─▶ tempos ─▶ known
//! ```
//! The server downloads and analyses both songs, which takes up to 90 s, so
//! only the pair asked last is fetched.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use server::audiomuse::{AudioMuse, AudioMuseError, Score, TransitionPlan};
use tokio::task::JoinHandle;

use crate::CatalogService;

/// Finished pairs kept, oldest out first.
const KEPT_PAIRS: usize = 16;
/// Tempos kept, oldest out first.
const KEPT_TEMPOS: usize = 256;

type Pair = (String, String);

/// Where a pair stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PlannedMix {
    Ready(Arc<TransitionPlan>),
    Pending,
    Unavailable,
}

#[derive(Default)]
struct State {
    pending: Option<(Pair, JoinHandle<()>)>,
    known: VecDeque<(Pair, Option<Arc<TransitionPlan>>)>,
    tempos: HashMap<String, f32>,
    tempo_order: VecDeque<String>,
}

impl State {
    fn known(&self, pair: &Pair) -> Option<PlannedMix> {
        let (_, plan) = self.known.iter().find(|(held, _)| held == pair)?;
        Some(match plan {
            Some(plan) => PlannedMix::Ready(Arc::clone(plan)),
            None => PlannedMix::Unavailable,
        })
    }

    fn finish(&mut self, pair: Pair, plan: Option<TransitionPlan>, tempos: Vec<(String, f32)>) {
        if self.pending.as_ref().is_some_and(|(held, _)| *held == pair) {
            self.pending = None;
        }
        self.known.retain(|(held, _)| *held != pair);
        self.known.push_back((pair, plan.map(Arc::new)));
        while self.known.len() > KEPT_PAIRS {
            self.known.pop_front();
        }

        for (key, tempo) in tempos {
            self.tempo_order.retain(|held| *held != key);
            self.tempo_order.push_back(key.clone());
            self.tempos.insert(key, tempo);
        }
        while self.tempo_order.len() > KEPT_TEMPOS {
            if let Some(oldest) = self.tempo_order.pop_front() {
                self.tempos.remove(&oldest);
            }
        }
    }
}

/// The background asks and what they found.
#[derive(Default)]
pub(crate) struct Mixes {
    state: Arc<Mutex<State>>,
}

impl Mixes {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The plan AudioMuse-AI makes within the songs' fade points; none when a
/// song has no points (it does not know it) or there is no room.
async fn plan_of(client: &AudioMuse, from: &str, to: &str) -> Option<TransitionPlan> {
    let ids = [from.to_string(), to.to_string()];
    let points = match client.smart_fade_points(&ids).await {
        Ok(points) => points,
        Err(error) => {
            tracing::info!(%error, "AudioMuse-AI has no fade points for the next mix");
            return None;
        }
    };
    let point = |id: &str| points.iter().find(|point| point.id == id);
    let out = point(from).and_then(|point| point.fade_out)?;
    let r#in = point(to).and_then(|point| point.fade_in)?;

    match client.transition(from, to, out, r#in).await {
        Ok(plan) => Some(plan),
        Err(error) => {
            tracing::info!(%error, "AudioMuse-AI planned no transition for the next mix");
            None
        }
    }
}

fn tempo(score: Result<Option<Score>, AudioMuseError>) -> Option<f32> {
    score.ok().flatten()?.tempo.filter(|tempo| *tempo > 0.0)
}

impl CatalogService {
    /// Where AudioMuse-AI's plan for `from` into `to` stands; asks the
    /// server the first time, dropping the pair still pending before.
    pub(crate) fn audiomuse_mix(&self, from: &str, to: &str) -> PlannedMix {
        let pair = (from.to_string(), to.to_string());
        let mut state = self.mixes.lock();
        if let Some(found) = state.known(&pair) {
            return found;
        }
        if state
            .pending
            .as_ref()
            .is_some_and(|(held, _)| *held == pair)
        {
            return PlannedMix::Pending;
        }
        let Ok(client) = self.audiomuse() else {
            return PlannedMix::Unavailable;
        };

        if let Some((_, dropped)) = state.pending.take() {
            dropped.abort();
        }
        let shared = Arc::clone(&self.mixes.state);
        let asked = pair.clone();
        let task = tokio::spawn(async move {
            let (from, to) = (&asked.0, &asked.1);
            let (plan, from_score, to_score) = tokio::join!(
                plan_of(&client, from, to),
                client.score(from),
                client.score(to)
            );
            let tempos: Vec<(String, f32)> = [(from, from_score), (to, to_score)]
                .into_iter()
                .filter_map(|(key, score)| Some((key.clone(), tempo(score)?)))
                .collect();
            shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .finish(asked.clone(), plan, tempos);
        });
        state.pending = Some((pair, task));
        PlannedMix::Pending
    }

    /// The tempos AudioMuse-AI measured for the songs of the pairs asked.
    pub(crate) fn audiomuse_tempos(&self, keys: &[String]) -> Vec<Option<f32>> {
        let state = self.mixes.lock();
        keys.iter()
            .map(|key| state.tempos.get(key).copied())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(from: &str, to: &str) -> Pair {
        (from.into(), to.into())
    }

    #[test]
    fn a_finished_pair_is_known_and_the_oldest_go() {
        let mut state = State::default();
        state.finish(pair("a", "b"), None, vec![("a".into(), 120.)]);
        assert_eq!(state.known(&pair("a", "b")), Some(PlannedMix::Unavailable));
        assert_eq!(state.tempos.get("a"), Some(&120.));

        for at in 0..KEPT_PAIRS {
            state.finish(pair(&at.to_string(), "x"), None, vec![]);
        }
        assert_eq!(state.known(&pair("a", "b")), None);
        assert_eq!(state.known.len(), KEPT_PAIRS);
    }

    #[tokio::test]
    async fn finishing_the_pending_pair_clears_it() {
        let mut state = State {
            pending: Some((pair("a", "b"), tokio::spawn(async {}))),
            ..State::default()
        };
        state.finish(pair("c", "d"), None, vec![]);
        assert!(state.pending.is_some(), "another pair leaves it");
        state.finish(pair("a", "b"), None, vec![]);
        assert!(state.pending.is_none());
    }
}
