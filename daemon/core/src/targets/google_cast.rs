//! Google Cast receivers on the LAN as targets.

use api::{ApiError, OutputKind};
use cast::{CastSink, Discovery, PREFIX};
use player::engine::{AudioSink, TargetLink};

use super::{Target, TargetBackend};

pub struct Cast {
    discovery: Discovery,
}

impl Cast {
    pub fn start() -> Result<Self, String> {
        Discovery::start().map(|discovery| Self { discovery })
    }
}

#[async_trait::async_trait]
impl TargetBackend for Cast {
    fn prefix(&self) -> &'static str {
        PREFIX
    }

    fn label(&self) -> &'static str {
        "Google Cast"
    }

    fn targets(&self) -> Vec<Target> {
        self.discovery
            .devices()
            .into_iter()
            .map(|device| Target {
                id: format!("{PREFIX}{}", device.id),
                name: device.name,
                kind: OutputKind::Cast,
                pairing: false,
            })
            .collect()
    }

    async fn connect(&self, id: &str, link: TargetLink) -> Result<Box<dyn AudioSink>, ApiError> {
        let device = id
            .strip_prefix(PREFIX)
            .and_then(|id| self.discovery.find(id))
            .ok_or_else(|| ApiError::not_found("that Cast receiver is no longer on the network"))?;
        let sink = CastSink::connect(&device, link, id.to_string())
            .await
            .map_err(|reason| {
                ApiError::internal(format!("could not cast to {}: {reason}", device.name))
            })?;
        Ok(Box::new(sink))
    }
}
