//! A receiver in this process: TLS and CASTV2 framing on a local port, answering the device
//! authentication challenge with test credentials, launching the media app on request and
//! fetching the stream it is told to load, as a real one does.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use player::engine::{
    Artwork, AudioSink as _, CallbackOutput, DataCallbackFactory, FreezeResult, NowPlaying,
    TargetLink,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::auth::{self, Trust};
use crate::discovery::Device;
use crate::frame::{CastMessage, Frames, encode};
use crate::message::{HEARTBEAT, MEDIA, MEDIA_RECEIVER, RECEIVER, SENDER};
use crate::session::Timing;
use crate::sink::CastSink;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Plays,
    RefusesLoad,
    /// Answers the load and every ping, and never opens the stream.
    NeverFetches,
    /// Plays, then answers nothing more, pings included.
    GoesQuiet,
    /// Plays, then opens the stream again and drops the first connection, as on a rebuffer.
    Refetches,
    /// Plays, then is paused from its own remote until a sender says PLAY.
    PausedFromRemote,
    /// Plays, and closes the stream while paused, opening it again on PLAY.
    ClosesWhilePaused,
    /// Plays, reporting as its position what it read less half a second it buffers.
    ReportsPosition,
    /// Plays, and takes 300 ms to open the first stream it is told to load again.
    SlowReload,
}

/// What [`Behaviour::ReportsPosition`] holds back before it plays.
const BUFFERED: f64 = 0.5;

/// How the receiver answers the device authentication challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Credentials {
    /// A device certificate chained to the test root, signing this connection.
    Trusted,
    /// A device certificate chained to a root nobody trusts.
    Untrusted,
    /// Signs a nonce other than the one it was sent.
    OtherNonce,
    /// Signs a TLS certificate other than its own.
    OtherTls,
    Malformed,
    /// Never answers.
    Silent,
    /// Answers with a heartbeat instead.
    OtherNamespace,
}

/// What one load of the stream brought.
#[derive(Default)]
struct Load {
    payload: Value,
    /// When the receiver opened the stream.
    opened: Option<Instant>,
    /// The PCM read from the stream, header excluded.
    heard: Vec<u8>,
}

#[derive(Clone, Default)]
struct Seen {
    loads: Arc<Mutex<Vec<Load>>>,
    stopped: Arc<AtomicBool>,
    told_to_play: Arc<AtomicBool>,
    /// The receiver is paused, so it reads nothing from the stream.
    paused: Arc<AtomicBool>,
    /// Every message type it received after authentication, in order.
    received: Arc<Mutex<Vec<String>>>,
}

struct Fake {
    address: SocketAddr,
    seen: Seen,
}

impl Fake {
    async fn start(behaviour: Behaviour) -> Self {
        Self::start_with(behaviour, Credentials::Trusted).await
    }

    async fn start_with(behaviour: Behaviour, credentials: Credentials) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let acceptor = acceptor();
        let seen = Seen::default();
        let serving = seen.clone();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let tls = acceptor.accept(tcp).await.unwrap();
            serve(tls, behaviour, credentials, serving).await;
        });
        Self { address, seen }
    }

    fn device(&self) -> Device {
        Device {
            id: "fake".into(),
            name: "Fake".into(),
            model: None,
            address: self.address,
        }
    }

    fn heard_sound(&self) -> bool {
        let loads = self.seen.loads.lock().unwrap();
        loads
            .iter()
            .any(|load| load.heard.iter().any(|byte| *byte != 0))
    }

    fn heard_len(&self) -> usize {
        let loads = self.seen.loads.lock().unwrap();
        loads.iter().map(|load| load.heard.len()).sum()
    }

    /// What load `index` brought: its LOAD payload, when it opened, and what it heard.
    fn load(&self, index: usize) -> Option<(Value, Option<Instant>, Vec<u8>)> {
        let loads = self.seen.loads.lock().unwrap();
        let load = loads.get(index)?;
        Some((load.payload.clone(), load.opened, load.heard.clone()))
    }

    fn loads(&self) -> usize {
        self.seen.loads.lock().unwrap().len()
    }

    fn received(&self, kind: &str) -> usize {
        let received = self.seen.received.lock().unwrap();
        received.iter().filter(|seen| *seen == kind).count()
    }
}

fn acceptor() -> tokio_rustls::TlsAcceptor {
    let cert = CertificateDer::from(include_bytes!("testdata/receiver.der").to_vec());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        include_bytes!("testdata/receiver.key.der").to_vec(),
    ));
    #[expect(
        deprecated,
        reason = "rustls 0.23.48 deprecated ring for lack of PQ; kopuz uses the ring provider"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

