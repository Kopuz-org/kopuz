//! The TLS connection to a receiver, driving a [`Controller`] until the cast ends.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use player::engine::TargetLink;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::sync::{Notify, oneshot};

use crate::auth::{self, Challenge, Trust};
use crate::controller::{Controller, Event};
use crate::frame::{CastMessage, Frames, encode};
use crate::message::{Out, PLATFORM, SENDER};

/// How long a cast waits on the receiver at each step.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    pub connect: Duration,
    /// From the connection to the receiver proving it is a Cast device.
    pub auth: Duration,
    /// From then to the media app answering the load.
    pub start: Duration,
    pub heartbeat: Duration,
    /// A receiver that sends nothing, not even a ping or a pong, for this long is gone.
    pub silence: Duration,
    pub poll: Duration,
    /// A receiver that stops reading its control connection for this long is gone.
    pub write: Duration,
    /// A receiver that has the stream open by no connection for this long is gone.
    pub reader: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(5),
            auth: Duration::from_secs(5),
            start: Duration::from_secs(20),
            heartbeat: Duration::from_secs(5),
            silence: Duration::from_secs(20),
            poll: Duration::from_secs(3),
            write: Duration::from_secs(5),
            reader: Duration::from_secs(15),
        }
    }
}
/// Readings outside this are a receiver that does not count the live stream's position from its start.
const PLAUSIBLE_LATENCY: std::ops::Range<f64> = 0.0..30.0;

/// Cast receivers present a short-lived self-signed TLS certificate, with no name to check. The
/// handshake still proves the receiver holds its key; [`authenticate`] then has the receiver
/// prove, with its Cast device certificate, that the certificate is its own.
#[derive(Debug)]
struct AnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

async fn connect_tls(
    address: SocketAddr,
    timeout: Duration,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, String> {
    #[expect(
        deprecated,
        reason = "rustls 0.23.48 deprecated ring for lack of PQ; kopuz uses the ring provider"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|error| error.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
        .with_no_client_auth();
    let connect = async {
        let tcp = TcpStream::connect(address).await?;
        tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(ServerName::IpAddress(address.ip().into()), tcp)
            .await
    };
    tokio::time::timeout(timeout, connect)
        .await
        .map_err(|_| "the receiver did not answer".to_string())?
        .map_err(|error| error.to_string())
}

/// Bounded, so a receiver that stops reading cannot stall the loop that notices it is gone.
async fn send(
    writer: &mut (impl AsyncWrite + Unpin),
    out: Vec<Out>,
    timeout: Duration,
) -> Result<(), String> {
    let write = async {
        for out in out {
            let message = CastMessage::text(
                SENDER,
                &out.destination,
                out.namespace,
                out.payload.to_string(),
            );
            writer.write_all(&encode(&message)).await?;
        }
        writer.flush().await
    };
    tokio::time::timeout(timeout, write)
        .await
        .map_err(|_| "the receiver stopped reading".to_string())?
        .map_err(|error| error.to_string())
}

/// Has the receiver prove it is a certified Cast device before it hears anything else, and
/// hands back what arrived after its answer.
async fn authenticate(
    tls: &mut tokio_rustls::client::TlsStream<TcpStream>,
    trust: &Trust,
    timing: Timing,
) -> Result<Frames, String> {
    let exchange = async {
        let peer = tls
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|certs| certs.first())
            .cloned()
            .ok_or_else(|| "it presented no TLS certificate".to_string())?;
        let challenge = Challenge::new()?;
        let message = CastMessage::binary(SENDER, PLATFORM, auth::NAMESPACE, challenge.message());
        tls.write_all(&encode(&message))
            .await
            .map_err(|error| error.to_string())?;
        tls.flush().await.map_err(|error| error.to_string())?;
        let mut frames = Frames::default();
        let mut buffer = vec![0u8; 16 * 1024];
        // Like Open Screen, the first message has to be the answer.
        let answer = loop {
            if let Some(message) = frames.next_message()? {
                break message;
            }
            match tls.read(&mut buffer).await {
                Ok(0) => return Err("it closed the connection".to_string()),
                Ok(read) => frames.push(&buffer[..read]),
                Err(error) => return Err(error.to_string()),
            }
        };
        if answer.namespace != auth::NAMESPACE {
            return Err(format!("it answered on {} instead", answer.namespace));
        }
        let reply = answer
            .payload_binary
            .ok_or_else(|| "its answer is empty".to_string())?;
        challenge.verify(&reply, &peer, trust)?;
        Ok(frames)
    };
    tokio::time::timeout(timing.auth, exchange)
        .await
        .unwrap_or_else(|_| Err("it did not answer in time".to_string()))
        .map_err(|reason| {
            format!("the receiver did not prove it is a certified Google Cast device: {reason}")
        })
}

/// Connects to a receiver and checks its device authentication, then disconnects. Nothing is
/// launched on it, so whatever it plays carries on.
#[cfg(test)]
pub(crate) async fn probe(address: SocketAddr, timing: Timing) -> Result<(), String> {
    let mut tls = connect_tls(address, timing.connect).await?;
    authenticate(&mut tls, &Trust::cast(), timing).await?;
    let _ = tokio::time::timeout(timing.write, tls.shutdown()).await;
    Ok(())
}

