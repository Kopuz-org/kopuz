//! Finds AirPlay 2 receivers on the LAN over mDNS (`_airplay._tcp`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, SocketAddr, SocketAddrV6, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mdns_sd::{ScopedIp, ServiceDaemon, ServiceEvent};

use crate::rtsp::{self, Message};

const SERVICE: &str = "_airplay._tcp.local.";

/// `features` bits: it plays audio, and it pairs over HAP (system, HomeKit or CoreUtils
/// pairing). A receiver without the latter only speaks legacy RAOP.
const AUDIO: u64 = 1 << 9;
const HAP_PAIRING: u64 = (1 << 43) | (1 << 46) | (1 << 48);
/// `flags` bits: a PIN is needed, or a one-time pairing with one; a password is set.
const PIN: u64 = 0x8;
const ONE_TIME_PAIRING: u64 = 0x200;
const PASSWORD: u64 = 0x80;
/// How long a receiver has to say its name, from connecting to the last byte.
const INFO_WAIT: Duration = Duration::from_secs(3);
/// Maximum concurrent `GET /info` probe threads.
const MAX_INFO_PROBES: usize = 4;
/// How long cached local interface addresses stay fresh on the browse thread.
const LOCAL_ADDR_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// The receiver's `deviceid`, stable across addresses, restarts and renames.
    pub id: String,
    pub name: String,
    pub model: Option<String>,
    pub address: SocketAddr,
    /// Only plays for a sender paired once with the PIN it shows: see [`crate::Pairing`].
    pub needs_pin: bool,
}

/// An answered address with the index of the interface it came in on, which a link-local IPv6 one needs to be reached.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scoped(IpAddr, u32);

impl From<IpAddr> for Scoped {
    fn from(ip: IpAddr) -> Self {
        Self(ip, 0)
    }
}

impl From<&ScopedIp> for Scoped {
    fn from(ip: &ScopedIp) -> Self {
        match ip {
            ScopedIp::V6(v6) => Self(IpAddr::V6(*v6.addr()), v6.scope_id().index),
            other => Self(other.to_ip_addr(), 0),
        }
    }
}

fn strip_hex_prefix(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text)
}

/// `0x1234` or `0xLOW,0xHIGH` as one 64-bit value.
fn hex_flags(text: &str) -> Option<u64> {
    let mut parts = text.split(',');
    let first = strip_hex_prefix(parts.next()?);
    match parts.next() {
        None => u64::from_str_radix(first, 16).ok(),
        Some(second) => {
            if parts.next().is_some() {
                return None;
            }
            let low = u32::from_str_radix(first, 16).ok()?;
            let high = u32::from_str_radix(strip_hex_prefix(second), 16).ok()?;
            Some((u64::from(high) << 32) | u64::from(low))
        }
    }
}

/// A receiver from one resolved mDNS answer, or `None` for one this sender cannot play on:
/// no audio, no HAP pairing, a password, or this machine itself (any of `local`).
pub(crate) fn device<'a>(
    fullname: &str,
    port: u16,
    addresses: impl IntoIterator<Item = impl Into<Scoped>>,
    local: &HashSet<IpAddr>,
    txt: impl Fn(&str) -> Option<&'a str>,
) -> Option<Device> {
    let id = txt("deviceid")
        .map(|id| id.trim().to_ascii_uppercase())
        .filter(|id| !id.is_empty())?;
    let features = txt("features").or_else(|| txt("ft")).and_then(hex_flags)?;
    if features & AUDIO == 0 || features & HAP_PAIRING == 0 {
        return None;
    }
    let flags = txt("flags")
        .or_else(|| txt("sf"))
        .and_then(hex_flags)
        .unwrap_or(0);
    if flags & PASSWORD != 0 || txt("pw").is_some_and(|pw| pw.eq_ignore_ascii_case("true")) {
        return None;
    }
    let addresses: Vec<Scoped> = addresses.into_iter().map(Into::into).collect();
    if addresses.iter().any(|Scoped(ip, _)| local.contains(ip)) {
        return None;
    }
    // IPv4 first: a link-local IPv6 address needs its interface carried everywhere.
    let Scoped(ip, scope) = addresses
        .into_iter()
        .filter(|Scoped(ip, _)| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast())
        .min_by_key(|Scoped(ip, _)| ip.is_ipv6())?;
    let address = match ip {
        IpAddr::V6(v6) => SocketAddrV6::new(v6, port, 0, scope).into(),
        IpAddr::V4(_) => SocketAddr::new(ip, port),
    };
    Some(Device {
        id,
        name: mdns_sd::instance_name_unescaped(fullname),
        model: txt("model")
            .filter(|model| !model.is_empty())
            .map(str::to_string),
        address,
        needs_pin: flags & (PIN | ONE_TIME_PAIRING) != 0,
    })
}

