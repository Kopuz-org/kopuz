//! The sender's side of a cast, as a state machine with no I/O: messages in, messages and events out.

use crate::message::{
    Application, Incoming, MEDIA_RECEIVER, MediaStatus, Metadata, Out, PLATFORM, parse,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Launching,
    Loading,
    Playing,
    Over,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    /// The media app took the stream: it answered the first load with a media session of its own.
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
    metadata: Option<Metadata>,
    phase: Phase,
    started: bool,
    app: Option<Application>,
    /// The media session our last load opened; any other is media another sender loaded over it.
    media_session: Option<i64>,
    load_request: Option<i64>,
    /// Whether the receiver is paused, as it last said.
    held: bool,
    /// Whether the player wants it paused.
    want_held: bool,
    /// Our PAUSEs and PLAYs the receiver has not answered yet, oldest first: each request and
    /// the state it asks for.
    asked: Vec<(i64, bool)>,
    /// Loads, media sessions and stream URLs a later load replaced. The receiver can still
    /// answer for them after the new one starts: a cancelled load, an old session going idle.
    replaced: Replaced,
    next_request: i64,
}

/// How many of each replaced load the controller remembers.
const REPLACED_KEPT: usize = 8;

#[derive(Default)]
struct Replaced {
    loads: Vec<i64>,
    sessions: Vec<i64>,
    urls: Vec<String>,
}

fn remember<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
    if list.len() > REPLACED_KEPT {
        list.remove(0);
    }
}

impl Replaced {
    /// Whether `status`, answering `request`, is about media a later load replaced.
    fn owns(&self, request: i64, status: &MediaStatus) -> bool {
        self.sessions.contains(&status.media_session_id)
            || self.loads.contains(&request)
            || status
                .media
                .as_ref()
                .is_some_and(|media| self.urls.contains(&media.content_id))
    }
}

impl Controller {
    pub(crate) fn new(url: String, content_type: &'static str, metadata: Option<Metadata>) -> Self {
        Self {
            url,
            content_type,
            metadata,
            phase: Phase::Launching,
            started: false,
            app: None,
            media_session: None,
            load_request: None,
            held: false,
            want_held: false,
            asked: Vec::new(),
            replaced: Replaced::default(),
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
            // A load replaced before it was answered comes back cancelled; the newer one stands.
            Incoming::Refused(request, _) if self.replaced.loads.contains(&request) => {
                (Vec::new(), None)
            }
            Incoming::Refused(_, reason) => {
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
                let out = vec![Out::connect(&app.transport_id), self.load(&app)];
                self.app = Some(app);
                (out, None)
            }
            // Someone stopped the cast from the TV or another sender, or cast something else over it.
            Some(ours) if !apps.iter().any(|app| app.session_id == ours.session_id) => {
                self.lose("another sender took over the receiver")
            }
            Some(_) => (Vec::new(), None),
        }
    }

    /// Load the stream as it is now, dropping whatever the receiver held of the previous load.
    fn load(&mut self, app: &Application) -> Out {
        let request = self.request();
        if let Some(replaced) = self.load_request.replace(request) {
            remember(&mut self.replaced.loads, replaced);
        }
        if let Some(replaced) = self.media_session.take() {
            remember(&mut self.replaced.sessions, replaced);
        }
        self.phase = Phase::Loading;
        self.held = false;
        self.asked.clear();
        Out::load(
            request,
            app,
            &self.url,
            self.content_type,
            self.metadata.as_ref(),
        )
    }

    /// Whether a status is the media app's answer to our load: a status naming its media must
    /// name our stream, and one that does not must reply to the load request itself.
    fn answers_load(&self, request: i64, status: &MediaStatus) -> bool {
        match &status.media {
            Some(media) => media.content_id == self.url,
            None => self.load_request == Some(request),
        }
    }

