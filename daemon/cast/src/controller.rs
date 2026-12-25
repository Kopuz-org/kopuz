//! The sender's side of a cast, as a state machine with no I/O: messages in, messages and events out.

use crate::message::{Application, Incoming, MEDIA_RECEIVER, MediaStatus, Out, PLATFORM, parse};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Launching,
    Loading,
    Playing,
    Over,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    /// The media app took the stream: it answered the load with a media session of its own.
    Started,
    /// How far into the stream the receiver has played.
    Position(f64),
    /// Someone paused (`true`) or resumed the receiver from its own remote or another sender.
    Held(bool),
    Lost(String),
}

pub(crate) struct Controller {
    url: String,
    content_type: &'static str,
    phase: Phase,
    app: Option<Application>,
    /// The media session our load opened; any other is media another sender loaded over it.
    media_session: Option<i64>,
    load_request: Option<i64>,
    held: bool,
    next_request: i64,
}

impl Controller {
    pub(crate) fn new(url: String, content_type: &'static str) -> Self {
        Self {
            url,
            content_type,
            phase: Phase::Launching,
            app: None,
            media_session: None,
            load_request: None,
            held: false,
            next_request: 1,
        }
    }

    fn request(&mut self) -> i64 {
        self.next_request += 1;
        self.next_request
    }

    pub(crate) fn start(&mut self) -> Vec<Out> {
        vec![Out::connect(PLATFORM), Out::launch(self.request())]
    }

    pub(crate) fn receive(
        &mut self,
        source: &str,
        namespace: &str,
        payload: &str,
    ) -> (Vec<Out>, Option<Event>) {
        if self.phase == Phase::Over {
            return (Vec::new(), None);
        }
        match parse(namespace, payload) {
            Incoming::Ping => (vec![Out::pong(source)], None),
            Incoming::Close => self.lose("the receiver closed the connection"),
            Incoming::Refused(reason) => {
                self.lose(&format!("the receiver refused to play ({reason})"))
            }
            Incoming::Receiver(apps) => self.apps(apps),
            Incoming::Media(request, statuses) => self.media(request, statuses),
            Incoming::Other => (Vec::new(), None),
        }
    }

    fn apps(&mut self, apps: Vec<Application>) -> (Vec<Out>, Option<Event>) {
        match &self.app {
            None => {
                let Some(app) = apps.into_iter().find(|app| app.app_id == MEDIA_RECEIVER) else {
                    return (Vec::new(), None);
                };
                let request = self.request();
                self.load_request = Some(request);
                let load = Out::load(request, &app, &self.url, self.content_type);
                let out = vec![Out::connect(&app.transport_id), load];
                self.app = Some(app);
                self.phase = Phase::Loading;
                (out, None)
            }
            // Someone stopped the cast from the TV or another sender, or cast something else over it.
            Some(ours) if !apps.iter().any(|app| app.session_id == ours.session_id) => {
                self.lose("another sender took over the receiver")
            }
            Some(_) => (Vec::new(), None),
        }
    }

    /// Whether a status is the media app's answer to our load: a status naming its media must
    /// name our stream, and one that does not must reply to the load request itself.
    fn answers_load(&self, request: i64, status: &MediaStatus) -> bool {
        match &status.media {
            Some(media) => media.content_id == self.url,
            None => self.load_request == Some(request),
        }
    }

    fn media(&mut self, request: i64, mut statuses: Vec<MediaStatus>) -> (Vec<Out>, Option<Event>) {
        let ours = statuses.iter().position(|status| match self.media_session {
            Some(session) => status.media_session_id == session,
            None => self.answers_load(request, status),
        });
        let status = match ours {
            Some(index) => statuses.swap_remove(index),
            // Until our load is answered, other media is what someone left on the receiver.
            None if self.media_session.is_none() => {
                return (Vec::new(), None);
            }
            None if statuses.is_empty() => {
                return if self.phase == Phase::Playing {
                    self.lose("the receiver cleared its media session")
                } else {
                    (Vec::new(), None)
                };
            }
            None => return self.lose("another sender loaded media on the receiver"),
        };
        if status.player_state == "IDLE" {
            return match status.idle_reason.as_deref() {
                Some("ERROR") => self.lose("the receiver could not play the stream"),
                Some(_) if self.phase == Phase::Playing => {
                    self.lose("playback on the receiver stopped")
                }
                _ => (Vec::new(), None),
            };
        }
        if self.phase == Phase::Loading {
            self.phase = Phase::Playing;
            self.media_session = Some(status.media_session_id);
            return (Vec::new(), Some(Event::Started));
        }
        let held = status.player_state == "PAUSED";
        if held != self.held {
            self.held = held;
            return (Vec::new(), Some(Event::Held(held)));
        }
        (Vec::new(), Some(Event::Position(status.current_time)))
    }

    fn lose(&mut self, reason: &str) -> (Vec<Out>, Option<Event>) {
        self.phase = Phase::Over;
        (Vec::new(), Some(Event::Lost(reason.to_string())))
    }

