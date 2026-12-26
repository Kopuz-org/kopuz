//! AirPlay 2 receivers on the LAN as targets. One that asks for a code is paired once, and
//! the credentials that pairing yields are kept in the daemon's credential store.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use airplay::{AirPlaySink, Credentials, Device, Discovery, PREFIX, Pairing};
use api::{ApiError, ErrorCode, OutputKind};
use player::engine::{AudioSink, TargetLink};

use super::{Target, TargetBackend};
use crate::CredentialStore;

/// How long a started pairing waits for its code before it is dropped.
const PAIRING_WINDOW: Duration = Duration::from_secs(300);

/// The receivers, and the two halves of pairing with one.
#[async_trait::async_trait]
pub trait Receivers: Send + Sync + 'static {
    type Pairing: Send + 'static;

    fn devices(&self) -> Vec<Device>;

    async fn start_pairing(&self, device: &Device) -> Result<Self::Pairing, String>;

    async fn finish_pairing(
        &self,
        pairing: Self::Pairing,
        code: &str,
    ) -> Result<Credentials, String>;

    async fn connect(
        &self,
        device: &Device,
        credentials: Option<&Credentials>,
        link: TargetLink,
        route: String,
    ) -> Result<Box<dyn AudioSink>, String>;
}

/// The receivers mDNS finds.
pub struct Lan(Discovery);

#[async_trait::async_trait]
impl Receivers for Lan {
    type Pairing = Pairing;

    fn devices(&self) -> Vec<Device> {
        self.0.devices()
    }

    async fn start_pairing(&self, device: &Device) -> Result<Pairing, String> {
        Pairing::start(device).await
    }

    async fn finish_pairing(&self, pairing: Pairing, code: &str) -> Result<Credentials, String> {
        pairing.finish(code).await
    }

    async fn connect(
        &self,
        device: &Device,
        credentials: Option<&Credentials>,
        link: TargetLink,
        route: String,
    ) -> Result<Box<dyn AudioSink>, String> {
        let sink = AirPlaySink::connect(device, credentials, link, route).await?;
        Ok(Box::new(sink))
    }
}

/// A pairing whose receiver shows its code now.
struct InFlight<P> {
    receiver: String,
    name: String,
    start: u64,
    pairing: P,
}

/// One pairing at a time: a newer start replaces it.
struct Pairings<P> {
    /// The newest start, which alone may fill `in_flight`.
    started: u64,
    in_flight: Option<InFlight<P>>,
}

type Slot<P> = Arc<Mutex<Pairings<P>>>;

pub struct AirPlay<R: Receivers = Lan> {
    receivers: R,
    credentials: CredentialStore,
    pairings: Slot<R::Pairing>,
}

impl AirPlay {
    pub fn start(credentials: CredentialStore) -> Result<Self, String> {
        Discovery::start().map(|discovery| Self::over(Lan(discovery), credentials))
    }
}

impl<R: Receivers> AirPlay<R> {
    fn over(receivers: R, credentials: CredentialStore) -> Self {
        Self {
            receivers,
            credentials,
            pairings: Arc::new(Mutex::new(Pairings {
                started: 0,
                in_flight: None,
            })),
        }
    }

    fn stored(&self, receiver: &str) -> Option<(String, Credentials)> {
        let text = self.credentials.snapshot().airplay.remove(receiver)?;
        let parsed = text
            .parse()
            .inspect_err(|error| {
                tracing::warn!(%receiver, %error, "a stored AirPlay pairing does not parse");
            })
            .ok()?;
        Some((text, parsed))
    }

    fn device(&self, id: &str) -> Result<Device, ApiError> {
        id.strip_prefix(PREFIX)
            .and_then(|id| {
                self.receivers
                    .devices()
                    .into_iter()
                    .find(|device| device.id == id)
            })
            .ok_or_else(|| ApiError::not_found("that AirPlay receiver is no longer on the network"))
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Pairings<R::Pairing>> {
        self.pairings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn start_pairing(&self, id: &str) -> Result<(), ApiError> {
        let device = self.device(id)?;
        if !device.needs_pin {
            return Err(ApiError::invalid_input(format!(
                "{} plays without pairing",
                device.name
            )));
        }
        // Reserved and cleared together, so an older start can never clear a newer pairing.
        // A receiver pairs with one sender at a time, so the old connection closes first.
        let start = {
            let mut slot = self.slot();
            slot.started += 1;
            slot.in_flight = None;
            slot.started
        };
        let pairing = self
            .receivers
            .start_pairing(&device)
            .await
            .map_err(|reason| {
                ApiError::internal(format!("{} did not start pairing: {reason}", device.name))
            })?;
        {
            let mut slot = self.slot();
            if slot.started != start {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "a newer pairing started; enter the code it shows",
                ));
            }
            slot.in_flight = Some(InFlight {
                receiver: device.id,
                name: device.name,
                start,
                pairing,
            });
        }
        let pairings = Arc::downgrade(&self.pairings);
        tokio::spawn(async move {
            tokio::time::sleep(PAIRING_WINDOW).await;
            if let Some(pairings) = pairings.upgrade() {
                let mut slot = pairings.lock().unwrap_or_else(PoisonError::into_inner);
                if slot
                    .in_flight
                    .as_ref()
                    .is_some_and(|pairing| pairing.start == start)
                {
                    slot.in_flight = None;
                }
            }
        });
        Ok(())
    }