fn reply(source: &str, namespace: &str, payload: Value) -> Vec<u8> {
    encode(&CastMessage::text(
        source,
        SENDER,
        namespace,
        payload.to_string(),
    ))
}

/// At position 0 the sender reads everything it streamed as unplayed.
fn media_status(request: &Value, session: usize, state: &str, at: f64) -> Value {
    json!({
        "type": "MEDIA_STATUS",
        "requestId": request,
        "status": [{ "mediaSessionId": session, "playerState": state, "currentTime": at }],
    })
}

/// The receiver's answer to an authentication challenge, or `None` for none at all.
fn answer(challenge: &[u8], credentials: Credentials) -> Option<Vec<u8>> {
    use auth::tests::{
        RECEIVER_TLS, TRUSTED, TRUSTED_KEY, UNTRUSTED, UNTRUSTED_KEY, reply as signed,
    };
    let message: auth::DeviceAuthMessage = prost::Message::decode(challenge).unwrap();
    let nonce = message.challenge.unwrap().sender_nonce.unwrap();
    let binary = |payload| {
        encode(&CastMessage::binary(
            "receiver-0",
            SENDER,
            auth::NAMESPACE,
            payload,
        ))
    };
    Some(match credentials {
        Credentials::Trusted => binary(signed(&TRUSTED, TRUSTED_KEY, &nonce, RECEIVER_TLS)),
        Credentials::Untrusted => binary(signed(&UNTRUSTED, UNTRUSTED_KEY, &nonce, RECEIVER_TLS)),
        Credentials::OtherNonce => binary(signed(&TRUSTED, TRUSTED_KEY, &[7; 16], RECEIVER_TLS)),
        Credentials::OtherTls => binary(signed(&TRUSTED, TRUSTED_KEY, &nonce, TRUSTED[0])),
        Credentials::Malformed => binary(b"\xff\xff not a reply".to_vec()),
        Credentials::Silent => return None,
        Credentials::OtherNamespace => reply("receiver-0", HEARTBEAT, json!({ "type": "PING" })),
    })
}

async fn serve(
    tls: tokio_rustls::server::TlsStream<TcpStream>,
    behaviour: Behaviour,
    credentials: Credentials,
    seen: Seen,
) {
    let (mut reader, mut writer) = tokio::io::split(tls);
    let (out, mut outgoing) = mpsc::unbounded_channel::<Vec<u8>>();
    tokio::spawn(async move {
        while let Some(frame) = outgoing.recv().await {
            if writer.write_all(&frame).await.is_err() {
                return;
            }
        }
    });
    let mut quiet = false;
    let mut state = "PLAYING";
    let mut frames = Frames::default();
    let mut buffer = vec![0u8; 16 * 1024];
    loop {
        let read = match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => return,
            Ok(read) => read,
        };
        frames.push(&buffer[..read]);
        while let Ok(Some(message)) = frames.next_message() {
            if message.namespace == auth::NAMESPACE {
                if let Some(answer) =
                    answer(message.payload_binary.as_deref().unwrap(), credentials)
                {
                    let _ = out.send(answer);
                }
                continue;
            }
            let payload: Value =
                serde_json::from_str(message.payload_utf8.as_deref().unwrap_or("{}")).unwrap();
            let request = payload["requestId"].clone();
            seen.received
                .lock()
                .unwrap()
                .push(payload["type"].as_str().unwrap_or_default().to_string());
            let (session, at) = {
                let loads = seen.loads.lock().unwrap();
                let read = loads.last().map_or(0, |load| load.heard.len()) as f64 / 192_000.0;
                let at = match behaviour {
                    Behaviour::ReportsPosition => (read - BUFFERED).max(0.0),
                    _ => 0.0,
                };
                (loads.len(), at)
            };
            if quiet {
                continue;
            }
            let answer = match payload["type"].as_str().unwrap_or_default() {
                "PING" => Some(reply(
                    &message.destination_id,
                    HEARTBEAT,
                    json!({ "type": "PONG" }),
                )),
                "LAUNCH" => Some(reply(
                    "receiver-0",
                    RECEIVER,
                    json!({
                        "type": "RECEIVER_STATUS",
                        "requestId": request,
                        "status": { "applications": [
                            { "appId": MEDIA_RECEIVER, "sessionId": "S1", "transportId": "web-1" }
                        ] },
                    }),
                )),
                "LOAD" if behaviour == Behaviour::RefusesLoad => Some(reply(
                    "web-1",
                    MEDIA,
                    json!({ "type": "LOAD_FAILED", "requestId": request }),
                )),
                "LOAD" => {
                    let index = {
                        let mut loads = seen.loads.lock().unwrap();
                        loads.push(Load {
                            payload: payload.clone(),
                            ..Load::default()
                        });
                        loads.len() - 1
                    };
                    if behaviour != Behaviour::NeverFetches {
                        let url = payload["media"]["contentId"].as_str().unwrap().to_string();
                        tokio::spawn(fetch(url, index, seen.clone(), behaviour));
                    }
                    quiet = behaviour == Behaviour::GoesQuiet;
                    state = "PLAYING";
                    seen.paused.store(false, Ordering::Relaxed);
                    if behaviour == Behaviour::PausedFromRemote && index == 0 {
                        state = "PAUSED";
                        seen.paused.store(true, Ordering::Relaxed);
                    }
                    let session = index + 1;
                    Some(reply(
                        "web-1",
                        MEDIA,
                        media_status(&request, session, "BUFFERING", 0.0),
                    ))
                }
                "GET_STATUS" => Some(reply(
                    "web-1",
                    MEDIA,
                    media_status(&request, session, state, at),
                )),
                "PLAY" => {
                    seen.told_to_play.store(true, Ordering::Relaxed);
                    seen.paused.store(false, Ordering::Relaxed);
                    state = "PLAYING";
                    Some(reply(
                        "web-1",
                        MEDIA,
                        media_status(&request, session, state, at),
                    ))
                }
                "PAUSE" => {
                    seen.paused.store(true, Ordering::Relaxed);
                    state = "PAUSED";
                    Some(reply(
                        "web-1",
                        MEDIA,
                        media_status(&request, session, state, at),
                    ))
                }
                "STOP" => {
                    seen.stopped.store(true, Ordering::Relaxed);
                    None
                }
                _ => None,
            };
            if let Some(answer) = answer {
                let _ = out.send(answer);
            }
        }
    }
}

