//! The AirPlay target: one entry for this process's AirPlay output context.
//! Which speakers it reaches is chosen in the system picker, so the list holds
//! the context itself, named after the speakers it plays on.

use std::sync::Arc;

use api::{ApiError, OutputKind};
use player::airplay::{AirPlayContext, AirPlaySink, PREFIX};
use player::engine::{AudioSink, TargetLink};

use super::{Target, TargetBackend};

pub struct AirPlay {
    context: Arc<AirPlayContext>,
}

impl AirPlay {
    pub fn open() -> Option<Self> {
        AirPlayContext::open().map(|context| Self { context })
    }
}

#[async_trait::async_trait]
impl TargetBackend for AirPlay {
    fn prefix(&self) -> &'static str {
        PREFIX
    }

    fn label(&self) -> &'static str {
        "AirPlay"
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target {
            id: self.context.target_id(),
            name: self.context.route().name,
            kind: OutputKind::AirPlay,
            picker: Some(self.context.id().to_string()),
        }]
    }

    async fn connect(&self, id: &str, link: TargetLink) -> Result<Box<dyn AudioSink>, ApiError> {
        if id != self.context.target_id() {
            return Err(ApiError::not_found("no such AirPlay output"));
        }
        Ok(Box::new(AirPlaySink::new(self.context.clone(), link)))
    }
}
