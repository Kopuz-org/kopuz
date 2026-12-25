//! The control connection to a receiver: pairing, the two SETUPs and RECORD that open a
//! realtime audio stream, then FLUSH, volume and keep-alive requests until TEARDOWN.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use player::engine::{NowPlaying, TargetLink};
use plist::{Dictionary, Value};
use tokio::sync::{mpsc, oneshot};

use crate::crypto;
use crate::discovery::Device;
use crate::pairing::{self, Credentials};
use crate::rtp::{FRAMES, RATE};
use crate::rtsp::{self, Connection, Message, Request};
use crate::secure::Secure;

/// `type` of a realtime (as opposed to buffered) audio stream.
const REALTIME: u64 = 96;
/// `audioFormat` bit for ALAC at 44.1 kHz, 16 bits, two channels.
const ALAC_44100_16_2: u64 = 0x40000;
/// `ct`, the compression type: ALAC.
const ALAC: u64 = 2;

/// Why a receiver lets the stream's SETUP time out: no answer reached it on the timing port.
pub(crate) const UNTIMED: &str = "the receiver never took the stream: it checks this computer's \
    clock over UDP first, and no answer reached it. A firewall that blocks incoming connections \
    for kopuzd does this; on macOS, allow them in System Settings > Network > Firewall";

/// How long a session waits on the receiver.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    pub connect: Duration,
    /// For one request's answer.
    pub request: Duration,
    /// Between keep-alive requests; a receiver hears nothing else while paused.
    pub feedback: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(5),
            request: Duration::from_secs(5),
            feedback: Duration::from_secs(2),
        }
    }
}

/// Where the receiver takes the stream, from its answer to SETUP.
pub(crate) struct Stream {
    pub data: SocketAddr,
    pub control: SocketAddr,
    /// The key the stream's packets are sealed with.
    pub key: [u8; 32],
}

/// This sender's UDP ports the receiver is told about in SETUP.
pub(crate) struct Ports {
    pub timing: u16,
    pub control: u16,
}

enum Command {
    /// Drop queued audio from this packet on.
    Flush { sequence: u16, timestamp: u32 },
    /// In dB, -30 to 0, or -144 for muted.
    Volume(f32),
    /// Track details or artwork for what plays from this packet on.
    Show {
        sequence: u16,
        timestamp: u32,
        content_type: &'static str,
        body: Vec<u8>,
    },
}

/// A running session. Dropping it tears the stream down, ahead of any command still queued.
pub(crate) struct Session {
    commands: mpsc::UnboundedSender<Command>,
    _closed: oneshot::Sender<()>,
}

/// `address` at another port, keeping the interface a link-local IPv6 address needs.
pub(crate) fn at_port(mut address: SocketAddr, port: u16) -> SocketAddr {
    address.set_port(port);
    address
}

impl Session {
    /// Pairs, sets the stream up and has the receiver start taking it. A receiver that needs
    /// a PIN and has no `credentials` is refused before anything is sent.
    pub(crate) async fn start(
        device: &Device,
        credentials: Option<&Credentials>,
        ports: Ports,
        link: TargetLink,
        timing: Timing,
    ) -> Result<(Self, Stream), String> {
        if device.needs_pin && credentials.is_none() {
            return Err(format!(
                "{} plays only for a sender paired with its PIN",
                device.name
            ));
        }
        let mut connection = Connection::connect(device.address, timing.connect).await?;
        connection.timeout = timing.request;
        let secret = match credentials {
            Some(credentials) => pairing::verify(&mut connection, credentials)
                .await
                .map_err(|error| format!("pair-verify failed: {error}"))?,
            None => pairing::transient(&mut connection)
                .await
                .map_err(|error| format!("pairing failed: {error}"))?,
        };
        connection.encrypt(Secure::derived(
            &secret,
            "Control-Salt",
            "Control-Write-Encryption-Key",
            "Control-Read-Encryption-Key",
        )?);
        let local = connection.local_address()?.ip();
        let peer = connection.peer_address()?;
        let session_id = u32::from_be_bytes(crypto::random::<4>()?);
        let uri = format!("rtsp://{}/{session_id}", host(local));

        let answer = connection
            .exchange(Request::new("SETUP", &uri).plist(&sender(&ports)?)?)
            .await?;
        let answer = rtsp::plist(&answer.body)?;
        tracing::debug!(?answer, "AirPlay session SETUP");
        let events = port(answer.as_dictionary(), "eventPort")?;
        let events = open_events(at_port(peer, events), &secret, timing).await?;

        let key = crypto::random::<32>()?;
        let answer = connection
            .exchange(Request::new("SETUP", &uri).plist(&stream(&ports, &key, session_id))?)
            .await
            .map_err(|error| {
                // The receiver asks for the time before it answers, and waits for a reply.
                if error == rtsp::no_answer("SETUP") {
                    UNTIMED.to_string()
                } else {
                    error
                }
            })?;
        let streams = rtsp::plist(&answer.body)?;
        let first = streams
            .as_dictionary()
            .and_then(|answer| answer.get("streams"))
            .and_then(Value::as_array)
            .and_then(|streams| streams.first())
            .and_then(Value::as_dictionary);
        let stream = Stream {
            data: at_port(peer, port(first, "dataPort")?),
            control: at_port(peer, port(first, "controlPort")?),
            key,
        };
        connection.exchange(Request::new("RECORD", &uri)).await?;

        let (commands, received) = mpsc::unbounded_channel();
        let (closed, on_close) = oneshot::channel();
        tokio::spawn(run(
            connection, uri, received, on_close, events, link, timing,
        ));
        Ok((
            Self {
                commands,
                _closed: closed,
            },
            stream,
        ))
    }

