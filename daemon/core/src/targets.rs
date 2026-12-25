//! Places away from this machine that the daemon's own player can send its
//! output to: a Cast receiver, an AirPlay speaker.
//!
//! A target is an output, not an integration: the queue, decoding, DSP and
//! gapless transitions stay in the engine, and the target only receives what
//! the engine mixes. Each backend finds its own devices and, once one is
//! chosen, hands the engine a sink that plays there. Frontends see targets in
//! `GetExternalDevices` (marked by `ExternalDevice::output`), pair one that asks
//! for a code with `PairExternalDevice`, choose one with `SelectExternalDevice`,
//! and read the one playing from `PlayerState.output`.

use std::sync::Arc;

use api::{ApiError, ExternalDevice, OutputKind};
use player::engine::{AudioSink, TargetLink};

use crate::CredentialStore;
use crate::session::SessionHandle;

mod airplay;
mod google_cast;

/// The backends this platform offers. AirPlay keeps its pairings in `credentials`.
pub fn local(credentials: CredentialStore) -> Targets {
    Targets::new(airplay(credentials).into_iter().chain(cast()).collect())
}

fn airplay(credentials: CredentialStore) -> Option<Arc<dyn TargetBackend>> {
    match airplay::AirPlay::start(credentials) {
        Ok(airplay) => Some(Arc::new(airplay)),
        Err(error) => {
            tracing::warn!(%error, "could not browse for AirPlay receivers");
            None
        }
    }
}

fn cast() -> Option<Arc<dyn TargetBackend>> {
    match google_cast::Cast::start() {
        Ok(cast) => Some(Arc::new(cast)),
        Err(error) => {
            tracing::warn!(%error, "could not browse for Cast receivers");
            None
        }
    }
}

/// One device a backend found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Starts with the backend's [`TargetBackend::prefix`].
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    /// See [`ExternalDevice::pairing`].
    pub pairing: bool,
}

#[async_trait::async_trait]
pub trait TargetBackend: Send + Sync {
    /// Every id this backend hands out starts with it, so a selection finds its backend.
    fn prefix(&self) -> &'static str;

    /// What the backend calls its devices, shown under each one's name.
    fn label(&self) -> &'static str;

    /// The devices found so far.
    fn targets(&self) -> Vec<Target>;

    /// Open a sink that plays on `id`. It reports a later loss through `link`.
    async fn connect(&self, id: &str, link: TargetLink) -> Result<Box<dyn AudioSink>, ApiError>;

    /// With no `code`, have `id` show a pairing code; with one, finish that pairing.
    async fn pair(&self, _id: &str, _code: Option<String>) -> Result<(), ApiError> {
        Err(ApiError::unsupported(format!(
            "{} devices play without pairing",
            self.label()
        )))
    }
}

#[derive(Clone, Default)]
pub struct Targets {
    backends: Arc<Vec<Arc<dyn TargetBackend>>>,
}

impl Targets {
    pub fn new(backends: Vec<Arc<dyn TargetBackend>>) -> Self {
        Self {
            backends: Arc::new(backends),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.backends.is_empty()
    }

    fn backend(&self, id: &str) -> Option<&Arc<dyn TargetBackend>> {
        self.backends
            .iter()
            .find(|backend| id.starts_with(backend.prefix()))
    }

    pub fn owns(&self, id: &str) -> bool {
        self.backend(id).is_some()
    }

    /// Every target found, with the one `playing_on` (a route id) marked active.
    pub fn devices(&self, playing_on: Option<&str>) -> Vec<ExternalDevice> {
        self.backends
            .iter()
            .flat_map(|backend| {
                backend
                    .targets()
                    .into_iter()
                    .map(move |target| ExternalDevice {
                        active: playing_on == Some(target.id.as_str()),
                        id: target.id,
                        name: target.name,
                        kind: backend.label().to_string(),
                        icon: api::schema::Icon::default(),
                        output: Some(target.kind),
                        pairing: target.pairing,
                    })
            })
            .collect()
    }

    /// Whether the player sends its output to one of these targets now.
    pub fn playing(&self, session: &SessionHandle) -> bool {
        session
            .state()
            .output
            .is_some_and(|route| self.owns(&route.id))
    }

    /// Connect to `id` and play on it, unless a pick after `link`'s overtook it.
    pub async fn select(
        &self,
        session: &SessionHandle,
        id: &str,
        link: TargetLink,
    ) -> Result<(), ApiError> {
        let backend = self
            .backend(id)
            .ok_or_else(|| ApiError::not_found("no such playback target"))?;
        let sink = backend.connect(id, link.clone()).await?;
        session.play_on(link, sink);
        Ok(())
    }

    /// See [`TargetBackend::pair`].
    pub async fn pair(&self, id: &str, code: Option<String>) -> Result<(), ApiError> {
        self.backend(id)
            .ok_or_else(|| ApiError::not_found("no such playback target"))?
            .pair(id, code)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Found(Vec<Target>);

    #[async_trait::async_trait]
    impl TargetBackend for Found {
        fn prefix(&self) -> &'static str {
            "cast:"
        }

        fn label(&self) -> &'static str {
            "Google Cast"
        }

        fn targets(&self) -> Vec<Target> {
            self.0.clone()
        }

        async fn connect(
            &self,
            _id: &str,
            _link: TargetLink,
        ) -> Result<Box<dyn AudioSink>, ApiError> {
            Ok(Box::new(player::engine::NullSink::default()))
        }
    }

    #[test]
    fn targets_are_listed_with_their_kind_and_the_playing_one_active() {
        let targets = Targets::new(vec![Arc::new(Found(vec![
            Target {
                id: "cast:tv".into(),
                name: "Living Room TV".into(),
                kind: OutputKind::Cast,
                pairing: false,
            },
            Target {
                id: "cast:kitchen".into(),
                name: "Kitchen".into(),
                kind: OutputKind::Cast,
                pairing: false,
            },
        ]))]);

        let devices = targets.devices(Some("cast:kitchen"));

        assert_eq!(devices.len(), 2);
        assert!(
            devices
                .iter()
                .all(|device| device.kind == "Google Cast"
                    && device.output == Some(OutputKind::Cast))
        );
        let active: Vec<_> = devices
            .iter()
            .filter(|device| device.active)
            .map(|device| device.name.as_str())
            .collect();
        assert_eq!(active, ["Kitchen"]);
        assert!(targets.owns("cast:tv"));
        assert!(!targets.owns("hub:laptop"));
    }
}
