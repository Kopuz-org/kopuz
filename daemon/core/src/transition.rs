//! A plugin's plan for going from one track into the next, as the daemon
//! hands it on: the curves each deck follows, sampled at a fixed step. The
//! engine plays it; this side only asks for it in time and passes it along.

use std::time::Duration;

/// How long before a transition starts its plan is asked for.
pub const ASK_BEFORE: Duration = Duration::from_secs(10);

/// A plan that arrives closer than this to the transition is too late to use.
pub const LATEST_BEFORE: Duration = Duration::from_secs(3);

/// Where the three equalizer bands sit, in Hz, and the mid band's Q.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bands {
    pub high_hz: f32,
    pub mid_hz: f32,
    pub mid_q: f32,
    pub bass_hz: f32,
}

/// One deck's curves, each sampled every [`TransitionPlan::step`] seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct DeckCurves {
    /// Linear gain.
    pub volume: Vec<f32>,
    /// Playback rate.
    pub speed: Vec<f32>,
    pub high_db: Vec<f32>,
    pub mid_db: Vec<f32>,
    pub bass_db: Vec<f32>,
    pub highpass_hz: Option<Vec<f32>>,
}

/// How to go from one track into the next, in seconds. Already checked to be
/// whole (see `plugin_host::transition::check`); whether it mixes well is the
/// engine's to judge.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionPlan {
    /// Into the outgoing track.
    pub start: f64,
    pub length: f64,
    /// Into the incoming track.
    pub entry: f64,
    pub step: f64,
    pub bands: Bands,
    pub outgoing: DeckCurves,
    pub incoming: DeckCurves,
}

impl From<plugin_host::wit::DeckCurves> for DeckCurves {
    fn from(curves: plugin_host::wit::DeckCurves) -> Self {
        Self {
            volume: curves.volume,
            speed: curves.speed,
            high_db: curves.high_db,
            mid_db: curves.mid_db,
            bass_db: curves.bass_db,
            highpass_hz: curves.highpass_hz,
        }
    }
}

impl From<plugin_host::wit::TransitionPlan> for TransitionPlan {
    fn from(plan: plugin_host::wit::TransitionPlan) -> Self {
        Self {
            start: plan.start,
            length: plan.length,
            entry: plan.entry,
            step: plan.step,
            bands: Bands {
                high_hz: plan.bands.high_hz,
                mid_hz: plan.bands.mid_hz,
                mid_q: plan.bands.mid_q,
                bass_hz: plan.bands.bass_hz,
            },
            outgoing: plan.outgoing.into(),
            incoming: plan.incoming.into(),
        }
    }
}

/// What the transition plugins answered for a pair: the plan to use now, and
/// how long until they should be asked again for a better one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransitionAnswer {
    pub plan: Option<TransitionPlan>,
    pub again: Option<Duration>,
}