/// Opens the stream and reads past the WAV header; what comes after goes to `heard`. `None`
/// for a stream no longer served.
async fn open(url: &str) -> Option<TcpStream> {
    let rest = url.trim_start_matches("http://");
    let (address, path) = rest.split_at(rest.find('/').unwrap());
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"data\xff\xff\xff\xff") {
        connection.read_exact(&mut byte).await.ok()?;
        head.push(byte[0]);
    }
    Some(connection)
}

/// Reads the stream of load `index` until the sender closes it, nothing while paused.
async fn fetch(url: String, index: usize, seen: Seen, behaviour: Behaviour) {
    if behaviour == Behaviour::SlowReload && index == 1 {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let Some(first) = open(&url).await else {
        return;
    };
    let mut connection = Some(first);
    seen.loads.lock().unwrap()[index].opened = Some(Instant::now());
    let mut buffer = vec![0u8; 4096];
    if behaviour == Behaviour::Refetches {
        tokio::time::sleep(Duration::from_millis(200)).await;
        connection = open(&url).await;
    }
    loop {
        if seen.paused.load(Ordering::Relaxed) {
            if behaviour == Behaviour::ClosesWhilePaused {
                connection = None;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
            continue;
        }
        if connection.is_none() {
            connection = open(&url).await;
        }
        let Some(stream) = connection.as_mut() else {
            return;
        };
        let read = tokio::time::timeout(Duration::from_millis(5), stream.read(&mut buffer)).await;
        match read {
            Err(_) => {}
            Ok(Ok(0) | Err(_)) => return,
            Ok(Ok(read)) => seen.loads.lock().unwrap()[index]
                .heard
                .extend_from_slice(&buffer[..read]),
        }
    }
}

/// The body of a GET, as the receiver fetches a cover.
async fn get_body(url: &str) -> Vec<u8> {
    let rest = url.trim_start_matches("http://");
    let (address, path) = rest.split_at(rest.find('/').unwrap());
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut response = Vec::new();
    connection.read_to_end(&mut response).await.unwrap();
    let body = response
        .windows(4)
        .position(|end| end == b"\r\n\r\n")
        .unwrap();
    response.split_off(body + 4)
}

fn timing() -> Timing {
    Timing {
        connect: Duration::from_secs(2),
        auth: Duration::from_millis(500),
        start: Duration::from_secs(5),
        heartbeat: Duration::from_millis(50),
        silence: Duration::from_millis(400),
        poll: Duration::from_millis(100),
        write: Duration::from_secs(1),
        reader: Duration::from_millis(400),
    }
}

/// A callback that plays a steady tone and counts how often the sink asked for audio.
fn tone(asked: Arc<AtomicUsize>) -> DataCallbackFactory {
    Box::new(move |_| {
        Box::new(move |data: &mut [f32]| {
            asked.fetch_add(1, Ordering::Relaxed);
            data.fill(0.25);
            CallbackOutput {
                samples: data.len(),
                ..CallbackOutput::default()
            }
        })
    })
}

async fn until(description: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting until {description}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn cast(fake: &Fake, link: &TargetLink) -> Result<CastSink, String> {
    cast_showing(fake, link, None).await
}

async fn cast_showing(
    fake: &Fake,
    link: &TargetLink,
    shown: Option<NowPlaying>,
) -> Result<CastSink, String> {
    let trust = Trust::only(auth::tests::ROOT, auth::tests::test_time());
    CastSink::connect_with(
        &fake.device(),
        link.clone(),
        "cast:fake".into(),
        shown,
        &trust,
        timing(),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_receiver_plays_what_the_engine_hands_over_until_the_cast_ends() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();

    until("the receiver hears the tone", || fake.heard_sound()).await;
    assert!(!link.is_lost());
    drop(sink);
    until("the receiver is told to stop", || {
        fake.seen.stopped.load(Ordering::Relaxed)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_load_fails_the_connect() {
    let fake = Fake::start(Behaviour::RefusesLoad).await;
    let error = cast(&fake, &TargetLink::detached()).await.err().unwrap();
    assert!(error.contains("LOAD_FAILED"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_never_fetches_is_lost_without_taking_any_audio() {
    let fake = Fake::start(Behaviour::NeverFetches).await;
    let link = TargetLink::detached();
    let asked = Arc::new(AtomicUsize::new(0));
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(asked.clone())).unwrap();

    until("the cast is lost", || link.is_lost()).await;
    assert_eq!(asked.load(Ordering::Relaxed), 0, "no music went unheard");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_goes_quiet_is_lost() {
    let fake = Fake::start(Behaviour::GoesQuiet).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the cast is lost", || link.is_lost()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_opens_the_stream_again_keeps_playing() {
    let fake = Fake::start(Behaviour::Refetches).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();

    until("the second fetch hears the tone", || fake.heard_sound()).await;
    let heard = fake.heard_len();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(fake.heard_len() > heard, "the stream kept flowing");
    assert!(!link.is_lost());
}

#[tokio::test(flavor = "multi_thread")]
async fn resuming_here_plays_a_receiver_paused_from_its_remote() {
    let fake = Fake::start(Behaviour::PausedFromRemote).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the receiver reported the pause from its remote", || {
        fake.received("GET_STATUS") >= 2
    })
    .await;
    // The player follows the remote: that sends nothing back.
    sink.pause();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fake.received("PAUSE"), 0);
    // The receiver reports the pause at the next poll; until then a resume has nothing to undo.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !fake.seen.told_to_play.load(Ordering::Relaxed) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the receiver was never told to play"
        );
        sink.play().unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!link.is_lost());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_fails_authentication_is_sent_nothing_else() {
    for (credentials, says) in [
        (Credentials::Untrusted, "not trusted"),
        (Credentials::OtherNonce, "challenge"),
        (Credentials::OtherTls, "signature"),
        (Credentials::Malformed, "not an authentication reply"),
        (Credentials::Silent, "in time"),
        (Credentials::OtherNamespace, "instead"),
    ] {
        let fake = Fake::start_with(Behaviour::Plays, credentials).await;
        let link = TargetLink::detached();
        let error = cast(&fake, &link).await.err().expect("refused");
        assert!(
            error.contains("certified Google Cast device") && error.contains(says),
            "{credentials:?}: {error}"
        );
        // Long enough for a CONNECT, LAUNCH or fetch sent by mistake to land.
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            fake.seen.received.lock().unwrap().is_empty(),
            "{credentials:?}: the receiver was sent {:?}",
            fake.seen.received.lock().unwrap()
        );
        assert_eq!(fake.heard_len(), 0, "{credentials:?}: nothing was streamed");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authenticated_receiver_is_connected_launched_and_loaded_in_that_order() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let _sink = cast(&fake, &link).await.unwrap();
    let received: Vec<String> = fake
        .seen
        .received
        .lock()
        .unwrap()
        .iter()
        .filter(|kind| *kind != "PING")
        .take(4)
        .cloned()
        .collect();
    assert_eq!(received, ["CONNECT", "LAUNCH", "CONNECT", "LOAD"]);
}

const TONE_FRAME: [u8; 4] = [0xff, 0x1f, 0xff, 0x1f];

fn frames_of(pcm: &[u8]) -> impl Iterator<Item = &[u8; 4]> {
    pcm.as_chunks::<4>().0.iter()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_holds_the_receiver_and_nothing_piles_up_for_after_the_resume() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let asked = Arc::new(AtomicUsize::new(0));
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(asked.clone())).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;

    sink.pause();
    until("the receiver is paused", || fake.received("PAUSE") == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let pulled = asked.load(Ordering::Relaxed);
    // Past the reader timeout: a held receiver reads nothing and is not lost for it.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        asked.load(Ordering::Relaxed),
        pulled,
        "no audio taken while paused"
    );
    assert!(!link.is_lost());

    sink.play().unwrap();
    until("the receiver is told to play", || {
        fake.received("PLAY") == 1
    })
    .await;
    let heard = fake.heard_len();
    until("the receiver hears on", || {
        fake.heard_len() > heard + 40_000
    })
    .await;
    let (_, _, pcm) = fake.load(0).unwrap();
    let first = frames_of(&pcm)
        .position(|frame| *frame == TONE_FRAME)
        .unwrap();
    assert!(
        frames_of(&pcm)
            .skip(first)
            .all(|frame| *frame == TONE_FRAME),
        "no silence went into the stream once the tone began"
    );
    assert_eq!(fake.loads(), 1, "a pause loads nothing again");
    assert!(!link.is_lost());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_closes_the_stream_while_paused_is_not_lost() {
    let fake = Fake::start(Behaviour::ClosesWhilePaused).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;
    sink.pause();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(!link.is_lost(), "a long pause is not a lost receiver");
    sink.play().unwrap();
    let heard = fake.heard_len();
    until("the receiver opens the stream again", || {
        fake.heard_len() > heard + 40_000
    })
    .await;
    assert!(!link.is_lost());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flush_loads_the_stream_again_primed_ahead_of_real_time() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.flush();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fake.loads(), 1, "nothing of the engine's to drop yet");

    sink.open(None, tone(Arc::default())).unwrap();
    // The fake's position stays at 0, so the latency it reports is all that was streamed.
    until("most of a second streamed", || fake.heard_len() > 150_000).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    sink.flush();
    until("the stream is loaded again", || fake.loads() == 2).await;
    let (first, _, _) = fake.load(0).unwrap();
    let (second, _, _) = fake.load(1).unwrap();
    assert_ne!(first["media"]["contentId"], second["media"]["contentId"]);
    assert_eq!(second["media"]["streamType"], "LIVE");

    let primed = 115_200; // 0.6 s
    until("the new stream is primed", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.len() >= primed)
    })
    .await;
    let (_, opened, pcm) = fake.load(1).unwrap();
    let took = opened.unwrap().elapsed();
    assert!(
        took < Duration::from_millis(400),
        "0.6 s of audio took {took:?} to arrive"
    );
    assert!(
        frames_of(&pcm).all(|frame| *frame == TONE_FRAME),
        "it starts on engine audio, with no silence ahead of it"
    );
    assert!(!link.is_lost());
}

/// A callback whose every frame is unlike any other, so a replay can be found in what was heard.
fn counting() -> DataCallbackFactory {
    Box::new(|_| {
        let mut count = 0u32;
        Box::new(move |data: &mut [f32]| {
            for frame in data.as_chunks_mut::<2>().0 {
                count += 1;
                frame[0] = (count % 30_000) as f32 / 32_768.0;
                frame[1] = (count / 30_000 % 30_000) as f32 / 32_768.0 + 0.001;
            }
            CallbackOutput {
                samples: data.len(),
                ..CallbackOutput::default()
            }
        })
    })
}

fn track(title: &str, cover: &'static [u8]) -> NowPlaying {
    NowPlaying {
        title: title.into(),
        artist: "Artist".into(),
        album: "Album".into(),
        artwork: Some(Artwork {
            bytes: Arc::from(cover),
            mime: "image/jpeg",
        }),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_track_loads_again_with_its_metadata_and_what_was_not_played_yet() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let first = track("One", b"\xff\xd8 one");
    let mut sink = cast_showing(&fake, &link, Some(first.clone()))
        .await
        .unwrap();
    let (load, _, _) = fake.load(0).unwrap();
    let metadata = &load["media"]["metadata"];
    assert_eq!(metadata["metadataType"], 3);
    assert_eq!(metadata["title"], "One");
    assert_eq!(metadata["artist"], "Artist");
    assert_eq!(metadata["albumName"], "Album");
    let cover = metadata["images"][0]["url"].as_str().unwrap().to_string();
    assert_eq!(get_body(&cover).await, b"\xff\xd8 one");

    sink.now_playing(&first);
    sink.open(None, counting()).unwrap();
    until("half a second streamed", || fake.heard_len() > 96_000).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        fake.loads(),
        1,
        "the track the cast started with loads nothing again"
    );

    sink.now_playing(&track("Two", b"\xff\xd8 two"));
    until("the stream is loaded again", || fake.loads() == 2).await;
    let (load, _, _) = fake.load(1).unwrap();
    assert_eq!(load["media"]["metadata"]["title"], "Two");
    let cover = load["media"]["metadata"]["images"][0]["url"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(get_body(&cover).await, b"\xff\xd8 two");

    until("the new stream hears the replay", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.len() > 4_000)
    })
    .await;
    let (_, _, before) = fake.load(0).unwrap();
    let (_, _, after) = fake.load(1).unwrap();
    let from = before
        .windows(64)
        .position(|window| window == &after[..64])
        .expect("the new stream starts on audio the old one carried");
    let unplayed = &before[from..];
    assert!(
        unplayed.len() >= 48_000,
        "only {} bytes were replayed",
        unplayed.len()
    );
    until("the new stream finishes the replay", || {
        fake.load(1)
            .is_some_and(|(_, _, pcm)| pcm.len() >= unplayed.len())
    })
    .await;
    let (_, _, after) = fake.load(1).unwrap();
    assert_eq!(
        &after[..unplayed.len()],
        unplayed,
        "the replay runs on to the end of what the old stream carried"
    );
    assert!(!link.is_lost());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flush_and_a_new_track_together_load_once() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;

    sink.now_playing(&track("Next", b"\xff\xd8 next"));
    sink.flush();
    until("the stream is loaded again", || fake.loads() == 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fake.loads(), 2, "one load for both");
    let (load, _, _) = fake.load(1).unwrap();
    assert_eq!(load["media"]["metadata"]["title"], "Next");

    until("the new stream hears the tone", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.contains(&0x1f))
    })
    .await;
    sink.flush();
    sink.now_playing(&track("After", b"\xff\xd8 after"));
    until("the stream is loaded again", || fake.loads() == 3).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fake.loads(), 3, "one load for both, in either order");
    let (load, _, _) = fake.load(2).unwrap();
    assert_eq!(load["media"]["metadata"]["title"], "After");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flush_while_paused_waits_for_the_resume() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;
    sink.pause();
    sink.flush();
    sink.now_playing(&track("Next", b"\xff\xd8 next"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.loads(), 1, "a load would play the receiver");
    assert!(fake.seen.paused.load(Ordering::Relaxed));

    sink.play().unwrap();
    until("the stream is loaded again", || fake.loads() == 2).await;
    let (load, _, _) = fake.load(1).unwrap();
    assert_eq!(load["media"]["metadata"]["title"], "Next");
    assert_eq!(fake.received("PLAY"), 0, "the load plays it");
    until("the new stream hears the tone", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.contains(&0x1f))
    })
    .await;
}