    /// Ask where the receiver is in the stream.
    pub(crate) fn poll(&mut self) -> Vec<Out> {
        match (self.app.clone(), self.media_session) {
            (Some(app), Some(session)) if self.phase != Phase::Over => {
                vec![Out::media_status(self.request(), &app, session)]
            }
            _ => Vec::new(),
        }
    }

    /// The player resumed here. A receiver paused from its own controls stays paused until told to play.
    pub(crate) fn resume(&mut self) -> Vec<Out> {
        match (self.app.clone(), self.media_session) {
            (Some(app), Some(session)) if self.held && self.phase == Phase::Playing => {
                vec![Out::play(self.request(), &app, session)]
            }
            _ => Vec::new(),
        }
    }

    /// End the cast: the receiver closes the media app and goes back to its idle screen.
    pub(crate) fn stop(&mut self) -> Vec<Out> {
        self.phase = Phase::Over;
        let mut out = Vec::new();
        if let Some(app) = self.app.take() {
            out.push(Out::stop(self.request(), &app.session_id));
            out.push(Out::close(&app.transport_id));
        }
        out.push(Out::close(PLATFORM));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{CONNECTION, HEARTBEAT, MEDIA, RECEIVER};

    const STATUS: &str = r#"{"type":"RECEIVER_STATUS","requestId":2,"status":{"applications":[{"appId":"CC1AD845","sessionId":"S1","transportId":"web-7"}]}}"#;

    fn launched() -> Controller {
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav");
        controller.start();
        controller.receive(PLATFORM, RECEIVER, STATUS);
        controller
    }

    fn types(out: &[Out]) -> Vec<(&str, &str)> {
        out.iter()
            .map(|out| {
                (
                    out.destination.as_str(),
                    out.payload["type"].as_str().unwrap_or_default(),
                )
            })
            .collect()
    }

    #[test]
    fn it_connects_and_launches_the_media_receiver() {
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav");
        let out = controller.start();
        assert_eq!(types(&out), [(PLATFORM, "CONNECT"), (PLATFORM, "LAUNCH")]);
        assert_eq!(out[1].payload["appId"], MEDIA_RECEIVER);
    }

    #[test]
    fn once_the_app_runs_it_loads_the_stream_on_its_transport() {
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav");
        controller.start();
        let idle = r#"{"type":"RECEIVER_STATUS","requestId":1,"status":{"applications":[{"appId":"E8C28D3C","sessionId":"B","transportId":"backdrop"}]}}"#;
        assert_eq!(
            controller.receive(PLATFORM, RECEIVER, idle),
            (Vec::new(), None)
        );

        let (out, event) = controller.receive(PLATFORM, RECEIVER, STATUS);
        assert_eq!(event, None, "nothing has played until the load is answered");
        assert_eq!(types(&out), [("web-7", "CONNECT"), ("web-7", "LOAD")]);
        assert_eq!(out[1].payload["media"]["contentId"], "http://h/s.wav");
    }

    #[test]
    fn a_ping_is_answered_on_the_connection_it_came_from() {
        let mut controller = launched();
        let (out, event) = controller.receive("web-7", HEARTBEAT, r#"{"type":"PING"}"#);
        assert_eq!(types(&out), [("web-7", "PONG")]);
        assert_eq!(event, None);
    }

    /// An unasked status, as the receiver sends on every change.
    fn media(session: i64, state: &str, at: f64) -> String {
        format!(
            r#"{{"type":"MEDIA_STATUS","requestId":0,"status":[{{"mediaSessionId":{session},"playerState":"{state}","currentTime":{at}}}]}}"#
        )
    }

    /// The media app's reply to the load, which `launched` sent as request 3.
    fn loaded(session: i64, state: &str) -> String {
        format!(
            r#"{{"type":"MEDIA_STATUS","requestId":3,"status":[{{"mediaSessionId":{session},"playerState":"{state}","currentTime":0}}]}}"#
        )
    }

    fn playing() -> Controller {
        let mut controller = launched();
        assert_eq!(
            controller.receive("web-7", MEDIA, &loaded(3, "PLAYING")).1,
            Some(Event::Started)
        );
        controller
    }

    #[test]
    fn the_cast_starts_once_the_load_is_answered_and_reports_the_position() {
        let mut controller = launched();
        assert!(controller.poll().is_empty());
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &loaded(3, "BUFFERING"))
                .1,
            Some(Event::Started)
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PLAYING", 1.5))
                .1,
            Some(Event::Position(1.5))
        );
        let out = controller.poll();
        assert_eq!(types(&out), [("web-7", "GET_STATUS")]);
        assert_eq!(out[0].payload["mediaSessionId"], 3);
    }

    #[test]
    fn media_another_sender_loads_over_ours_is_a_loss() {
        let mut controller = playing();
        assert!(matches!(
            controller
                .receive("web-7", MEDIA, &media(4, "PLAYING", 0.0))
                .1,
            Some(Event::Lost(_))
        ));
    }