/// A running cast. Dropping it stops the receiver's app.
pub(crate) struct Session {
    stop: Option<oneshot::Sender<()>>,
    resume: Arc<Notify>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

impl Session {
    /// Connect, authenticate the receiver, launch the media app and have it load `url`; returns
    /// once it took the stream. A receiver that fails authentication is sent nothing more.
    pub(crate) async fn start(
        address: SocketAddr,
        url: String,
        content_type: &'static str,
        report: Report,
        trust: &Trust,
        timing: Timing,
    ) -> Result<Self, String> {
        let mut tls = connect_tls(address, timing.connect).await?;
        let frames = authenticate(&mut tls, trust, timing).await?;
        let (launched_tx, launched) = oneshot::channel();
        let (stop, stopped) = oneshot::channel();
        let resume = Arc::new(Notify::new());
        let controller = Controller::new(url, content_type);
        tokio::spawn(run(
            tls,
            frames,
            controller,
            launched_tx,
            stopped,
            resume.clone(),
            report,
            timing,
        ));
        match tokio::time::timeout(timing.start, launched).await {
            Ok(Ok(Ok(()))) => Ok(Self {
                stop: Some(stop),
                resume,
            }),
            Ok(Ok(Err(reason))) => Err(reason),
            Ok(Err(_)) => Err("the connection to the receiver ended".to_string()),
            Err(_) => Err("the receiver did not start its media player".to_string()),
        }
    }

    /// The player resumed; a receiver paused from its own controls is told to play.
    pub(crate) fn resume(&self) {
        self.resume.notify_one();
    }
}

/// Where a cast reports how far the receiver is and whether it is still there.
pub(crate) struct Report {
    pub streamed: Arc<AtomicU64>,
    pub latency_micros: Arc<AtomicU64>,
    pub link: TargetLink,
}

async fn run(
    tls: tokio_rustls::client::TlsStream<TcpStream>,
    mut frames: Frames,
    mut controller: Controller,
    launched: oneshot::Sender<Result<(), String>>,
    mut stopped: oneshot::Receiver<()>,
    resume: Arc<Notify>,
    report: Report,
    timing: Timing,
) {
    let (mut reader, mut writer) = tokio::io::split(tls);
    let mut launched = Some(launched);
    let lost = |launched: &mut Option<oneshot::Sender<Result<(), String>>>, reason: String| {
        tracing::warn!(%reason, "cast ended");
        match launched.take() {
            Some(launched) => {
                let _ = launched.send(Err(reason));
            }
            None => report.link.lost(reason),
        }
    };

    if let Err(error) = send(&mut writer, controller.start(), timing.write).await {
        return lost(&mut launched, error);
    }
    let mut buffer = vec![0u8; 16 * 1024];
    let mut heartbeat = tokio::time::interval(timing.heartbeat);
    let mut poll = tokio::time::interval(timing.poll);
    let mut heard = Instant::now();

    // Drain any frames pipelined right after the auth response before blocking on read.
    let drain_pending =
        async |frames: &mut Frames,
               controller: &mut Controller,
               writer: &mut tokio::io::WriteHalf<tokio_rustls::client::TlsStream<TcpStream>>,
               launched: &mut Option<oneshot::Sender<Result<(), String>>>|
               -> Result<(), String> {
            loop {
                let message = match frames.next_message() {
                    Ok(Some(message)) => message,
                    Ok(None) => return Ok(()),
                    Err(error) => return Err(error),
                };
                let (out, event) = controller.receive(
                    &message.source_id,
                    &message.namespace,
                    message.payload_utf8.as_deref().unwrap_or_default(),
                );
                send(writer, out, timing.write).await?;
                match event {
                    Some(Event::Started) => {
                        if let Some(tx) = launched.take() {
                            let _ = tx.send(Ok(()));
                        }
                    }
                    Some(Event::Held(held)) => report.link.held(held),
                    Some(Event::Position(played)) => {
                        let latency = crate::stream::streamed_secs(&report.streamed) - played;
                        if PLAUSIBLE_LATENCY.contains(&latency) {
                            report
                                .latency_micros
                                .store((latency * 1e6) as u64, Ordering::Relaxed);
                        }
                    }
                    Some(Event::Lost(reason)) => return Err(reason),
                    None => {}
                }
            }
        };

    if let Err(reason) =
        drain_pending(&mut frames, &mut controller, &mut writer, &mut launched).await
    {
        return lost(&mut launched, reason);
    }

    loop {
        tokio::select! {
            _ = &mut stopped => {
                let _ = send(&mut writer, controller.stop(), timing.write).await;
                let _ = tokio::time::timeout(timing.write, writer.shutdown()).await;
                return;
            }
            read = reader.read(&mut buffer) => {
                let read = match read {
                    Ok(0) => return lost(&mut launched, "the receiver closed the connection".to_string()),
                    Ok(read) => read,
                    Err(error) => return lost(&mut launched, error.to_string()),
                };
                heard = Instant::now();
                frames.push(&buffer[..read]);
                if let Err(reason) = drain_pending(&mut frames, &mut controller, &mut writer, &mut launched).await {
                    return lost(&mut launched, reason);
                }
            }
            _ = heartbeat.tick() => {
                if heard.elapsed() > timing.silence {
                    return lost(&mut launched, "the receiver stopped answering".to_string());
                }
                if let Err(error) = send(&mut writer, vec![Out::ping()], timing.write).await {
                    return lost(&mut launched, error);
                }
            }
            _ = resume.notified() => {
                if let Err(error) = send(&mut writer, controller.resume(), timing.write).await {
                    return lost(&mut launched, error);
                }
            }
            _ = poll.tick() => {
                if let Err(error) = send(&mut writer, controller.poll(), timing.write).await {
                    return lost(&mut launched, error);
                }
            }
        }
    }
}