/// Counting frames, as `counting`, numbered from 1 again once `seek` is set, the first
/// callback after it signalling the flush of the engine's ring replacement.
fn seekable(seek: Arc<AtomicBool>) -> DataCallbackFactory {
    Box::new(move |_| {
        let (mut count, mut after) = (0u32, false);
        Box::new(move |data: &mut [f32]| {
            let flush = seek.swap(false, Ordering::Relaxed);
            if flush {
                (count, after) = (0, true);
            }
            for frame in data.as_chunks_mut::<2>().0 {
                count += 1;
                frame[0] = (count % 30_000) as f32 / 32_768.0;
                frame[1] = if after { 0.5 } else { 0.001 };
            }
            CallbackOutput {
                samples: data.len(),
                flush,
                ..CallbackOutput::default()
            }
        })
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_seek_reloads_the_stream_from_the_seek_point() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    let seek = Arc::new(AtomicBool::new(false));
    sink.open(None, seekable(seek.clone())).unwrap();
    until("half a second streamed", || fake.heard_len() > 96_000).await;

    // The engine flushes the sink, then replaces its ring.
    sink.flush();
    seek.store(true, Ordering::Relaxed);
    until("the stream is loaded again", || fake.loads() == 2).await;
    until("the new stream is read", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.len() >= 4)
    })
    .await;
    let (_, _, pcm) = fake.load(1).unwrap();
    assert_eq!(
        &pcm[..4],
        &*crate::stream::pcm16(&[1.0 / 32_768.0, 0.5]),
        "the new stream starts on the first frame after the seek"
    );
}

