//! A receiver in this process: TLS and CASTV2 framing on a local port, answering the device
//! authentication challenge with test credentials, launching the media app on request and
//! fetching the stream it is told to load, as a real one does.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use player::engine::{AudioSink as _, CallbackOutput, DataCallbackFactory, TargetLink};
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
}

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

struct Fake {
    address: SocketAddr,
    /// The PCM read from the stream, header excluded.
    heard: Arc<Mutex<Vec<u8>>>,
    stopped: Arc<AtomicBool>,
    told_to_play: Arc<AtomicBool>,
    /// Every message type it received after authentication, in order.
    received: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    async fn start(behaviour: Behaviour) -> Self {
        Self::start_with(behaviour, Credentials::Trusted).await
    }

    async fn start_with(behaviour: Behaviour, credentials: Credentials) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let told_to_play = Arc::new(AtomicBool::new(false));
        let received = Arc::new(Mutex::new(Vec::new()));
        let acceptor = acceptor();
        let seen = Seen {
            heard: heard.clone(),
            stopped: stopped.clone(),
            told_to_play: told_to_play.clone(),
            received: received.clone(),
        };
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let tls = acceptor.accept(tcp).await.unwrap();
            serve(tls, behaviour, credentials, seen).await;
        });
        Self {
            address,
            heard,
            stopped,
            told_to_play,
            received,
        }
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
        self.heard.lock().unwrap().iter().any(|byte| *byte != 0)
    }

    fn heard_len(&self) -> usize {
        self.heard.lock().unwrap().len()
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

fn media_status(request: &Value, state: &str) -> Value {
    json!({
        "type": "MEDIA_STATUS",
        "requestId": request,
        "status": [{ "mediaSessionId": 1, "playerState": state, "currentTime": 0 }],
    })
}

struct Seen {
    heard: Arc<Mutex<Vec<u8>>>,
    stopped: Arc<AtomicBool>,
    told_to_play: Arc<AtomicBool>,
    received: Arc<Mutex<Vec<String>>>,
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
    let Seen {
        heard,
        stopped,
        told_to_play,
        received,
    } = seen;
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
            received
                .lock()
                .unwrap()
                .push(payload["type"].as_str().unwrap_or_default().to_string());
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
                    if behaviour != Behaviour::NeverFetches {
                        let url = payload["media"]["contentId"].as_str().unwrap().to_string();
                        tokio::spawn(fetch(url, heard.clone(), behaviour));
                    }
                    quiet = behaviour == Behaviour::GoesQuiet;
                    if behaviour == Behaviour::PausedFromRemote {
                        state = "PAUSED";
                    }
                    Some(reply("web-1", MEDIA, media_status(&request, "BUFFERING")))
                }
                "GET_STATUS" => Some(reply("web-1", MEDIA, media_status(&request, state))),
                "PLAY" => {
                    told_to_play.store(true, Ordering::Relaxed);
                    state = "PLAYING";
                    Some(reply("web-1", MEDIA, media_status(&request, state)))
                }
                "STOP" => {
                    stopped.store(true, Ordering::Relaxed);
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

/// Opens the stream and reads past the WAV header; what comes after goes to `heard`.
async fn open(url: &str) -> TcpStream {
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
        connection.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    connection
}

async fn fetch(url: String, heard: Arc<Mutex<Vec<u8>>>, behaviour: Behaviour) {
    let mut connection = open(&url).await;
    let mut buffer = vec![0u8; 4096];
    if behaviour == Behaviour::Refetches {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let again = open(&url).await;
        drop(std::mem::replace(&mut connection, again));
    }
    loop {
        match connection.read(&mut buffer).await {
            Ok(0) | Err(_) => return,
            Ok(read) => heard.lock().unwrap().extend_from_slice(&buffer[..read]),
        }
    }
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
    let trust = Trust::only(auth::tests::ROOT, auth::tests::test_time());
    CastSink::connect_with(
        &fake.device(),
        link.clone(),
        "cast:fake".into(),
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
        fake.stopped.load(Ordering::Relaxed)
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
    // The receiver reports the pause at the next poll; until then a resume has nothing to undo.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !fake.told_to_play.load(Ordering::Relaxed) {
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
            fake.received.lock().unwrap().is_empty(),
            "{credentials:?}: the receiver was sent {:?}",
            fake.received.lock().unwrap()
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
