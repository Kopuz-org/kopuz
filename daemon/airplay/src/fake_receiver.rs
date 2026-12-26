//! A receiver in this process: HAP pairing (transient, or with a PIN and pair-verify after),
//! the encrypted control channel, SETUP, RECORD and the rest on a local port, an event
//! channel, an NTP timing request before it takes the stream, and the stream itself
//! decrypted and decoded from ALAC, as a HomePod or an Apple TV does.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use player::engine::{
    AudioSink as _, CallbackOutput, DataCallbackFactory, FreezeResult, TargetLink,
};
use plist::Value;
use ring::agreement::{self, EphemeralPrivateKey, X25519};
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
use tokio::net::{TcpListener, UdpSocket};

use crate::crypto::{self, Key};
use crate::discovery::Device;
use crate::pairing::{Credentials, Pairing};
use crate::rtp::{self, CHANNELS, FRAMES};
use crate::rtsp::{self, Connection, Message};
use crate::secure::Secure;
use crate::session::Timing;
use crate::sink::AirPlaySink;
use crate::srp;
use crate::timeline::LATENCY;
use crate::tlv::{self, Items};

const ID: &[u8] = b"AA:BB:CC:00:11:22";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Plays,
    /// Plays, and once reports a packet lost that it then waits to have resent.
    LosesAPacket,
    /// Plays, then closes the control connection.
    HangsUp,
    /// Never hears this sender's clock, as behind a firewall, so never answers the stream's SETUP.
    Untimed,
    /// Sends events without end and reads none of the acknowledgements.
    FloodsEvents,
    /// Takes a while to answer each SET_PARAMETER.
    SlowParameters,
}

#[derive(Default)]
struct Seen {
    /// Every request after pairing, as `METHOD uri`.
    requests: Mutex<Vec<String>>,
    /// Every pairing request, as its path.
    pairing: Mutex<Vec<String>>,
    samples: Mutex<Vec<i16>>,
    /// Each packet still to be played or already played, by RTP time: a flush drops those
    /// the receiver had not started yet.
    kept: Mutex<Vec<(u16, u32, Vec<i16>)>>,
    timing_answered: AtomicBool,
    syncs: AtomicUsize,
    resent: AtomicUsize,
    event_acknowledged: AtomicBool,
    flushes: Mutex<Vec<String>>,
    parameters: Mutex<Vec<String>>,
}

struct Fake {
    address: SocketAddr,
    seen: Arc<Seen>,
    keys: Arc<Keys>,
    needs_pin: bool,
}

/// What a receiver that pairs with a PIN keeps between connections.
struct Keys {
    pin: &'static str,
    signer: Ed25519KeyPair,
    paired: Mutex<Vec<(Vec<u8>, Vec<u8>)>>,
}

impl Fake {
    async fn start(behaviour: Behaviour, pin: Option<&'static str>) -> Self {
        Self::signing(behaviour, pin, 5).await
    }

    /// A receiver whose long-term key comes from `seed`: another seed is the same receiver
    /// after a reset.
    async fn signing(behaviour: Behaviour, pin: Option<&'static str>, seed: u8) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen: Arc<Seen> = Arc::default();
        let keys = Arc::new(Keys {
            pin: pin.unwrap_or("3939"),
            signer: Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap(),
            paired: Mutex::default(),
        });
        let (into, held) = (seen.clone(), keys.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let connection = Connection::over(stream, Duration::from_secs(5));
                tokio::spawn(serve(connection, behaviour, into.clone(), held.clone()));
            }
        });
        Self {
            address,
            seen,
            keys,
            needs_pin: pin.is_some(),
        }
    }

    fn device(&self) -> Device {
        Device {
            id: String::from_utf8_lossy(ID).into_owned(),
            name: "Fake".into(),
            model: Some("AudioAccessory5,1".into()),
            address: self.address,
            needs_pin: self.needs_pin,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.seen.requests.lock().unwrap().clone()
    }

    fn heard_sound(&self) -> bool {
        self.seen
            .samples
            .lock()
            .unwrap()
            .iter()
            .any(|sample| *sample != 0)
    }

    fn heard(&self) -> usize {
        self.seen.samples.lock().unwrap().len()
    }

    /// The left channel of what the receiver plays, flushes taken into account.
    fn played(&self) -> Vec<i16> {
        self.seen
            .kept
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(_, _, samples)| samples.iter().step_by(CHANNELS).copied())
            .collect()
    }

    fn flushes(&self) -> usize {
        self.seen.flushes.lock().unwrap().len()
    }
}

async fn respond(connection: &mut Connection, request: &Message, status: &str, body: Vec<u8>) {
    let protocol = request.start.rsplit(' ').next().unwrap_or(rtsp::RTSP);
    let response = Message {
        start: format!("{protocol} {status}"),
        headers: vec![(
            "CSeq".to_string(),
            request.header("CSeq").unwrap_or("0").to_string(),
        )],
        body,
    };
    connection.write(&response.encode()).await.unwrap();
}

/// Pair-setup and pair-verify state of one connection.
#[derive(Default)]
struct PairState {
    server: Option<srp::Server>,
    transient: bool,
    key: Vec<u8>,
    verify: Option<(Vec<u8>, Vec<u8>, Vec<u8>)>,
}