    fn media(&mut self, request: i64, statuses: Vec<MediaStatus>) -> (Vec<Out>, Option<Event>) {
        let (old, mut statuses): (Vec<_>, Vec<_>) = statuses
            .into_iter()
            .partition(|status| self.replaced.owns(request, status));
        let had_replaced = !old.is_empty();
        for status in old {
            remember(&mut self.replaced.sessions, status.media_session_id);
        }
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
                return if !had_replaced && self.phase == Phase::Playing {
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
        let held = status.player_state == "PAUSED";
        if self.phase == Phase::Loading {
            self.phase = Phase::Playing;
            self.media_session = Some(status.media_session_id);
            self.held = held;
            // A pause that came while the load was on its way.
            let out = self.sync_hold();
            let started = !std::mem::replace(&mut self.started, true);
            return (out, started.then_some(Event::Started));
        }
        let position = Some(Event::Position(status.current_time));
        if let Some(&(latest, _)) = self.asked.last() {
            // The receiver handles requests in order: an answer to our latest PAUSE or PLAY, or to
            // anything asked after it, is where it settled. Any other status predates it.
            if request >= latest {
                self.asked.clear();
                self.held = held;
            } else {
                self.asked.retain(|(asked, _)| *asked > request);
            }
            return (Vec::new(), position);
        }
        if held != self.held {
            self.held = held;
            self.want_held = held;
            return (Vec::new(), Some(Event::Held(held)));
        }
        (Vec::new(), position)
    }

    /// PAUSE or PLAY, when the receiver is not already where the player wants it.
    fn sync_hold(&mut self) -> Vec<Out> {
        let (Some(app), Some(session)) = (self.app.clone(), self.media_session) else {
            return Vec::new();
        };
        let current = self.asked.last().map_or(self.held, |(_, wanted)| *wanted);
        if self.phase != Phase::Playing || current == self.want_held {
            return Vec::new();
        }
        let request = self.request();
        self.asked.push((request, self.want_held));
        vec![match self.want_held {
            true => Out::pause(request, &app, session),
            false => Out::play(request, &app, session),
        }]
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

    /// The player paused (`true`) or resumed. The receiver pauses with it at once, keeping
    /// what it buffered for when it plays on.
    pub(crate) fn hold(&mut self, held: bool) -> Vec<Out> {
        self.want_held = held;
        self.sync_hold()
    }

    /// Have the receiver load `url` in place of the stream it plays, showing `metadata` when given.
    pub(crate) fn reload(&mut self, url: String, metadata: Option<Metadata>) -> Vec<Out> {
        remember(
            &mut self.replaced.urls,
            std::mem::replace(&mut self.url, url),
        );
        if metadata.is_some() {
            self.metadata = metadata;
        }
        match self.app.clone() {
            Some(app) if matches!(self.phase, Phase::Loading | Phase::Playing) => {
                vec![self.load(&app)]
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
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav", None);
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
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav", None);
        let out = controller.start();
        assert_eq!(types(&out), [(PLATFORM, "CONNECT"), (PLATFORM, "LAUNCH")]);
        assert_eq!(out[1].payload["appId"], MEDIA_RECEIVER);
    }

    #[test]
    fn once_the_app_runs_it_loads_the_stream_on_its_transport() {
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav", None);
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
            controller.hold(false).is_empty(),
            "a playing receiver needs no PLAY"
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PAUSED", 2.0))
                .1,
            Some(Event::Held(true))
        );
        assert!(
            controller.hold(true).is_empty(),
            "the player following the remote sends nothing back"
        );
        let out = controller.hold(false);
        assert_eq!(types(&out), [("web-7", "PLAY")]);
        assert_eq!(out[0].payload["mediaSessionId"], 3);
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PLAYING", 2.0))
                .1,
            Some(Event::Position(2.0)),
            "our own PLAY is not reported back as the remote's"
        );
        assert!(controller.hold(false).is_empty());
    }

    /// The receiver's answer to request `request`.
    fn answer(request: &serde_json::Value, session: i64, state: &str) -> String {
        format!(
            r#"{{"type":"MEDIA_STATUS","requestId":{request},"status":[{{"mediaSessionId":{session},"playerState":"{state}","currentTime":2}}]}}"#
        )
    }

    #[test]
    fn pausing_here_pauses_the_receiver_without_hearing_it_back() {
        let mut controller = playing();
        let pause = controller.hold(true);
        assert_eq!(types(&pause), [("web-7", "PAUSE")]);
        assert!(controller.hold(true).is_empty(), "asked once");
        let play = controller.hold(false);
        assert_eq!(types(&play), [("web-7", "PLAY")]);
        // The answer to the PAUSE arrives after the PLAY went out: it is old news.
        let paused = answer(&pause[0].payload["requestId"], 3, "PAUSED");
        assert_eq!(
            controller.receive("web-7", MEDIA, &paused).1,
            Some(Event::Position(2.0))
        );
        let playing = answer(&play[0].payload["requestId"], 3, "PLAYING");
        assert_eq!(
            controller.receive("web-7", MEDIA, &playing).1,
            Some(Event::Position(2.0))
        );
        // Settled, the remote is heard again.
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PAUSED", 3.0))
                .1,
            Some(Event::Held(true))
        );
    }

    #[test]
    fn a_late_answer_to_a_superseded_pause_is_not_read_as_the_remote() {
        let mut controller = playing();
        let poll = controller.poll();
        let pause = controller.hold(true);
        let play = controller.hold(false);
        assert_eq!(types(&play), [("web-7", "PLAY")]);
        // The poll was answered before the receiver saw the PAUSE, so it still says PLAYING.
        let polled = answer(&poll[0].payload["requestId"], 3, "PLAYING");
        assert_eq!(
            controller.receive("web-7", MEDIA, &polled).1,
            Some(Event::Position(2.0))
        );
        let paused = answer(&pause[0].payload["requestId"], 3, "PAUSED");
        assert_eq!(
            controller.receive("web-7", MEDIA, &paused).1,
            Some(Event::Position(2.0)),
            "the PAUSE was superseded by the PLAY sent after it"
        );
        let playing = answer(&play[0].payload["requestId"], 3, "PLAYING");
        assert_eq!(
            controller.receive("web-7", MEDIA, &playing).1,
            Some(Event::Position(2.0))
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PAUSED", 3.0))
                .1,
            Some(Event::Held(true))
        );
    }

    #[test]
    fn answers_about_a_replaced_load_do_not_end_the_cast() {
        let mut controller = playing();
        let first = controller.reload("http://h/t.wav".into(), None);
        let second = controller.reload("http://h/u.wav".into(), None);
        let cancelled = format!(
            r#"{{"type":"LOAD_CANCELLED","requestId":{}}}"#,
            first[0].payload["requestId"]
        );
        assert_eq!(controller.receive("web-7", MEDIA, &cancelled).1, None);
        let started = answer(&second[0].payload["requestId"], 5, "BUFFERING");
        assert_eq!(controller.receive("web-7", MEDIA, &started).1, None);
        assert_eq!(controller.poll()[0].payload["mediaSessionId"], 5);

        // The first replacement got a session of its own before it was cancelled.
        let late = r#"{"type":"MEDIA_STATUS","requestId":0,"status":[{"mediaSessionId":4,"playerState":"IDLE","idleReason":"INTERRUPTED","media":{"contentId":"http://h/t.wav"}}]}"#;
        assert_eq!(controller.receive("web-7", MEDIA, late).1, None);
        assert_eq!(
            controller.receive("web-7", MEDIA, &media(4, "IDLE", 0.0)).1,
            None
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(3, "PLAYING", 9.0))
                .1,
            None,
            "the session the cast started with was replaced too"
        );
        assert_eq!(
            controller
                .receive("web-7", MEDIA, &media(5, "PLAYING", 1.0))
                .1,
            Some(Event::Position(1.0))
        );
        assert!(matches!(
            controller
                .receive("web-7", MEDIA, &media(9, "PLAYING", 0.0))
                .1,
            Some(Event::Lost(_))
        ));
        let mut refused = playing();
        let load = refused.reload("http://h/t.wav".into(), None);
        let failed = format!(
            r#"{{"type":"LOAD_FAILED","requestId":{}}}"#,
            load[0].payload["requestId"]
        );
        assert!(matches!(
            refused.receive("web-7", MEDIA, &failed).1,
            Some(Event::Lost(_))
        ));
    }