/// A tone until `stop` is set; then, as after the engine dropped its rings, a flush and nothing.
fn stoppable(stop: Arc<AtomicBool>) -> DataCallbackFactory {
    Box::new(move |_| {
        let mut flushed = false;
        Box::new(move |data: &mut [f32]| {
            if !stop.load(Ordering::Relaxed) {
                data.fill(0.25);
                return CallbackOutput {
                    samples: data.len(),
                    ..CallbackOutput::default()
                };
            }
            data.fill(0.0);
            CallbackOutput {
                flush: !std::mem::replace(&mut flushed, true),
                ..CallbackOutput::default()
            }
        })
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn rings_the_engine_drops_take_the_buffered_music_with_them() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    sink.open(None, stoppable(stop.clone())).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;

    stop.store(true, Ordering::Relaxed);
    until("the stream is loaded again", || fake.loads() == 2).await;
    until("the new stream is read", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.len() > 19_200)
    })
    .await;
    let (_, _, pcm) = fake.load(1).unwrap();
    assert!(pcm.iter().all(|byte| *byte == 0), "no music after the stop");
}

const OUTGOING: f32 = 0.25;
const INCOMING: f32 = -0.25;

/// The outgoing track for `outgoing` frames, then a buffered gapless handoff to `token`: the
/// engine waits two callbacks for the actor before the incoming track plays. With
/// `cancel_after`, the handoff is taken back after that many callbacks of the incoming track.
fn handoff(token: u64, outgoing: usize, cancel_after: Option<usize>) -> DataCallbackFactory {
    Box::new(move |_| {
        let (mut left, mut waiting, mut incoming, mut cancelled) = (outgoing, 0, 0, false);
        Box::new(move |data: &mut [f32]| {
            data.fill(0.0);
            if data.is_empty() || cancelled {
                return CallbackOutput::default();
            }
            if left > 0 {
                let frames = (data.len() / 2).min(left);
                left -= frames;
                data[..frames * 2].fill(OUTGOING);
                return CallbackOutput {
                    samples: frames * 2,
                    gapless_boundary: (left == 0).then_some(token),
                    ..CallbackOutput::default()
                };
            }
            if waiting < 2 {
                waiting += 1;
                return CallbackOutput {
                    gapless_boundary: Some(token),
                    ..CallbackOutput::default()
                };
            }
            incoming += 1;
            if cancel_after.is_some_and(|after| incoming > after) {
                cancelled = true;
                return CallbackOutput {
                    cancelled_gapless: Some(token),
                    ..CallbackOutput::default()
                };
            }
            data.fill(INCOMING);
            CallbackOutput {
                samples: data.len(),
                gapless_pcm: Some(token),
                ..CallbackOutput::default()
            }
        })
    })
}