    #[test]
    fn a_pause_on_the_receiver_is_reported_once_each_way() {
        let mut controller = playing();
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PAUSED", 2.0))
                .1,
            Some(Event::Held(true))
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PAUSED", 2.0))
                .1,
            Some(Event::Position(2.0))
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PLAYING", 2.0))
                .1,
            Some(Event::Held(false))
        );
    }

    #[test]
    fn the_cast_is_lost_when_the_app_goes_away() {
        let mut controller = launched();
        let other = r#"{"type":"RECEIVER_STATUS","status":{"applications":[{"appId":"233637DE","sessionId":"YT","transportId":"web-9"}]}}"#;
        assert!(matches!(
            controller.receive(PLATFORM, RECEIVER, other).1,
            Some(Event::Lost(_))
        ));
        // Nothing more comes out once it is over.
        assert_eq!(
            controller.receive(PLATFORM, HEARTBEAT, r#"{"type":"PING"}"#),
            (Vec::new(), None)
        );
    }

    #[test]
    fn the_cast_is_lost_on_a_close_a_refusal_or_a_stream_error() {
        let mut closed = launched();
        assert!(matches!(
            closed.receive("web-7", CONNECTION, r#"{"type":"CLOSE"}"#).1,
            Some(Event::Lost(_))
        ));

        let mut refused = launched();
        assert!(matches!(
            refused
                .receive("web-7", MEDIA, r#"{"type":"LOAD_FAILED"}"#)
                .1,
            Some(Event::Lost(_))
        ));

        let mut failed = launched();
        let error = r#"{"type":"MEDIA_STATUS","requestId":3,"status":[{"mediaSessionId":1,"playerState":"IDLE","idleReason":"ERROR"}]}"#;
        assert!(matches!(
            failed.receive("web-7", MEDIA, error).1,
            Some(Event::Lost(_))
        ));
    }

    #[test]
    fn an_idle_status_before_playback_starts_is_not_a_loss() {
        let mut controller = launched();
        let idle = r#"{"type":"MEDIA_STATUS","requestId":3,"status":[{"mediaSessionId":1,"playerState":"IDLE","idleReason":"FINISHED"}]}"#;
        assert_eq!(controller.receive("web-7", MEDIA, idle).1, None);
    }

    #[test]
    fn media_someone_else_left_playing_does_not_answer_the_load() {
        let mut controller = launched();
        let foreign = r#"{"type":"MEDIA_STATUS","requestId":0,"status":[{"mediaSessionId":9,"playerState":"PLAYING","media":{"contentId":"https://elsewhere/song.mp3"}}]}"#;
        assert_eq!(
            controller.receive("web-7", MEDIA, foreign),
            (Vec::new(), None)
        );
        assert_eq!(
            controller.receive("web-7", MEDIA, &media(9, "PLAYING", 4.0)),
            (Vec::new(), None),
            "an unasked status without media is not the reply to our load either"
        );
        let wrong_stream = r#"{"type":"MEDIA_STATUS","requestId":3,"status":[{"mediaSessionId":9,"playerState":"PLAYING","media":{"contentId":"https://elsewhere/song.mp3"}}]}"#;
        assert_eq!(
            controller.receive("web-7", MEDIA, wrong_stream),
            (Vec::new(), None)
        );
        assert!(controller.poll().is_empty(), "no media session was adopted");

        let ours = r#"{"type":"MEDIA_STATUS","requestId":0,"status":[{"mediaSessionId":9,"playerState":"IDLE"},{"mediaSessionId":10,"playerState":"BUFFERING","media":{"contentId":"http://h/s.wav"}}]}"#;
        assert_eq!(
            controller.receive("web-7", MEDIA, ours).1,
            Some(Event::Started)
        );
        assert_eq!(controller.poll()[0].payload["mediaSessionId"], 10);
    }

    #[test]
    fn resuming_here_plays_a_receiver_paused_from_its_own_controls() {
        let mut controller = playing();
        assert!(
            controller.resume().is_empty(),
            "a playing receiver needs no PLAY"
        );
        controller.receive("web-7", MEDIA, &media(3, "PAUSED", 2.0));
        let out = controller.resume();
        assert_eq!(types(&out), [("web-7", "PLAY")]);
        assert_eq!(out[0].payload["mediaSessionId"], 3);
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PLAYING", 2.0))
                .1,
            Some(Event::Held(false))
        );
        assert!(controller.resume().is_empty());
    }

    #[test]
    fn stopping_ends_the_app_and_closes_both_connections() {
        let mut controller = launched();
        let out = controller.stop();
        assert_eq!(
            types(&out),
            [(PLATFORM, "STOP"), ("web-7", "CLOSE"), (PLATFORM, "CLOSE")]
        );
        assert_eq!(out[0].payload["sessionId"], "S1");
    }

    #[test]
    fn empty_media_status_while_playing_reports_loss() {
        let mut controller = playing();
        let empty = r#"{"type":"MEDIA_STATUS","requestId":0,"status":[]}"#;
        assert!(matches!(
            controller.receive("web-7", MEDIA, empty).1,
            Some(Event::Lost(_))
        ));
    }
}