    pub(crate) fn flush(&self, sequence: u16, timestamp: u32) {
        let _ = self.commands.send(Command::Flush {
            sequence,
            timestamp,
        });
    }

    /// `level` from 0 (muted) to 1, mapped onto the receiver's -30 to 0 dB.
    pub(crate) fn set_volume(&self, level: f32) {
        let level = level.clamp(0.0, 1.0);
        let db = if level == 0.0 {
            -144.0
        } else {
            -30.0 + 30.0 * level
        };
        let _ = self.commands.send(Command::Volume(db));
    }

    /// Has the receiver show `info` from the packet `(sequence, timestamp)` on.
    pub(crate) fn now_playing(&self, info: &NowPlaying, sequence: u16, timestamp: u32) {
        let _ = self.commands.send(Command::Show {
            sequence,
            timestamp,
            content_type: "application/x-dmap-tagged",
            body: track(info),
        });
        if let Some(artwork) = &info.artwork {
            let _ = self.commands.send(Command::Show {
                sequence,
                timestamp,
                content_type: artwork.mime,
                body: artwork.bytes.to_vec(),
            });
        }
    }
}

/// One DMAP item: a four-letter code, a big-endian length, the value.
fn dmap(code: &[u8; 4], value: &[u8]) -> Vec<u8> {
    let length = u32::try_from(value.len()).unwrap_or(u32::MAX);
    [&code[..], &length.to_be_bytes(), value].concat()
}

/// The title, artist and album as the DMAP listing item receivers read them from.
fn track(info: &NowPlaying) -> Vec<u8> {
    let fields = [
        (b"minm", &info.title),
        (b"asar", &info.artist),
        (b"asal", &info.album),
    ];
    let items: Vec<u8> = fields
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .flat_map(|(code, value)| dmap(code, value.as_bytes()))
        .collect();
    dmap(b"mlit", &items)
}

fn host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

fn port(answer: Option<&Dictionary>, key: &str) -> Result<u16, String> {
    answer
        .and_then(|answer| answer.get(key))
        .and_then(Value::as_unsigned_integer)
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)
        .ok_or_else(|| format!("SETUP answered without a {key}"))
}