async fn serve(mut connection: Connection, behaviour: Behaviour, seen: Arc<Seen>, keys: Arc<Keys>) {
    let mut pairing = PairState::default();
    let mut secret: Option<Vec<u8>> = None;
    let mut timing_port = 0;
    let mut tasks = Vec::new();
    while let Ok(request) = connection.read().await {
        let mut parts = request.start.split(' ');
        let (method, uri) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        if uri.starts_with("/pair-") {
            seen.pairing.lock().unwrap().push(uri.to_string());
            let items = Items::decode(&request.body).unwrap();
            let (answer, encrypt) = match uri {
                "/pair-pin-start" => (Vec::new(), None),
                "/pair-setup" => pair_setup(&mut pairing, &items, &keys),
                _ => pair_verify(&mut pairing, &items, &keys),
            };
            respond(&mut connection, &request, "200 OK", answer).await;
            if let Some(shared) = encrypt {
                connection.encrypt(
                    Secure::derived(
                        &shared,
                        "Control-Salt",
                        "Control-Read-Encryption-Key",
                        "Control-Write-Encryption-Key",
                    )
                    .unwrap(),
                );
                secret = Some(shared);
            }
            continue;
        }
        if secret.is_none() {
            respond(&mut connection, &request, "403 Forbidden", Vec::new()).await;
            continue;
        }
        seen.requests
            .lock()
            .unwrap()
            .push(format!("{method} {uri}"));
        let body = match method {
            "SETUP" => {
                let setup = rtsp::plist(&request.body).unwrap();
                let setup = setup.as_dictionary().unwrap();
                match setup.get("streams").and_then(Value::as_array) {
                    None => {
                        timing_port = setup["timingPort"].as_unsigned_integer().unwrap() as u16;
                        let events = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
                        let port = events.local_addr().unwrap().port();
                        let (seen, secret) = (seen.clone(), secret.clone().unwrap_or_default());
                        tasks.push(tokio::spawn(event_channel(events, secret, seen, behaviour)));
                        plist(vec![("eventPort", Value::from(u64::from(port)))])
                    }
                    Some(_) if behaviour == Behaviour::Untimed => {
                        std::future::pending::<()>().await;
                        continue;
                    }
                    Some(streams) => {
                        // A receiver measures the sender's clock before it takes the stream.
                        ask_the_time(timing_port, &seen).await;
                        let stream = streams[0].as_dictionary().unwrap();
                        let stream_key = stream["shk"].as_data().unwrap().to_vec();
                        let control = stream["controlPort"].as_unsigned_integer().unwrap() as u16;
                        let data = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
                        let ours = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
                        let (data_port, control_port) = (
                            data.local_addr().unwrap().port(),
                            ours.local_addr().unwrap().port(),
                        );
                        let ours = Arc::new(ours);
                        let key = Key::new(&stream_key).unwrap();
                        tasks.push(tokio::spawn(take_audio(
                            data,
                            ours.clone(),
                            control,
                            key,
                            behaviour,
                            seen.clone(),
                        )));
                        tasks.push(tokio::spawn(take_control(
                            ours,
                            Key::new(&stream_key).unwrap(),
                            seen.clone(),
                        )));
                        let stream = plist_value(vec![
                            ("type", Value::from(96u64)),
                            ("dataPort", Value::from(u64::from(data_port))),
                            ("controlPort", Value::from(u64::from(control_port))),
                        ]);
                        plist(vec![("streams", Value::Array(vec![stream]))])
                    }
                }
            }
            "FLUSH" => {
                let info = request.header("RTP-Info").unwrap_or_default().to_string();
                // Packets before `seq` that the receiver has not started, a latency behind
                // `rtptime`, are dropped; `seq` and later ones may already be in.
                let field = |name: &str| {
                    info.split(';')
                        .find_map(|part| part.strip_prefix(name))
                        .and_then(|value| value.parse::<u32>().ok())
                };
                if let (Some(first), Some(rtptime)) = (field("seq="), field("rtptime=")) {
                    let heard = rtptime.wrapping_sub(LATENCY);
                    seen.kept.lock().unwrap().retain(|(sequence, time, _)| {
                        let before =
                            (first as u16).wrapping_sub(*sequence).wrapping_sub(1) < 1 << 15;
                        !before || time.wrapping_sub(heard) >= 1 << 31
                    });
                }
                seen.flushes.lock().unwrap().push(info);
                Vec::new()
            }
            "SET_PARAMETER" => {
                if behaviour == Behaviour::SlowParameters {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
                let text = match request.header("Content-Type") {
                    Some("text/parameters") => {
                        String::from_utf8_lossy(&request.body).trim().to_string()
                    }
                    other => format!(
                        "{} {} bytes at {}",
                        other.unwrap_or_default(),
                        request.body.len(),
                        request.header("RTP-Info").unwrap_or("no RTP-Info")
                    ),
                };
                seen.parameters.lock().unwrap().push(text);
                Vec::new()
            }
            _ => Vec::new(),
        };
        respond(&mut connection, &request, "200 OK", body).await;
        if method == "RECORD" && behaviour == Behaviour::HangsUp {
            tokio::time::sleep(Duration::from_millis(300)).await;
            break;
        }
        if method == "TEARDOWN" {
            break;
        }
    }
    for task in tasks {
        task.abort();
    }
}

fn plist_value(entries: Vec<(&str, Value)>) -> Value {
    Value::Dictionary(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn plist(entries: Vec<(&str, Value)>) -> Vec<u8> {
    let mut body = Vec::new();
    plist_value(entries).to_writer_binary(&mut body).unwrap();
    body
}

/// Answers one pair-setup message; returns the reply and, once a transient pairing is
/// done, the secret the control channel is encrypted with from then on.
fn pair_setup(state: &mut PairState, items: &Items, keys: &Keys) -> (Vec<u8>, Option<Vec<u8>>) {
    match items.get(tlv::STATE) {
        Some([1]) => {
            state.transient = items.get(tlv::FLAGS) == Some(&[tlv::TRANSIENT]);
            let pin = if state.transient { "3939" } else { keys.pin };
            let server = srp::Server::new(pin, &[0x11; 16], &[0x22; 32]);
            let reply = tlv::encode(&[
                (tlv::STATE, &[2]),
                (tlv::SALT, &[0x11; 16]),
                (tlv::PUBLIC_KEY, &server.public),
            ]);
            state.server = Some(server);
            (reply, None)
        }
        Some([3]) => {
            let server = state.server.as_ref().unwrap();
            let verified = server.verify(
                items.get(tlv::PUBLIC_KEY).unwrap(),
                items.get(tlv::PROOF).unwrap(),
            );
            match verified {
                Ok((key, proof)) => {
                    let reply = tlv::encode(&[(tlv::STATE, &[4]), (tlv::PROOF, &proof)]);
                    state.key.clone_from(&key);
                    (reply, state.transient.then_some(key))
                }
                Err(_) => (tlv::encode(&[(tlv::STATE, &[4]), (tlv::ERROR, &[2])]), None),
            }
        }
        Some([5]) => {
            let session = Key::new(&crypto::derive(
                "Pair-Setup-Encrypt-Salt",
                "Pair-Setup-Encrypt-Info",
                &state.key,
            ))
            .unwrap();
            let inner = session
                .open(
                    crypto::label(b"PS-Msg05"),
                    &[],
                    items.get(tlv::ENCRYPTED_DATA).unwrap(),
                )
                .unwrap();
            let inner = Items::decode(&inner).unwrap();
            let (id, ltpk) = (
                inner.get(tlv::IDENTIFIER).unwrap(),
                inner.get(tlv::PUBLIC_KEY).unwrap(),
            );
            let x = crypto::derive(
                "Pair-Setup-Controller-Sign-Salt",
                "Pair-Setup-Controller-Sign-Info",
                &state.key,
            );
            UnparsedPublicKey::new(&ED25519, ltpk)
                .verify(
                    &[&x[..], id, ltpk].concat(),
                    inner.get(tlv::SIGNATURE).unwrap(),
                )
                .unwrap();
            keys.paired
                .lock()
                .unwrap()
                .push((id.to_vec(), ltpk.to_vec()));
            let x = crypto::derive(
                "Pair-Setup-Accessory-Sign-Salt",
                "Pair-Setup-Accessory-Sign-Info",
                &state.key,
            );
            let public = keys.signer.public_key().as_ref();
            let signature = keys.signer.sign(&[&x[..], ID, public].concat());
            let inner = tlv::encode(&[
                (tlv::IDENTIFIER, ID),
                (tlv::PUBLIC_KEY, public),
                (tlv::SIGNATURE, signature.as_ref()),
            ]);
            let sealed = session.seal(crypto::label(b"PS-Msg06"), &[], &inner);
            (
                tlv::encode(&[(tlv::STATE, &[6]), (tlv::ENCRYPTED_DATA, &sealed)]),
                None,
            )
        }
        other => panic!("pair-setup state {other:?}"),
    }
}

fn pair_verify(state: &mut PairState, items: &Items, keys: &Keys) -> (Vec<u8>, Option<Vec<u8>>) {
    match items.get(tlv::STATE) {
        Some([1]) => {
            let theirs = items.get(tlv::PUBLIC_KEY).unwrap().to_vec();
            let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).unwrap();
            let ours = private.compute_public_key().unwrap().as_ref().to_vec();
            let shared = agreement::agree_ephemeral(
                private,
                &agreement::UnparsedPublicKey::new(&X25519, &theirs),
                <[u8]>::to_vec,
            )
            .unwrap();
            let session = Key::new(&crypto::derive(
                "Pair-Verify-Encrypt-Salt",
                "Pair-Verify-Encrypt-Info",
                &shared,
            ))
            .unwrap();
            let signature = keys.signer.sign(&[&ours[..], ID, &theirs].concat());
            let inner = tlv::encode(&[(tlv::IDENTIFIER, ID), (tlv::SIGNATURE, signature.as_ref())]);
            let sealed = session.seal(crypto::label(b"PV-Msg02"), &[], &inner);
            let reply = tlv::encode(&[
                (tlv::STATE, &[2]),
                (tlv::PUBLIC_KEY, &ours),
                (tlv::ENCRYPTED_DATA, &sealed),
            ]);
            state.verify = Some((shared, ours, theirs));
            (reply, None)
        }
        Some([3]) => {
            let (shared, ours, theirs) = state.verify.take().unwrap();
            let session = Key::new(&crypto::derive(
                "Pair-Verify-Encrypt-Salt",
                "Pair-Verify-Encrypt-Info",
                &shared,
            ))
            .unwrap();
            let inner = session
                .open(
                    crypto::label(b"PV-Msg03"),
                    &[],
                    items.get(tlv::ENCRYPTED_DATA).unwrap(),
                )
                .unwrap();
            let inner = Items::decode(&inner).unwrap();
            let id = inner.get(tlv::IDENTIFIER).unwrap();
            let paired = keys.paired.lock().unwrap();
            let Some((_, ltpk)) = paired.iter().find(|(known, _)| known == id) else {
                return (tlv::encode(&[(tlv::STATE, &[4]), (tlv::ERROR, &[2])]), None);
            };
            let signed = UnparsedPublicKey::new(&ED25519, ltpk).verify(
                &[&theirs[..], id, &ours].concat(),
                inner.get(tlv::SIGNATURE).unwrap(),
            );
            match signed {
                Ok(()) => (tlv::encode(&[(tlv::STATE, &[4])]), Some(shared)),
                Err(_) => (tlv::encode(&[(tlv::STATE, &[4]), (tlv::ERROR, &[2])]), None),
            }
        }
        other => panic!("pair-verify state {other:?}"),
    }
}

/// Accepts the sender's event connection and sends it one request it must acknowledge.
async fn event_channel(
    listener: TcpListener,
    secret: Vec<u8>,
    seen: Arc<Seen>,
    behaviour: Behaviour,
) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut events = Connection::over(stream, Duration::from_secs(5));
    events.encrypt(
        Secure::derived(
            &secret,
            "Events-Salt",
            "Events-Write-Encryption-Key",
            "Events-Read-Encryption-Key",
        )
        .unwrap(),
    );
    let request = |cseq: u64| Message {
        start: "POST /command RTSP/1.0".into(),
        headers: vec![("CSeq".into(), cseq.to_string())],
        body: Vec::new(),
    };
    if behaviour == Behaviour::FloodsEvents {
        let mut cseq = 0;
        loop {
            cseq += 1;
            if events.write(&request(cseq).encode()).await.is_err() {
                return;
            }
            if cseq % 256 == 0 {
                tokio::task::yield_now().await;
            }
        }
    }
    events.write(&request(1).encode()).await.unwrap();
    if let Ok(answer) = events.read().await
        && answer.status() == Some(200)
        && answer.header("CSeq") == Some("1")
    {
        seen.event_acknowledged.store(true, Ordering::Relaxed);
    }
    // Held open for as long as the stream runs.
    let _ = events.read().await;
}

async fn ask_the_time(port: u16, seen: &Seen) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let mut request = [0u8; 32];
    request[0] = 0x80;
    request[1] = 0xD2;
    request[24..32].copy_from_slice(&0x0102_0304_0506_0708u64.to_be_bytes());
    socket
        .send_to(&request, (Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let mut reply = [0u8; 64];
    if let Ok(Ok(read)) =
        tokio::time::timeout(Duration::from_secs(1), socket.recv(&mut reply)).await
        && read == 32
        && reply[1] == 0xD3
        && reply[8..16] == 0x0102_0304_0506_0708u64.to_be_bytes()
    {
        seen.timing_answered.store(true, Ordering::Relaxed);
    }
}

/// The ALAC samples in one audio packet as sent: header, sealed payload, nonce.
fn open_packet(key: &Key, packet: &[u8]) -> Option<Vec<i16>> {
    let (head, rest) = packet.split_at_checked(12)?;
    let (sealed, nonce) = rest.split_at_checked(rest.len().checked_sub(8)?)?;
    let nonce = u64::from_le_bytes(nonce.try_into().ok()?);
    let payload = key
        .open(crypto::counter(nonce), &head[4..12], sealed)
        .ok()?;
    rtp::tests::unalac(&payload)
}

async fn take_audio(
    data: UdpSocket,
    control: Arc<UdpSocket>,
    sender_control: u16,
    key: Key,
    behaviour: Behaviour,
    seen: Arc<Seen>,
) {
    let mut packet = vec![0u8; 4096];
    let mut count = 0;
    while let Ok(read) = data.recv(&mut packet).await {
        count += 1;
        if behaviour == Behaviour::LosesAPacket && count == 10 {
            let sequence = [packet[2], packet[3]];
            let request = [0x80, 0xD5, 0, 1, sequence[0], sequence[1], 0, 1];
            control
                .send_to(&request, (Ipv4Addr::LOCALHOST, sender_control))
                .await
                .unwrap();
            continue;
        }
        if let Some(samples) = open_packet(&key, &packet[..read]) {
            assert_eq!(samples.len(), FRAMES * CHANNELS);
            let sequence = u16::from_be_bytes([packet[2], packet[3]]);
            let time = u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]);
            seen.samples.lock().unwrap().extend(&samples);
            seen.kept.lock().unwrap().push((sequence, time, samples));
        }
    }
}

