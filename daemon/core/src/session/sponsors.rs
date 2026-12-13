//! SponsorBlock follows the audible track, including while its successor preloads.
use super::*;
use api::SponsorSegment;
use futures_util::future::BoxFuture;

#[derive(Default)]
pub(super) struct Sponsors {
    token: u64,
    lookup: Option<BoxFuture<'static, Result<Vec<SponsorSegment>, ApiError>>>,
    segments: Vec<SponsorSegment>,
    duration_ms: u64,
    wake: Option<tokio::time::Instant>,
}

impl Sponsors {
    pub(super) fn follow(&mut self, session: &Session) {
        let token = if session.settings.playback.skip_sponsors
            && session.external.is_none()
            && !session.offline.offline_mode()
            && (!session.intent.is_loading() || session.pending_transition.is_some())
        {
            session.visible_token()
        } else {
            0
        };
        if token != self.token {
            // Dropping the future cancels a stale lookup, including on opt-out.
            *self = Self {
                token,
                ..Self::default()
            };
            if token != 0
                && let Some(track) = session.model.current_track()
                && track.id.service() == Some(config::MusicService::YtMusic)
                && track.duration != 0
                && track.duration != u64::MAX
            {
                self.duration_ms = track.duration.saturating_mul(1000);
                let id = track.id.key().into_owned();
                self.lookup = Some(Box::pin(async move {
                    crate::sponsorblock::lookup_video(&id).await
                }));
            }
        }
        // Recompute after seeks and speed changes. The engine's own position events
        // are a second apart, long enough to miss a short segment.
        self.wake = None;
        if !self.segments.is_empty() && session.player.session_token() == self.token {
            let ms = session.displayed_position().as_millis() as u64;
            self.wake = self
                .segments
                .iter()
                .find(|s| {
                    s.end_ms > ms.saturating_add(150)
                        && s.end_ms <= self.duration_ms.saturating_add(500)
                })
                .map(|s| {
                    let delay =
                        s.start_ms.saturating_sub(ms) as f64 / f64::from(session.speed.max(0.5));
                    tokio::time::Instant::now() + Duration::from_millis((delay as u64).max(10))
                });
        }
    }

    pub(super) async fn ready(&mut self) {
        if let Some(lookup) = &mut self.lookup {
            match lookup.await {
                Ok(segments) => self.segments = segments,
                Err(error) => tracing::debug!(%error, "SponsorBlock lookup failed"),
            }
            self.lookup = None;
        } else if let Some(wake) = self.wake {
            tokio::time::sleep_until(wake).await;
        } else {
            std::future::pending().await
        }
    }

    pub(super) fn skip(&mut self, session: &mut Session, state_tx: &watch::Sender<PlayerState>) {
        if session.player.session_token() != self.token || session.offline.offline_mode() {
            return;
        }
        let position_ms = session.displayed_position().as_millis() as u64;
        if let Some(end_ms) = self.take_target(position_ms) {
            // The engine can switch tracks between reading the position and applying the seek.
            session.revert_transition();
            session
                .player
                .seek_for_session(Duration::from_millis(end_ms), self.token);
            session.armed_transition = None;
            session.publish_position_anchor(
                state_tx,
                Some(self.token),
                Some(Duration::from_millis(end_ms)),
                true,
            );
        }
    }

    fn take_target(&mut self, ms: u64) -> Option<u64> {
        let i = self.segments.iter().position(|s| {
            s.start_ms <= ms
                && ms.saturating_add(150) < s.end_ms
                && s.end_ms <= self.duration_ms.saturating_add(500)
        })?;
        // A listener can deliberately seek back into a segment already skipped.
        Some(self.segments.remove(i).end_ms.min(self.duration_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sponsor_lookup_survives_other_session_events() {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut sponsors = Sponsors {
            duration_ms: 10_000,
            lookup: Some(Box::pin(async move { Ok(rx.await.unwrap()) })),
            ..Default::default()
        };
        assert!(futures_util::poll!(Box::pin(sponsors.ready())).is_pending());
        tx.send(vec![SponsorSegment {
            start_ms: 0,
            end_ms: 1500,
        }])
        .unwrap();
        sponsors.ready().await;
        assert_eq!(sponsors.take_target(50), Some(1500));
    }

    #[test]
    fn sponsor_skip_is_bounded_and_only_fires_once() {
        let mut sponsors = Sponsors {
            duration_ms: 20_000,
            segments: vec![
                SponsorSegment {
                    start_ms: 5_000,
                    end_ms: 8_000,
                },
                SponsorSegment {
                    start_ms: 9_000,
                    end_ms: 21_000,
                },
                SponsorSegment {
                    start_ms: 19_000,
                    end_ms: 20_350,
                },
            ],
            ..Default::default()
        };
        assert_eq!(sponsors.take_target(4999), None);
        assert_eq!(sponsors.take_target(7900), None);
        assert_eq!(sponsors.take_target(5000), Some(8000));
        assert_eq!(sponsors.take_target(6000), None);
        assert_eq!(sponsors.take_target(9000), None);
        assert_eq!(sponsors.take_target(19_000), Some(20_000));
    }
}