    async fn finish_pairing(&self, id: &str, code: &str) -> Result<(), ApiError> {
        let receiver = id
            .strip_prefix(PREFIX)
            .ok_or_else(|| ApiError::not_found("no such AirPlay receiver"))?;
        let in_flight = self
            .slot()
            .in_flight
            .take_if(|pairing| pairing.receiver == receiver)
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::Conflict,
                    "no pairing with that receiver is waiting for a code; start it again",
                )
            })?;
        let credentials = self
            .receivers
            .finish_pairing(in_flight.pairing, code)
            .await
            .map_err(|reason| {
                if airplay::refused(&reason) {
                    ApiError::invalid_input(format!(
                        "{} did not accept that code; pair again for a new one",
                        in_flight.name
                    ))
                } else {
                    ApiError::internal(format!("pairing with {} failed: {reason}", in_flight.name))
                }
            })?;
        self.credentials
            .update(|held| {
                held.airplay
                    .insert(in_flight.receiver.clone(), credentials.to_string());
            })
            .await
            .map_err(|error| ApiError::internal(format!("could not keep the pairing: {error}")))?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl<R: Receivers> TargetBackend for AirPlay<R> {
    fn prefix(&self) -> &'static str {
        PREFIX
    }

    fn label(&self) -> &'static str {
        "AirPlay"
    }

    fn targets(&self) -> Vec<Target> {
        let paired = self.credentials.snapshot().airplay;
        self.receivers
            .devices()
            .into_iter()
            .map(|device| Target {
                id: format!("{PREFIX}{}", device.id),
                pairing: device.needs_pin
                    && paired
                        .get(&device.id)
                        .is_none_or(|text| text.parse::<Credentials>().is_err()),
                name: device.name,
                kind: OutputKind::AirPlay,
            })
            .collect()
    }

    async fn connect(&self, id: &str, link: TargetLink) -> Result<Box<dyn AudioSink>, ApiError> {
        let device = self.device(id)?;
        let stored = self.stored(&device.id);
        let credentials = stored.as_ref().map(|(_, parsed)| parsed);
        let connected = self
            .receivers
            .connect(&device, credentials, link.clone(), id.to_string())
            .await;
        match connected {
            Ok(sink) => Ok(sink),
            // The receiver forgot this computer, or a reset gave it a new identity this
            // computer must not trust: either way the stored pairing is dead weight.
            Err(reason)
                if let Some((used, _)) = stored.as_ref()
                    && (airplay::refused(&reason) || airplay::changed(&reason)) =>
            {
                self.credentials
                    .update(|held| {
                        if held.airplay.get(&device.id) == Some(used) {
                            held.airplay.remove(&device.id);
                        }
                    })
                    .await
                    .map_err(|error| {
                        ApiError::internal(format!("could not drop the pairing: {error}"))
                    })?;
                if !device.needs_pin && airplay::refused(&reason) {
                    return self
                        .receivers
                        .connect(&device, None, link, id.to_string())
                        .await
                        .map_err(|reason| {
                            ApiError::internal(format!(
                                "could not play on {}: {reason}",
                                device.name
                            ))
                        });
                }
                let why = if airplay::changed(&reason) {
                    "was reset or replaced since it was paired"
                } else {
                    "no longer knows this computer"
                };
                let next = if device.needs_pin {
                    "pair with it again"
                } else {
                    "try connecting again"
                };
                Err(ApiError::invalid_input(format!(
                    "{} {why}; {next}",
                    device.name
                )))
            }
            Err(reason) => Err(ApiError::internal(format!(
                "could not play on {}: {reason}",
                device.name
            ))),
        }
    }

    async fn pair(&self, id: &str, code: Option<String>) -> Result<(), ApiError> {
        match code {
            None => self.start_pairing(id).await,
            Some(code) => self.finish_pairing(id, &code).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::targets::Targets;

    const CODE: &str = "1234";

    /// Receivers that pair with [`CODE`], answering a wrong one as a HomePod does.
    struct Fake {
        devices: Vec<Device>,
        starts: AtomicUsize,
        /// Holds the first start until notified.
        held: Mutex<Option<Arc<tokio::sync::Notify>>>,
        /// Why connecting fails.
        refusal: Mutex<String>,
        /// Allow transient (`credentials == None`) connects to succeed.
        allow_transient: std::sync::atomic::AtomicBool,
        transient_connects: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl Receivers for Fake {
        type Pairing = String;

        fn devices(&self) -> Vec<Device> {
            self.devices.clone()
        }

        async fn start_pairing(&self, device: &Device) -> Result<String, String> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            let held = self.held.lock().unwrap().take();
            if let Some(gate) = held {
                gate.notified().await;
            }
            Ok(device.id.clone())
        }

        async fn connect(
            &self,
            _device: &Device,
            credentials: Option<&Credentials>,
            _link: TargetLink,
            _route: String,
        ) -> Result<Box<dyn AudioSink>, String> {
            if credentials.is_none() && self.allow_transient.load(Ordering::SeqCst) {
                self.transient_connects.fetch_add(1, Ordering::SeqCst);
                return Ok(Box::new(player::engine::NullSink::new()));
            }
            Err(self.refusal.lock().unwrap().clone())
        }

        async fn finish_pairing(
            &self,
            _receiver: String,
            code: &str,
        ) -> Result<Credentials, String> {
            if code != CODE {
                return Err(format!("pair-setup M4: {}", airplay::REFUSED));
            }
            format!("{}:{}:01:02", "ab".repeat(32), "cd".repeat(32)).parse()
        }
    }

    fn device(id: &str, name: &str, needs_pin: bool) -> Device {
        Device {
            id: id.into(),
            name: name.into(),
            model: None,
            address: ([127, 0, 0, 1], 7000).into(),
            needs_pin,
        }
    }

    async fn store() -> (CredentialStore, db::Db, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("airplay.db")).await.expect("db");
        let store = CredentialStore::load(&database).await.expect("credentials");
        (store, database, dir)
    }

    fn backend(credentials: CredentialStore) -> Arc<AirPlay<Fake>> {
        Arc::new(AirPlay::over(
            Fake {
                devices: vec![
                    device("HP", "Kitchen HomePod", true),
                    device("TV", "Living Room", false),
                ],
                starts: AtomicUsize::new(0),
                held: Mutex::new(None),
                refusal: Mutex::new("no receiver answers in tests".into()),
                allow_transient: std::sync::atomic::AtomicBool::new(false),
                transient_connects: AtomicUsize::new(0),
            },
            credentials,
        ))
    }

    fn paired() -> Credentials {
        format!("{}:{}:01:02", "ab".repeat(32), "cd".repeat(32))
            .parse()
            .unwrap()
    }

    fn pairing(targets: &Targets) -> Vec<(String, bool)> {
        targets
            .devices(None)
            .into_iter()
            .map(|device| (device.id, device.pairing))
            .collect()
    }

    #[tokio::test]
    async fn receivers_are_listed_and_only_an_unpaired_pin_one_asks_for_pairing() {
        let (credentials, _database, _dir) = store().await;
        let targets = Targets::new(vec![backend(credentials)]);

        let devices = targets.devices(Some("airplay:TV"));

        assert!(
            devices.iter().all(
                |device| device.kind == "AirPlay" && device.output == Some(OutputKind::AirPlay)
            )
        );
        assert!(
            devices
                .iter()
                .any(|device| device.id == "airplay:TV" && device.active)
        );
        assert_eq!(
            pairing(&targets),
            [("airplay:HP".into(), true), ("airplay:TV".into(), false)]
        );
    }

    #[tokio::test]
    async fn pairing_with_the_shown_code_keeps_the_credentials() {
        let (credentials, database, _dir) = store().await;
        let targets = Targets::new(vec![backend(credentials)]);

        targets.pair("airplay:HP", None).await.expect("start");
        targets
            .pair("airplay:HP", Some(CODE.into()))
            .await
            .expect("finish");

        assert_eq!(
            pairing(&targets),
            [("airplay:HP".into(), false), ("airplay:TV".into(), false)]
        );
        let reloaded = CredentialStore::load(&database).await.expect("reload");
        let kept = reloaded.snapshot().airplay;
        let text = kept.get("HP").expect("the pairing is stored");
        assert!(text.parse::<Credentials>().is_ok(), "{text}");
    }

    #[tokio::test]
    async fn a_wrong_code_is_refused_and_pairing_starts_over() {
        let (credentials, _database, _dir) = store().await;
        let airplay = backend(credentials.clone());
        let targets = Targets::new(vec![airplay.clone()]);

        targets.pair("airplay:HP", None).await.expect("start");
        let wrong = targets
            .pair("airplay:HP", Some("0000".into()))
            .await
            .expect_err("a wrong code");
        assert_eq!(wrong.code, ErrorCode::InvalidInput, "{wrong:?}");
        assert!(credentials.snapshot().airplay.is_empty());
        assert_eq!(pairing(&targets)[0], ("airplay:HP".into(), true));

        let spent = targets
            .pair("airplay:HP", Some(CODE.into()))
            .await
            .expect_err("the refused pairing is over");
        assert_eq!(spent.code, ErrorCode::Conflict, "{spent:?}");

        targets.pair("airplay:HP", None).await.expect("start again");
        targets
            .pair("airplay:HP", Some(CODE.into()))
            .await
            .expect("finish");
        assert_eq!(airplay.receivers.starts.load(Ordering::SeqCst), 2);
        assert_eq!(pairing(&targets)[0], ("airplay:HP".into(), false));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_start_overtaken_by_a_newer_one_says_so_and_leaves_it_waiting() {
        let (credentials, _database, _dir) = store().await;
        let airplay = backend(credentials);
        let gate = Arc::new(tokio::sync::Notify::new());
        *airplay.receivers.held.lock().unwrap() = Some(gate.clone());

        let older = tokio::spawn({
            let airplay = airplay.clone();
            async move { airplay.pair("airplay:HP", None).await }
        });
        while airplay.receivers.starts.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        airplay.pair("airplay:HP", None).await.expect("newer start");
        gate.notify_one();
        let older = older.await.unwrap().expect_err("overtaken");
        assert_eq!(older.code, ErrorCode::Conflict, "{older:?}");

        airplay
            .pair("airplay:HP", Some(CODE.into()))
            .await
            .expect("the newer pairing still waits for its code");
    }

    #[tokio::test]
    async fn a_receiver_that_no_longer_matches_its_pairing_asks_for_a_new_one() {
        let (credentials, _database, _dir) = store().await;
        credentials
            .update(|held| {
                held.airplay.insert("HP".into(), paired().to_string());
            })
            .await
            .unwrap();
        let airplay = backend(credentials.clone());
        let targets = Targets::new(vec![airplay.clone()]);
        assert_eq!(pairing(&targets)[0], ("airplay:HP".into(), false));
        *airplay.receivers.refusal.lock().unwrap() = format!(
            "pair-verify failed: {}: it signs with another key",
            airplay::CHANGED
        );

        let Err(error) = airplay.connect("airplay:HP", TargetLink::detached()).await else {
            panic!("connected to a changed receiver");
        };
        assert_eq!(error.code, ErrorCode::InvalidInput, "{error:?}");
        assert!(error.message.contains("pair with it again"), "{error:?}");
        assert!(credentials.snapshot().airplay.is_empty());
        assert_eq!(pairing(&targets)[0], ("airplay:HP".into(), true));
    }

    #[tokio::test]
    async fn a_receiver_without_a_pin_or_a_cast_device_does_not_pair() {
        let (credentials, _database, _dir) = store().await;
        let targets = Targets::new(vec![backend(credentials)]);

        let open = targets
            .pair("airplay:TV", None)
            .await
            .expect_err("no PIN to pair with");
        assert_eq!(open.code, ErrorCode::InvalidInput);
        let unknown = targets
            .pair("cast:tv", None)
            .await
            .expect_err("no backend owns it");
        assert_eq!(unknown.code, ErrorCode::NotFound);
    }

    #[tokio::test]
    async fn an_open_receiver_with_stale_credentials_falls_back_to_transient_connect() {
        let (credentials, _database, _dir) = store().await;
        credentials
            .update(|held| {
                held.airplay.insert("TV".into(), paired().to_string());
            })
            .await
            .unwrap();
        let airplay = backend(credentials.clone());
        *airplay.receivers.refusal.lock().unwrap() =
            format!("pair-verify failed: {}", airplay::REFUSED);
        airplay
            .receivers
            .allow_transient
            .store(true, Ordering::SeqCst);

        let connected = airplay.connect("airplay:TV", TargetLink::detached()).await;
        assert!(connected.is_ok(), "transient fallback should succeed");
        assert!(credentials.snapshot().airplay.is_empty());
        assert_eq!(
            airplay.receivers.transient_connects.load(Ordering::SeqCst),
            1
        );
    }
}