fn frame_of(sample: f32) -> [u8; 4] {
    let pcm = crate::stream::pcm16(&[sample, sample]);
    [pcm[0], pcm[1], pcm[2], pcm[3]]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gapless_successor_is_audible_once_the_receiver_reaches_it() {
    let fake = Fake::start(Behaviour::ReportsPosition).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    assert!(sink.confirms_gapless_advance());
    let tail = sink.gapless_tail_latency_micros().unwrap();
    sink.open(None, handoff(7, 48_000, None)).unwrap();

    until("the outgoing track's tail is reported", || {
        tail.load(Ordering::Relaxed) != u64::MAX
    })
    .await;
    assert_eq!(
        sink.audible_gapless_token(),
        None,
        "the receiver still plays the outgoing track"
    );
    until("the successor is audible", || {
        sink.audible_gapless_token() == Some(7)
    })
    .await;
    let (_, _, pcm) = fake.load(0).unwrap();
    let frames: Vec<_> = frames_of(&pcm).collect();
    let last = frames
        .iter()
        .rposition(|frame| **frame == frame_of(OUTGOING))
        .unwrap();
    assert_eq!(*frames[last + 1], frame_of(INCOMING), "no gap between them");
    assert!(
        frames.len() - last > 19_200,
        "the successor counted as heard only once the receiver had read past its buffer"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_successor_is_dropped_and_the_outgoing_tail_replayed() {
    let fake = Fake::start(Behaviour::ReportsPosition).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, handoff(7, 48_000, Some(5))).unwrap();

    until("the stream is loaded again", || fake.loads() == 2).await;
    until("the new stream is read", || {
        fake.load(1).is_some_and(|(_, _, pcm)| pcm.len() > 48_000)
    })
    .await;
    let (_, _, pcm) = fake.load(1).unwrap();
    assert!(
        frames_of(&pcm).all(|frame| *frame != frame_of(INCOMING)),
        "nothing of the cancelled successor"
    );
    assert!(
        frames_of(&pcm).any(|frame| *frame == frame_of(OUTGOING)),
        "the outgoing track's unheard tail plays"
    );
    assert_eq!(sink.audible_gapless_token(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_freeze_stops_the_feed_and_reports_what_is_unheard() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let asked = Arc::new(AtomicUsize::new(0));
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(asked.clone())).unwrap();
    until("half a second streamed", || fake.heard_len() > 96_000).await;

    // The fake never moves on from position 0: all that was streamed is unheard.
    let FreezeResult::Confirmed(unheard) = sink.freeze_for_move() else {
        panic!("the feed stops");
    };
    assert!(unheard >= Duration::from_millis(400), "{unheard:?}");
    until("the receiver is paused", || fake.received("PAUSE") == 1).await;
    let pulled = asked.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(asked.load(Ordering::Relaxed), pulled, "no audio taken");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_from_the_receivers_remote_holds_a_waiting_reload() {
    let fake = Fake::start(Behaviour::PausedFromRemote).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the receiver reported the pause from its remote", || {
        fake.received("GET_STATUS") >= 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    sink.now_playing(&track("Next", b"\xff\xd8 next"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.loads(), 1, "a load would play the receiver");
    sink.play().unwrap();
    until("the stream is loaded again", || fake.loads() == 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flush_then_play_then_new_track_load_once() {
    let fake = Fake::start(Behaviour::Plays).await;
    let link = TargetLink::detached();
    let mut sink = cast(&fake, &link).await.unwrap();
    sink.open(None, tone(Arc::default())).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;

    // An immediate load: the engine flushes, plays, and the track's metadata follows.
    sink.flush();
    sink.play().unwrap();
    sink.now_playing(&track("Next", b"\xff\xd8 next"));
    until("the stream is loaded again", || fake.loads() == 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fake.loads(), 2, "one load for both");
    let (load, _, _) = fake.load(1).unwrap();
    assert_eq!(load["media"]["metadata"]["title"], "Next");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_track_before_the_receiver_opened_the_first_keeps_the_replay() {
    let fake = Fake::start(Behaviour::SlowReload).await;
    let link = TargetLink::detached();
    let first = track("One", b"\xff\xd8 one");
    let mut sink = cast_showing(&fake, &link, Some(first.clone()))
        .await
        .unwrap();
    sink.now_playing(&first);
    sink.open(None, counting()).unwrap();
    until("half a second streamed", || fake.heard_len() > 96_000).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    sink.now_playing(&track("Two", b"\xff\xd8 two"));
    until("the stream is loaded again", || fake.loads() == 2).await;
    sink.now_playing(&track("Three", b"\xff\xd8 three"));
    until("the stream is loaded a third time", || fake.loads() == 3).await;
    until("the third stream is read", || {
        fake.load(2).is_some_and(|(_, _, pcm)| pcm.len() > 4_000)
    })
    .await;
    let (_, _, before) = fake.load(0).unwrap();
    let (_, _, after) = fake.load(2).unwrap();
    assert!(
        before.windows(64).any(|window| window == &after[..64]),
        "the third stream starts on audio the first carried and the receiver had not played"
    );
}

/// Checks a real receiver's device authentication without launching anything on it:
/// `KOPUZ_CAST_PROBE=192.168.1.20:8009 cargo test -p kopuz-cast -- --ignored real_receiver`.
#[tokio::test]
#[ignore = "needs a Cast receiver on the network"]
async fn a_real_receiver_authenticates() {
    let addresses = std::env::var("KOPUZ_CAST_PROBE").expect("KOPUZ_CAST_PROBE");
    for address in addresses.split(',') {
        let address: SocketAddr = address.trim().parse().expect("ip:port");
        let result = crate::session::probe(address, crate::session::Timing::default()).await;
        tracing::info!(%address, ?result, "probed");
        assert_eq!(result, Ok(()), "{address}");
    }
}