fn dictionary(entries: Vec<(&str, Value)>) -> Value {
    Value::Dictionary(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

/// The first SETUP: who is sending, and where it answers NTP timing requests.
fn sender(ports: &Ports) -> Result<Value, String> {
    let [a, b, c, d, e] = crypto::random::<5>()?;
    // A locally administered address, new for every session.
    let mac = format!("02:{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}");
    Ok(dictionary(vec![
        ("deviceID", Value::from(mac.clone())),
        ("macAddress", Value::from(mac)),
        (
            "sessionUUID",
            Value::from(uuid::Uuid::new_v4().hyphenated().to_string().to_uppercase()),
        ),
        ("timingPort", Value::from(u64::from(ports.timing))),
        ("timingProtocol", Value::from("NTP")),
        ("isMultiSelectAirPlay", Value::from(true)),
        ("groupContainsGroupLeader", Value::from(false)),
        ("name", Value::from("Kopuz")),
        ("model", Value::from("Kopuz")),
        ("senderSupportsRelay", Value::from(false)),
        ("statsCollectionEnabled", Value::from(false)),
    ]))
}

/// The second SETUP: one realtime ALAC stream, its key, and where lost packets are asked for.
fn stream(ports: &Ports, key: &[u8; 32], session_id: u32) -> Value {
    let stream = dictionary(vec![
        ("type", Value::from(REALTIME)),
        ("audioFormat", Value::from(ALAC_44100_16_2)),
        ("ct", Value::from(ALAC)),
        ("sr", Value::from(u64::from(RATE))),
        ("spf", Value::from(FRAMES as u64)),
        ("audioMode", Value::from("default")),
        ("isMedia", Value::from(true)),
        ("latencyMin", Value::from(11_025u64)),
        ("latencyMax", Value::from(88_200u64)),
        ("controlPort", Value::from(u64::from(ports.control))),
        ("shk", Value::Data(key.to_vec())),
        ("supportsDynamicStreamID", Value::from(false)),
        ("streamConnectionID", Value::from(u64::from(session_id))),
    ]);
    dictionary(vec![("streams", Value::Array(vec![stream]))])
}

/// The event channel the receiver reports on; this sender only acknowledges what it says.
/// Its keys run the other way round from the control channel's.
async fn open_events(
    address: SocketAddr,
    secret: &[u8],
    timing: Timing,
) -> Result<Connection, String> {
    let mut events = Connection::connect(address, timing.connect)
        .await
        .map_err(|error| format!("the event channel: {error}"))?;
    events.encrypt(Secure::derived(
        secret,
        "Events-Salt",
        "Events-Read-Encryption-Key",
        "Events-Write-Encryption-Key",
    )?);
    Ok(events)
}

async fn acknowledge(events: &mut Connection, request: &Message) -> Result<(), String> {
    let mut headers = vec![("Audio-Latency".to_string(), "0".to_string())];
    if let Some(cseq) = request.header("CSeq") {
        headers.push(("CSeq".to_string(), cseq.to_string()));
    }
    let protocol = request.start.rsplit(' ').next().unwrap_or(rtsp::RTSP);
    let response = Message {
        start: format!("{protocol} 200 OK"),
        headers,
        body: Vec::new(),
    };
    events.write(&response.encode()).await
}

async fn teardown(connection: &mut Connection, uri: &str, timing: Timing) {
    let teardown = connection.send(Request::new("TEARDOWN", uri));
    if let Ok(Err(error)) = tokio::time::timeout(timing.request, teardown).await {
        tracing::debug!(%error, "AirPlay teardown");
    }
}

async fn run(
    mut connection: Connection,
    uri: String,
    mut commands: mpsc::UnboundedReceiver<Command>,
    mut closed: oneshot::Receiver<()>,
    mut events: Connection,
    link: TargetLink,
    timing: Timing,
) {
    let mut feedback = tokio::time::interval(timing.feedback);
    feedback.tick().await;
    let lost = |reason: String| {
        tracing::warn!(%reason, "AirPlay session ended");
        link.lost(reason);
    };
    loop {
        let request = tokio::select! {
            biased;
            _ = &mut closed => return teardown(&mut connection, &uri, timing).await,
            command = commands.recv() => match command {
                Some(Command::Flush { sequence, timestamp }) => Request::new("FLUSH", &uri)
                    .header("RTP-Info", format!("seq={sequence};rtptime={timestamp}")),
                Some(Command::Volume(db)) => Request::new("SET_PARAMETER", &uri)
                    .body("text/parameters", format!("volume: {db:.6}\r\n").into_bytes()),
                Some(Command::Show { sequence, timestamp, content_type, body }) => {
                    Request::new("SET_PARAMETER", &uri)
                        .header("RTP-Info", format!("seq={sequence};rtptime={timestamp}"))
                        .body(content_type, body)
                }
                None => return teardown(&mut connection, &uri, timing).await,
            },
            _ = feedback.tick() => Request::new("POST", "/feedback"),
            request = events.read() => {
                match request {
                    Ok(request) => {
                        tracing::debug!(start = %request.start, "AirPlay receiver event");
                        let acknowledged =
                            tokio::time::timeout(timing.request, acknowledge(&mut events, &request));
                        match acknowledged.await {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) => return lost(format!("the event channel: {error}")),
                            Err(_) => {
                                return lost(
                                    "the event channel stopped taking acknowledgements".to_string(),
                                );
                            }
                        }
                    }
                    Err(error) => return lost(format!("the event channel: {error}")),
                }
                continue;
            }
        };
        let what = format!("{} {}", request.method, request.uri);
        match connection.send(request).await {
            Ok(response) if response.status() == Some(200) => {}
            Ok(response) => {
                tracing::warn!(%what, answer = %response.start, "AirPlay receiver refused")
            }
            Err(error) => return lost(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_details_are_one_dmap_listing_item() {
        let info = NowPlaying {
            title: "Song".into(),
            artist: "Band".into(),
            album: String::new(),
            artwork: None,
        };
        let mut expected = b"mlit\0\0\0\x18".to_vec();
        expected.extend(b"minm\0\0\0\x04Song");
        expected.extend(b"asar\0\0\0\x04Band");
        assert_eq!(track(&info), expected, "an empty album is left out");
    }

    #[test]
    fn another_port_keeps_a_link_local_interface() {
        let peer: SocketAddr = "[fe80::1c2:3%7]:7000".parse().unwrap();
        let data = at_port(peer, 6001);
        assert_eq!(data, "[fe80::1c2:3%7]:6001".parse().unwrap());
        let SocketAddr::V6(data) = data else {
            panic!("{data}");
        };
        assert_eq!(data.scope_id(), 7);
    }
}