/// The name the receiver gives itself in `GET /info`. Its mDNS instance name can carry a
/// suffix such as ` (2)` from a name conflict on the LAN, which its owner never chose.
fn own_name(address: SocketAddr, within: Duration) -> Result<String, String> {
    let deadline = Instant::now() + within;
    let left = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| "the receiver did not answer GET /info in time".to_string())
    };
    let mut stream =
        TcpStream::connect_timeout(&address, left()?).map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(left()?))
        .map_err(|error| error.to_string())?;
    let request = format!(
        "GET /info {}\r\nCSeq: 1\r\nUser-Agent: {}\r\n\r\n",
        rtsp::RTSP,
        rtsp::USER_AGENT
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let response = loop {
        if let Some((message, _)) = Message::parse(&bytes)? {
            break message;
        }
        stream
            .set_read_timeout(Some(left()?))
            .map_err(|error| error.to_string())?;
        let read = stream
            .read(&mut chunk)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                    "the receiver did not answer GET /info in time".to_string()
                }
                _ => error.to_string(),
            })?;
        if read == 0 {
            return Err("the receiver closed the connection".to_string());
        }
        bytes.extend_from_slice(&chunk[..read]);
    };
    if response.status() != Some(200) {
        return Err(format!("GET /info answered {}", response.start));
    }
    rtsp::plist(&response.body)?
        .as_dictionary()
        .and_then(|info| info.get("name"))
        .and_then(|name| name.as_string())
        .filter(|name| !name.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "GET /info has no name".to_string())
}

/// This machine's own addresses: it may well advertise itself as a receiver.
fn local_addresses() -> HashSet<IpAddr> {
    if_addrs::get_if_addrs()
        .map(|interfaces| interfaces.iter().map(|interface| interface.ip()).collect())
        .unwrap_or_default()
}

/// One device per id, by name. An id two hosts claim is left out: receivers never share
/// one, so one of them is misconfigured or spoofing, and nothing here tells which. Two
/// receivers may share a name; both are listed.
fn listed(found: &HashMap<String, Device>, names: &HashMap<String, String>) -> Vec<Device> {
    let mut devices: Vec<Device> = Vec::new();
    let mut contested: Vec<String> = Vec::new();
    for device in found.values() {
        match devices.iter().find(|held| held.id == device.id) {
            Some(held) if held.address.ip() != device.address.ip() => {
                contested.push(device.id.clone())
            }
            Some(_) => {}
            None => devices.push(device.clone()),
        }
    }
    if !contested.is_empty() {
        tracing::warn!(
            ?contested,
            "AirPlay ids announced by more than one host are not offered"
        );
    }
    devices.retain(|device| !contested.contains(&device.id));
    for device in &mut devices {
        if let Some(name) = names.get(&device.id) {
            device.name.clone_from(name);
        }
    }
    devices.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    devices
}

#[derive(Default)]
struct Found {
    /// By mDNS full name.
    devices: HashMap<String, Device>,
    /// Each receiver's own name by id, once asked.
    names: HashMap<String, String>,
    asked: HashSet<String>,
    pending_probes: VecDeque<(String, SocketAddr)>,
    active_probes: usize,
    stopped: bool,
}