async fn take_control(control: Arc<UdpSocket>, key: Key, seen: Arc<Seen>) {
    let mut packet = vec![0u8; 4096];
    while let Ok(read) = control.recv(&mut packet).await {
        match packet[1] & 0x7F {
            0x54 => {
                seen.syncs.fetch_add(1, Ordering::Relaxed);
            }
            0x56 if open_packet(&key, &packet[4..read]).is_some() => {
                seen.resent.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

/// A callback that plays a steady tone.
fn tone() -> DataCallbackFactory {
    Box::new(move |_| {
        Box::new(move |data: &mut [f32]| {
            data.fill(0.25);
            CallbackOutput {
                samples: data.len(),
                ..CallbackOutput::default()
            }
        })
    })
}

/// The sample a numbered callback writes for frame `number`, as the receiver decodes it.
fn number(frame: usize) -> i16 {
    (frame % 16_000) as i16
}

/// A callback that numbers its frames, so a gap or a repeat shows in what is played.
fn numbered() -> DataCallbackFactory {
    let mut frame = 0;
    Box::new(move |_| {
        Box::new(move |data: &mut [f32]| {
            for pair in data.chunks_mut(CHANNELS) {
                pair.fill((f32::from(number(frame)) + 0.5) / f32::from(i16::MAX));
                frame += 1;
            }
            CallbackOutput {
                samples: data.len(),
                ..CallbackOutput::default()
            }
        })
    })
}

/// What one step of a [`scripted`] callback hands over.
#[derive(Clone, Copy)]
struct Step {
    frames: usize,
    level: f32,
    output: CallbackOutput,
}

/// A callback that plays `steps` in order, one per call that takes audio, then nothing.
fn scripted(steps: Vec<Step>, taken: Arc<Mutex<Vec<Instant>>>) -> DataCallbackFactory {
    let mut steps = steps.into_iter();
    Box::new(move |_| {
        Box::new(move |data: &mut [f32]| {
            if data.is_empty() {
                return CallbackOutput::default();
            }
            let Some(step) = steps.next() else {
                return CallbackOutput {
                    eof: true,
                    ..CallbackOutput::default()
                };
            };
            let samples = (step.frames * CHANNELS).min(data.len());
            data[..samples].fill(step.level);
            taken.lock().unwrap().push(Instant::now());
            CallbackOutput {
                samples,
                ..step.output
            }
        })
    })
}

fn level(level: f32) -> i16 {
    (level * f32::from(i16::MAX)) as i16
}

async fn until(description: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting until {description}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn timing() -> Timing {
    Timing {
        feedback: Duration::from_millis(100),
        ..Timing::default()
    }
}

async fn connect(
    fake: &Fake,
    credentials: Option<&Credentials>,
    link: &TargetLink,
) -> Result<AirPlaySink, String> {
    AirPlaySink::connect_with(
        &fake.device(),
        credentials,
        link.clone(),
        "airplay:fake".into(),
        timing(),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_receiver_plays_what_the_engine_hands_over_until_the_stream_ends() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let link = TargetLink::detached();
    let mut sink = connect(&fake, None, &link).await.unwrap();
    assert_eq!(
        *fake.seen.pairing.lock().unwrap(),
        ["/pair-pin-start", "/pair-setup", "/pair-setup"],
        "transient pairing"
    );
    assert!(fake.seen.timing_answered.load(Ordering::Relaxed));
    sink.open(None, tone()).unwrap();

    until("the receiver hears the tone", || fake.heard_sound()).await;
    let expected = (0.25 * f32::from(i16::MAX)) as i16;
    assert!(
        fake.seen
            .samples
            .lock()
            .unwrap()
            .iter()
            .all(|sample| *sample == expected)
    );
    until("a sync packet arrives", || {
        fake.seen.syncs.load(Ordering::Relaxed) > 0
    })
    .await;
    until("the event is acknowledged", || {
        fake.seen.event_acknowledged.load(Ordering::Relaxed)
    })
    .await;
    until("a keep-alive arrives", || {
        fake.requests().contains(&"POST /feedback".to_string())
    })
    .await;
    assert!(!link.is_lost());
    drop(sink);
    until("the stream is torn down", || {
        fake.requests()
            .iter()
            .any(|request| request.starts_with("TEARDOWN"))
    })
    .await;
    let requests: Vec<String> = fake
        .requests()
        .into_iter()
        .filter(|request| !request.contains("/feedback"))
        .map(|request| request.split(' ').next().unwrap_or_default().to_string())
        .collect();
    assert_eq!(requests, ["SETUP", "SETUP", "RECORD", "TEARDOWN"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_setup_left_unanswered_names_the_firewall() {
    let fake = Fake::start(Behaviour::Untimed, None).await;
    let error = AirPlaySink::connect_with(
        &fake.device(),
        None,
        TargetLink::detached(),
        "airplay:fake".into(),
        Timing {
            request: Duration::from_millis(300),
            ..timing()
        },
    )
    .await
    .err()
    .expect("the stream is never set up");
    assert_eq!(error, crate::session::UNTIMED);
    assert!(error.contains("Firewall"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_pauses_one_during_the_replay_play_every_frame_once_in_order() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let link = TargetLink::detached();
    let mut sink = connect(&fake, None, &link).await.unwrap();
    sink.open(None, numbered()).unwrap();
    // Past the latency, so the pause takes back a full buffer.
    until("the receiver takes audio", || {
        fake.heard() > RATE_FRAMES * CHANNELS * 2
    })
    .await;

    sink.pause();
    until("the receiver is flushed", || fake.flushes() == 1).await;
    let flush = fake.seen.flushes.lock().unwrap()[0].clone();
    assert!(
        flush.starts_with("seq=") && flush.contains(";rtptime="),
        "{flush}"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    let paused = fake.heard();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.heard(), paused, "nothing is sent while paused");

    sink.play().unwrap();
    // Paused again while what the first pause held is still being sent.
    tokio::time::sleep(Duration::from_millis(300)).await;
    sink.pause();
    until("the receiver is flushed again", || fake.flushes() == 2).await;
    sink.play().unwrap();
    until("well past both replays", || {
        fake.played().len() > RATE_FRAMES * 4
    })
    .await;
    drop(sink);

    let played = fake.played();
    let first_wrong = played
        .iter()
        .enumerate()
        .find(|(frame, sample)| **sample != number(*frame));
    assert_eq!(first_wrong, None, "of {} frames", played.len());
}

const RATE_FRAMES: usize = crate::rtp::RATE as usize;

#[tokio::test(flavor = "multi_thread")]
async fn a_gapless_successor_follows_without_silence_and_counts_once_heard() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    let outgoing = |frames| Step {
        frames,
        level: 0.25,
        output: CallbackOutput::default(),
    };
    let mut steps: Vec<Step> = (0..40).map(|_| outgoing(FRAMES)).collect();
    // The outgoing track ends mid-packet; the engine then waits on the actor once.
    steps.push(Step {
        output: CallbackOutput {
            gapless_boundary: Some(2),
            ..CallbackOutput::default()
        },
        ..outgoing(100)
    });
    steps.push(Step {
        output: CallbackOutput {
            gapless_boundary: Some(2),
            ..CallbackOutput::default()
        },
        ..outgoing(0)
    });
    let incoming = Step {
        frames: FRAMES,
        level: 0.5,
        output: CallbackOutput {
            gapless_pcm: Some(2),
            ..CallbackOutput::default()
        },
    };
    steps.extend(std::iter::repeat_n(incoming, 400));
    let taken: Arc<Mutex<Vec<Instant>>> = Arc::default();
    sink.open(None, scripted(steps, taken.clone())).unwrap();
    assert!(sink.confirms_gapless_advance());

    until("the successor is taken", || {
        taken.lock().unwrap().len() > 43
    })
    .await;
    let successor_taken = taken.lock().unwrap()[42];
    assert_eq!(sink.audible_gapless_token(), None);
    let tail = sink
        .gapless_tail_latency_micros()
        .expect("a tail")
        .load(Ordering::Acquire);
    assert!(tail > 0 && tail < 1_600_000, "{tail}");
    until("the successor is heard", || {
        sink.audible_gapless_token() == Some(2)
    })
    .await;
    assert!(
        successor_taken.elapsed() >= Duration::from_millis(1_400),
        "announced {:?} after it was taken",
        successor_taken.elapsed()
    );
    drop(sink);

    let played = fake.played();
    let start = played.iter().position(|sample| *sample != 0).unwrap();
    let audio = &played[start..start + 40 * FRAMES + 100 + 150 * FRAMES];
    let (outgoing, incoming) = audio.split_at(40 * FRAMES + 100);
    assert!(outgoing.iter().all(|sample| *sample == level(0.25)));
    assert!(incoming.iter().all(|sample| *sample == level(0.5)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_handoff_plays_the_whole_outgoing_track_and_none_of_the_successor() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    let mut steps: Vec<Step> = (0..60)
        .map(|_| Step {
            frames: FRAMES,
            level: 0.25,
            output: CallbackOutput::default(),
        })
        .collect();
    steps.push(Step {
        frames: 0,
        level: 0.0,
        output: CallbackOutput {
            gapless_boundary: Some(2),
            ..CallbackOutput::default()
        },
    });
    steps.extend((0..20).map(|_| Step {
        frames: FRAMES,
        level: 0.5,
        output: CallbackOutput {
            gapless_pcm: Some(2),
            ..CallbackOutput::default()
        },
    }));
    steps.push(Step {
        frames: 0,
        level: 0.0,
        output: CallbackOutput {
            cancelled_gapless: Some(2),
            eof: true,
            ..CallbackOutput::default()
        },
    });
    sink.open(None, scripted(steps, Arc::default())).unwrap();

    until("the receiver is flushed for the cancel", || {
        fake.flushes() == 1
    })
    .await;
    until("the outgoing track has played out", || {
        sink.output_drained() == Some(true)
    })
    .await;
    assert!(sink.audible_gapless_token().is_none());
    drop(sink);
    let played = fake.played();
    assert!(!played.contains(&level(0.5)), "the successor was heard");
    let outgoing = played
        .iter()
        .filter(|sample| **sample == level(0.25))
        .count();
    assert_eq!(outgoing, 60 * FRAMES);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_freezes_the_stream_with_what_was_not_heard() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.open(None, tone()).unwrap();
    tokio::time::sleep(Duration::from_millis(2_000)).await;

    let FreezeResult::Confirmed(unheard) = sink.freeze_for_move() else {
        panic!("the pump answers");
    };
    let latency = Duration::from_secs_f64(f64::from(LATENCY) / f64::from(crate::rtp::RATE));
    assert!(
        unheard > latency - Duration::from_millis(50) && unheard <= latency,
        "{unheard:?}"
    );
    until("the receiver is flushed", || fake.flushes() == 1).await;
    let frozen = fake.heard();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.heard(), frozen, "a frozen stream takes no more audio");
}

#[tokio::test(flavor = "multi_thread")]
async fn audio_held_over_a_pause_is_not_drained_until_the_resume_plays_it() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    let steps = (0..20)
        .map(|_| Step {
            frames: FRAMES,
            level: 0.25,
            output: CallbackOutput::default(),
        })
        .collect();
    sink.open(None, scripted(steps, Arc::default())).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    sink.pause();
    until("the receiver is flushed", || fake.flushes() == 1).await;
    assert_eq!(sink.output_drained(), Some(false));

    sink.play().unwrap();
    let resumed = Instant::now();
    until("the held audio is heard", || {
        sink.output_drained() == Some(true)
    })
    .await;
    assert!(
        resumed.elapsed() >= Duration::from_millis(1_400),
        "drained {:?} after the resume",
        resumed.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_stream_reopens_without_what_its_pause_held() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.open(None, tone()).unwrap();
    until("the receiver takes audio", || {
        fake.heard() > FRAMES * CHANNELS * 20
    })
    .await;
    sink.pause();
    until("the receiver is flushed", || fake.flushes() == 1).await;
    sink.close();
    let closed = fake.heard();

    let louder: DataCallbackFactory = Box::new(|_| {
        Box::new(|data: &mut [f32]| {
            data.fill(0.5);
            CallbackOutput {
                samples: data.len(),
                ..CallbackOutput::default()
            }
        })
    });
    sink.open(None, louder).unwrap();
    until("the new stream is sent", || {
        fake.heard() > closed + FRAMES * CHANNELS * 20
    })
    .await;
    let after = fake.seen.samples.lock().unwrap()[closed..].to_vec();
    assert!(after.iter().all(|sample| *sample == level(0.5)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_seek_flushes_what_the_receiver_holds() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.open(None, tone()).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;
    sink.flush();
    until("the receiver is flushed", || {
        !fake.seen.flushes.lock().unwrap().is_empty()
    })
    .await;
    let heard = fake.heard();
    until("the stream carries on", || fake.heard() > heard).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_packet_is_sent_again() {
    let fake = Fake::start(Behaviour::LosesAPacket, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.open(None, tone()).unwrap();
    until("the lost packet is resent", || {
        fake.seen.resent.load(Ordering::Relaxed) == 1
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_volume_goes_to_the_receiver_in_decibels() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.set_volume(f32::NAN);
    sink.set_volume(0.5);
    until("first volume arrives", || {
        fake.seen.parameters.lock().unwrap().len() == 1
    })
    .await;
    sink.set_volume(0.0);
    until("second volume arrives", || {
        fake.seen.parameters.lock().unwrap().len() == 2
    })
    .await;
    assert_eq!(
        *fake.seen.parameters.lock().unwrap(),
        ["volume: -15.000000", "volume: -144.000000"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_receiver_is_shown_the_track_and_its_artwork() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.open(None, tone()).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;
    sink.now_playing(&player::engine::NowPlaying {
        title: "Song".into(),
        artist: "Band".into(),
        album: "Record".into(),
        artwork: Some(player::engine::Artwork {
            bytes: Arc::from(&[0xFF, 0xD8, 0xFF][..]),
            mime: "image/jpeg",
        }),
    });
    until("both arrive", || {
        fake.seen.parameters.lock().unwrap().len() == 2
    })
    .await;
    let shown = fake.seen.parameters.lock().unwrap().clone();
    assert!(
        shown[0].starts_with("application/x-dmap-tagged 46 bytes at seq="),
        "{shown:?}"
    );
    assert!(
        shown[1].starts_with("image/jpeg 3 bytes at seq="),
        "{shown:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_hangs_up_is_lost() {
    let fake = Fake::start(Behaviour::HangsUp, None).await;
    let link = TargetLink::detached();
    let _sink = connect(&fake, None, &link).await.unwrap();
    until("the stream is lost", || link.is_lost()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_that_needs_a_pin_is_sent_nothing_without_credentials() {
    let fake = Fake::start(Behaviour::Plays, Some("1234")).await;
    let error = connect(&fake, None, &TargetLink::detached())
        .await
        .err()
        .expect("refused");
    assert!(error.contains("PIN"), "{error}");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fake.seen.pairing.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_with_the_pin_gives_credentials_that_play_later() {
    let fake = Fake::start(Behaviour::Plays, Some("1234")).await;
    let pairing = Pairing::start(&fake.device()).await.unwrap();
    let credentials = pairing.finish("1234\n").await.unwrap();
    let stored: Credentials = credentials.to_string().parse().unwrap();

    let mut sink = connect(&fake, Some(&stored), &TargetLink::detached())
        .await
        .unwrap();
    assert!(!fake.keys.paired.lock().unwrap().is_empty());
    assert_eq!(
        *fake.seen.pairing.lock().unwrap(),
        [
            "/pair-pin-start",
            "/pair-setup",
            "/pair-setup",
            "/pair-setup",
            "/pair-verify",
            "/pair-verify"
        ]
    );
    sink.open(None, tone()).unwrap();
    until("the receiver hears the tone", || fake.heard_sound()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_pin_or_unknown_credentials_are_refused() {
    let fake = Fake::start(Behaviour::Plays, Some("1234")).await;
    let pairing = Pairing::start(&fake.device()).await.unwrap();
    let error = pairing.finish("4321").await.expect_err("refused");
    assert!(crate::refused(&error), "{error}");

    let pairing = Pairing::start(&fake.device()).await.unwrap();
    let credentials = pairing.finish("1234").await.unwrap();
    fake.keys.paired.lock().unwrap().clear();
    let error = connect(&fake, Some(&credentials), &TargetLink::detached())
        .await
        .err()
        .expect("forgotten");
    assert!(crate::refused(&error), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_or_different_receiver_is_not_trusted_with_the_pairing() {
    let fake = Fake::start(Behaviour::Plays, Some("1234")).await;
    let pairing = Pairing::start(&fake.device()).await.unwrap();
    let credentials = pairing.finish("1234").await.unwrap();

    let reset = Fake::signing(Behaviour::Plays, Some("1234"), 6).await;
    let error = connect(&reset, Some(&credentials), &TargetLink::detached())
        .await
        .err()
        .expect("another key");
    assert!(crate::changed(&error), "{error}");
    assert!(!crate::refused(&error), "{error}");
    assert!(
        reset.requests().is_empty(),
        "nothing set up: {:?}",
        reset.requests()
    );

    let stranger = crate::pairing::tests::credentials();
    let error = connect(&fake, Some(&stranger), &TargetLink::detached())
        .await
        .err()
        .expect("another identity");
    assert!(crate::changed(&error), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_event_channel_that_stops_reading_loses_the_stream() {
    let fake = Fake::start(Behaviour::FloodsEvents, None).await;
    let link = TargetLink::detached();
    let _sink = AirPlaySink::connect_with(
        &fake.device(),
        None,
        link.clone(),
        "airplay:fake".into(),
        Timing {
            request: Duration::from_millis(300),
            ..timing()
        },
    )
    .await
    .unwrap();
    until("the stream is lost", || link.is_lost()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_sink_tears_down_ahead_of_queued_commands() {
    let fake = Fake::start(Behaviour::SlowParameters, None).await;
    let sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    for _ in 0..20 {
        sink.set_volume(0.5);
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    let dropped = Instant::now();
    drop(sink);
    until("the stream is torn down", || {
        fake.requests()
            .iter()
            .any(|request| request.starts_with("TEARDOWN"))
    })
    .await;
    assert!(
        dropped.elapsed() < Duration::from_millis(1_500),
        "{:?}",
        dropped.elapsed()
    );
    assert!(fake.seen.parameters.lock().unwrap().len() < 20);
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_playing_sink_flushes_the_receiver() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.open(None, tone()).unwrap();
    until("the receiver hears the tone", || {
        fake.heard() > FRAMES * CHANNELS * 20
    })
    .await;

    sink.close();
    until("close flushes the receiver", || fake.flushes() >= 1).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let after_close = fake.heard();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(fake.heard(), after_close, "no audio sent after close");
}

#[tokio::test(flavor = "multi_thread")]
async fn rapid_volume_updates_coalesce_and_flush_jumps_ahead() {
    let fake = Fake::start(Behaviour::SlowParameters, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    sink.set_volume(0.1);
    tokio::time::sleep(Duration::from_millis(20)).await;
    for step in 2..=10 {
        sink.set_volume(step as f32 / 10.0);
    }
    sink.flush();

    until("flush completes promptly", || fake.flushes() == 1).await;
    until("latest coalesced volume arrives", || {
        fake.seen
            .parameters
            .lock()
            .unwrap()
            .last()
            .is_some_and(|last| last == "volume: 0.000000")
    })
    .await;
    let requests = fake.requests();
    let flush_idx = requests
        .iter()
        .position(|req| req.starts_with("FLUSH "))
        .expect("flush request");
    let last_param = requests
        .iter()
        .rposition(|req| req.starts_with("SET_PARAMETER "))
        .expect("set_parameter request");
    let param_count = fake.seen.parameters.lock().unwrap().len();
    assert!(
        param_count <= 3,
        "expected coalesced volume updates, saw {param_count}"
    );
    assert!(
        flush_idx < last_param,
        "flush should be prioritized ahead of coalesced parameters: {requests:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn initial_now_playing_uses_seeded_sequence_and_origin() {
    let fake = Fake::start(Behaviour::Plays, None).await;
    let mut sink = connect(&fake, None, &TargetLink::detached()).await.unwrap();
    let (seq, rtptime) = sink.next_rtp_info();
    assert!(seq != 0 || rtptime != 0);
    sink.now_playing(&player::engine::NowPlaying {
        title: "Opening".into(),
        artist: "Artist".into(),
        album: "Album".into(),
        artwork: None,
    });
    until("metadata arrives", || {
        fake.seen.parameters.lock().unwrap().len() == 1
    })
    .await;
    let shown = fake.seen.parameters.lock().unwrap()[0].clone();
    assert!(
        shown.contains(&format!("at seq={seq};rtptime=")),
        "expected seeded sequence {seq}, got {shown}"
    );
}