    #[test]
    fn a_pause_during_a_load_is_sent_once_the_load_is_answered() {
        let mut controller = launched();
        assert!(controller.hold(true).is_empty(), "no media session yet");
        let (out, event) = controller.receive("web-7", MEDIA, &loaded(3, "PLAYING"));
        assert_eq!(event, Some(Event::Started));
        assert_eq!(types(&out), [("web-7", "PAUSE")]);
    }

    #[test]
    fn a_reload_loads_the_new_url_and_adopts_its_session_quietly() {
        let mut controller = playing();
        let metadata = Metadata {
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            image: None,
        };
        let out = controller.reload("http://h/t.wav".into(), Some(metadata));
        assert_eq!(types(&out), [("web-7", "LOAD")]);
        assert_eq!(out[0].payload["media"]["contentId"], "http://h/t.wav");
        assert_eq!(out[0].payload["media"]["metadata"]["title"], "Song");
        assert!(controller.poll().is_empty(), "the old session is let go");

        // The old session going idle is not ours any more.
        let interrupted = r#"{"type":"MEDIA_STATUS","requestId":0,"status":[{"mediaSessionId":3,"playerState":"IDLE","idleReason":"INTERRUPTED","media":{"contentId":"http://h/s.wav"}}]}"#;
        assert_eq!(controller.receive("web-7", MEDIA, interrupted).1, None);
        let buffering = answer(&out[0].payload["requestId"], 4, "BUFFERING");
        assert_eq!(
            controller.receive("web-7", MEDIA, &buffering),
            (Vec::new(), None),
            "a reload does not start the cast again"
        );
        assert_eq!(controller.poll()[0].payload["mediaSessionId"], 4);

        // A later reload without metadata keeps showing the track.
        let out = controller.reload("http://h/u.wav".into(), None);
        assert_eq!(out[0].payload["media"]["metadata"]["title"], "Song");
    }

    #[test]
    fn the_first_load_carries_the_track() {
        let metadata = Metadata {
            title: "Song".into(),
            artist: String::new(),
            album: String::new(),
            image: None,
        };
        let mut controller = Controller::new("http://h/s.wav".into(), "audio/wav", Some(metadata));
        controller.start();
        let (out, _) = controller.receive(PLATFORM, RECEIVER, STATUS);
        assert_eq!(out[1].payload["media"]["metadata"]["title"], "Song");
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