impl Found {
    fn remove(&mut self, fullname: &str) {
        if let Some(removed) = self.devices.remove(fullname)
            && !self.devices.values().any(|device| device.id == removed.id)
        {
            self.names.remove(&removed.id);
            self.asked.remove(&removed.id);
            self.pending_probes.retain(|(id, _)| id != &removed.id);
        }
    }
}

/// Browses for receivers as long as it lives.
pub struct Discovery {
    daemon: ServiceDaemon,
    found: Arc<Mutex<Found>>,
}

impl Discovery {
    pub fn start() -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|error| error.to_string())?;
        let events = daemon.browse(SERVICE).map_err(|error| error.to_string())?;
        let found: Arc<Mutex<Found>> = Arc::default();
        let into = found.clone();
        std::thread::Builder::new()
            .name("kopuz-airplay-browse".to_string())
            .spawn(move || {
                let mut local = local_addresses();
                let mut local_at = Instant::now();
                while let Ok(event) = events.recv() {
                    match event {
                        ServiceEvent::ServiceResolved(service) => {
                            if local_at.elapsed() >= LOCAL_ADDR_TTL {
                                local = local_addresses();
                                local_at = Instant::now();
                            }
                            let addresses = service.get_addresses().iter().map(Scoped::from);
                            let Some(device) = device(&service.fullname, service.port, addresses, &local, |key| {
                                service.get_property_val_str(key)
                            }) else {
                                tracing::debug!(name = %service.fullname, "AirPlay answer this sender cannot play on");
                                continue;
                            };
                            let Ok(mut found) = into.lock() else { return };
                            queue_probe(&into, &mut found, device.id.clone(), device.address);
                            found.devices.insert(service.fullname.clone(), device);
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            let Ok(mut found) = into.lock() else { return };
                            found.remove(&fullname);
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { daemon, found })
    }

    /// The receivers found so far, one per id, by name.
    pub fn devices(&self) -> Vec<Device> {
        self.found
            .lock()
            .map(|found| listed(&found.devices, &found.names))
            .unwrap_or_default()
    }
}

/// Asks the receiver its name off the browse thread; until it answers, the instance name stands.
fn queue_probe(shared: &Arc<Mutex<Found>>, found: &mut Found, id: String, address: SocketAddr) {
    if found.stopped || !found.asked.insert(id.clone()) {
        return;
    }
    found.pending_probes.push_back((id, address));
    if found.active_probes >= MAX_INFO_PROBES {
        return;
    }
    found.active_probes += 1;
    let shared = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("kopuz-airplay-info".to_string())
        .spawn(move || run_probes(&shared));
    if let Err(error) = spawned {
        tracing::debug!(%error, "could not ask an AirPlay receiver its name");
        found.active_probes = found.active_probes.saturating_sub(1);
        if found.active_probes == 0 {
            for (pending_id, _) in found.pending_probes.drain(..) {
                found.asked.remove(&pending_id);
            }
        }
    }
}

fn run_probes(shared: &Arc<Mutex<Found>>) {
    loop {
        let next = {
            let Ok(mut found) = shared.lock() else {
                return;
            };
            if found.stopped {
                found.active_probes = found.active_probes.saturating_sub(1);
                return;
            }
            match found.pending_probes.pop_front() {
                Some(item) => item,
                None => {
                    found.active_probes = found.active_probes.saturating_sub(1);
                    return;
                }
            }
        };
        let (id, address) = next;
        match own_name(address, INFO_WAIT) {
            Ok(name) => {
                if let Ok(mut found) = shared.lock()
                    && found.asked.contains(&id)
                {
                    found.names.insert(id, name);
                }
            }
            Err(error) => {
                tracing::debug!(%id, %error, "AirPlay receiver did not give its name");
                if let Ok(mut found) = shared.lock() {
                    found.asked.remove(&id);
                }
            }
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        if let Ok(mut found) = self.found.lock() {
            found.stopped = true;
            found.pending_probes.clear();
        }
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn txt<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<&'a str> {
        move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    const HOMEPOD: &[(&str, &str)] = &[
        ("deviceid", "4e:82:c7:f7:bb:83"),
        ("features", "0x4A7FCA00,0x3C356BD0"),
        ("flags", "0x80404"),
        ("model", "AudioAccessory5,1"),
    ];
    const APPLE_TV: &[(&str, &str)] = &[
        ("deviceid", "7E:97:5C:5B:5C:2A"),
        ("features", "0x4A7FDFD5,0x3C177FDE"),
        ("flags", "0x644"),
        ("model", "AppleTV6,2"),
    ];
    const BRAVIA: &[(&str, &str)] = &[
        ("deviceid", "A7:14:DD:81:EA:40"),
        ("features", "0x7F8AD0,0x18BCF46"),
        ("flags", "0x644"),
        ("model", "XR-55A80L"),
    ];

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn at(fullname: &str, address: &str, record: &[(&str, &str)]) -> Device {
        device(fullname, 7000, [ip(address)], &HashSet::new(), txt(record)).unwrap()
    }

    #[test]
    fn a_homepod_plays_without_a_pin() {
        let found = at("Bedroom._airplay._tcp.local.", "192.168.86.30", HOMEPOD);
        assert_eq!(
            found,
            Device {
                id: "4E:82:C7:F7:BB:83".into(),
                name: "Bedroom".into(),
                model: Some("AudioAccessory5,1".into()),
                address: "192.168.86.30:7000".parse().unwrap(),
                needs_pin: false,
            }
        );
    }

    #[test]
    fn a_one_time_pairing_flag_needs_a_pin() {
        assert!(at("TV._airplay._tcp.local.", "192.168.86.31", APPLE_TV).needs_pin);
        assert!(at("Living Room._airplay._tcp.local.", "192.168.86.48", BRAVIA).needs_pin);
        let pin_each_time = [
            ("deviceid", "1"),
            ("features", "0x4A7FCA00,0x3C356BD0"),
            ("flags", "0x8"),
        ];
        assert!(at("x._airplay._tcp.local.", "10.0.0.2", &pin_each_time).needs_pin);
    }

    #[test]
    fn receivers_this_sender_cannot_play_on_are_skipped() {
        let none = |record: &[(&str, &str)]| {
            device(
                "x._airplay._tcp.local.",
                7000,
                [ip("10.0.0.2")],
                &HashSet::new(),
                txt(record),
            )
        };
        assert_eq!(
            none(&[("features", "0x4A7FCA00,0x3C356BD0")]),
            None,
            "no id"
        );
        assert_eq!(none(&[("deviceid", "1")]), None, "no features");
        assert_eq!(
            none(&[("deviceid", "1"), ("features", "0x4A7FC800,0x3C356BD0")]),
            None,
            "video only"
        );
        assert_eq!(
            none(&[("deviceid", "1"), ("features", "0x5A7FFFF7,0x1E")]),
            None,
            "legacy RAOP pairing only"
        );
        assert_eq!(
            none(&[
                ("deviceid", "1"),
                ("features", "0x4A7FCA00,0x3C356BD0"),
                ("pw", "true")
            ]),
            None,
            "a password"
        );
        assert_eq!(
            none(&[
                ("deviceid", "1"),
                ("features", "0x4A7FCA00,0x3C356BD0"),
                ("flags", "0x84")
            ]),
            None,
            "a password flag"
        );
    }

    #[test]
    fn this_machine_is_not_a_receiver() {
        let local = HashSet::from([ip("192.168.86.20"), ip("fe80::1")]);
        let mine = device(
            "Studio._airplay._tcp.local.",
            7000,
            [ip("fe80::1"), ip("192.168.86.20")],
            &local,
            txt(HOMEPOD),
        );
        assert_eq!(mine, None);
        let other = device(
            "Bedroom._airplay._tcp.local.",
            7000,
            [ip("192.168.86.30")],
            &local,
            txt(HOMEPOD),
        );
        assert!(other.is_some());
    }

    #[test]
    fn receivers_sharing_a_name_are_both_listed_and_their_own_names_win() {
        let found = HashMap::from([
            (
                "Living Room._airplay._tcp.local.".to_string(),
                at("Living Room._airplay._tcp.local.", "192.168.86.48", BRAVIA),
            ),
            (
                "Living Room (2)._airplay._tcp.local.".to_string(),
                at(
                    "Living Room (2)._airplay._tcp.local.",
                    "192.168.86.32",
                    &[
                        ("deviceid", "4A:FC:4D:BF:E0:DF"),
                        ("features", "0x4A7FCA00,0x3C356BD0"),
                        ("flags", "0x80404"),
                    ],
                ),
            ),
        ]);
        let unnamed = listed(&found, &HashMap::new());
        assert_eq!(unnamed[1].name, "Living Room (2)");
        let names = HashMap::from([("4A:FC:4D:BF:E0:DF".to_string(), "Living Room".to_string())]);
        let devices = listed(&found, &names);
        assert_eq!(devices.len(), 2);
        assert!(devices.iter().all(|device| device.name == "Living Room"));
        assert_eq!(devices[0].id, "4A:FC:4D:BF:E0:DF", "ties go by id");
    }

    #[test]
    fn an_id_two_hosts_claim_is_not_offered() {
        let found = HashMap::from([
            (
                "a".to_string(),
                at("a._airplay._tcp.local.", "10.0.0.2", HOMEPOD),
            ),
            (
                "b".to_string(),
                at("b._airplay._tcp.local.", "10.0.0.9", HOMEPOD),
            ),
        ]);
        assert!(listed(&found, &HashMap::new()).is_empty());
    }

    #[test]
    fn a_receiver_trickling_its_info_runs_out_of_time() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = stream.write_all(b"RTSP/1.0 200 OK\r\nX: ");
            while stream.write_all(b"a").is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let started = Instant::now();
        let error = own_name(address, Duration::from_millis(300)).expect_err("no name");
        assert!(started.elapsed() < Duration::from_secs(2), "{error}");
        assert!(error.contains("in time"), "{error}");
    }

    #[test]
    fn feature_strings_join_their_halves() {
        assert_eq!(
            hex_flags("0x4A7FCA00,0x3C356BD0"),
            Some(0x3C356BD0_4A7FCA00)
        );
        assert_eq!(
            hex_flags("0X4A7FCA00,0X3C356BD0"),
            Some(0x3C356BD0_4A7FCA00)
        );
        assert_eq!(hex_flags("0x644"), Some(0x644));
        assert_eq!(hex_flags("0X644"), Some(0x644));
        assert_eq!(hex_flags("0x1,0x100000000"), None);
        assert_eq!(hex_flags("0x100000000,0x1"), None);
        assert_eq!(hex_flags("0x1,0x2,0x3"), None);
        assert_eq!(hex_flags("nope"), None);
    }

    #[test]
    fn removing_a_service_prunes_cached_name_and_probe_state() {
        let fullname = "Bedroom._airplay._tcp.local.";
        let dev = at(fullname, "192.168.86.30", HOMEPOD);
        let id = dev.id.clone();
        let mut found = Found::default();
        found.devices.insert(fullname.to_string(), dev.clone());
        found.names.insert(id.clone(), "Old Name".to_string());
        found.asked.insert(id.clone());
        found.pending_probes.push_back((id.clone(), dev.address));

        found.remove(fullname);
        assert!(!found.names.contains_key(&id));
        assert!(!found.asked.contains(&id));
        assert!(found.pending_probes.is_empty());
    }
}
