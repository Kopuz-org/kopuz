//! Finds Cast receivers on the LAN over mDNS (`_googlecast._tcp`).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::sync::{Arc, Mutex};

use mdns_sd::{ScopedIp, ServiceDaemon, ServiceEvent};

const SERVICE: &str = "_googlecast._tcp.local.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// The receiver's own id, stable across addresses and restarts.
    pub id: String,
    pub name: String,
    pub model: Option<String>,
    pub address: SocketAddr,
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

/// A receiver from one resolved mDNS answer; `txt` reads its TXT record (`id`, `fn` for the friendly name, `md` for the model).
pub(crate) fn device<'a>(
    fullname: &str,
    port: u16,
    addresses: impl IntoIterator<Item = impl Into<Scoped>>,
    txt: impl Fn(&str) -> Option<&'a str>,
) -> Option<Device> {
    let id = txt("id").filter(|id| !id.is_empty())?;
    // IPv4 first: some receivers announce a link-local IPv6 address they do not serve the channel on.
    let Scoped(ip, scope) = addresses
        .into_iter()
        .map(Into::into)
        .filter(|Scoped(ip, _)| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast())
        .min_by_key(|Scoped(ip, _)| ip.is_ipv6())?;
    let address = match ip {
        IpAddr::V6(v6) => SocketAddrV6::new(v6, port, 0, scope).into(),
        IpAddr::V4(_) => SocketAddr::new(ip, port),
    };
    let name = txt("fn")
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| mdns_sd::instance_name_unescaped(fullname));
    Some(Device {
        id: id.to_string(),
        name,
        model: txt("md")
            .filter(|model| !model.is_empty())
            .map(str::to_string),
        address,
    })
}

/// One device per id, by name. An id two hosts claim is left out: receivers never share
/// one, so one of them is misconfigured or spoofing, and nothing here tells which.
fn listed(found: &HashMap<String, Device>) -> Vec<Device> {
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
            "Cast ids announced by more than one host are not offered"
        );
    }
    devices.retain(|device| !contested.contains(&device.id));
    devices.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    devices
}

/// Browses for receivers as long as it lives.
pub struct Discovery {
    daemon: ServiceDaemon,
    found: Arc<Mutex<HashMap<String, Device>>>,
}

impl Discovery {
    pub fn start() -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|error| error.to_string())?;
        let events = daemon.browse(SERVICE).map_err(|error| error.to_string())?;
        let found: Arc<Mutex<HashMap<String, Device>>> = Arc::default();
        let into = found.clone();
        std::thread::Builder::new()
            .name("kopuz-cast-browse".to_string())
            .spawn(move || {
                // Ends when the daemon shuts down and closes the channel.
                while let Ok(event) = events.recv() {
                    let Ok(mut found) = into.lock() else { return };
                    match event {
                        ServiceEvent::ServiceResolved(service) => {
                            let addresses = service.get_addresses().iter().map(Scoped::from);
                            match device(&service.fullname, service.port, addresses, |key| {
                                service.get_property_val_str(key)
                            }) {
                                Some(device) => {
                                    found.insert(service.fullname.clone(), device);
                                }
                                None => tracing::debug!(name = %service.fullname, "cast answer without an id or address"),
                            }
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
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
            .map(|found| listed(&found))
            .unwrap_or_default()
    }

    pub fn find(&self, id: &str) -> Option<Device> {
        self.devices().into_iter().find(|device| device.id == id)
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn txt<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<&'a str> {
        move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    #[test]
    fn a_receiver_is_named_by_its_friendly_name_and_reached_over_ipv4() {
        let addresses = [
            "fe80::1".parse::<IpAddr>().unwrap(),
            "192.168.86.40".parse().unwrap(),
        ];
        let found = device(
            "Chromecast-HD-0f1e._googlecast._tcp.local.",
            8009,
            addresses,
            txt(&[
                ("id", "0f1e2d"),
                ("fn", "Living Room TV"),
                ("md", "Chromecast HD"),
            ]),
        );
        assert_eq!(
            found,
            Some(Device {
                id: "0f1e2d".into(),
                name: "Living Room TV".into(),
                model: Some("Chromecast HD".into()),
                address: "192.168.86.40:8009".parse().unwrap(),
            })
        );
    }

    #[test]
    fn without_a_friendly_name_the_instance_name_stands_in() {
        let found = device(
            "BRAVIA-4K-VH22-a1b2._googlecast._tcp.local.",
            8009,
            ["192.168.86.48".parse::<IpAddr>().unwrap()],
            txt(&[("id", "a1b2"), ("fn", "")]),
        )
        .unwrap();
        assert_eq!(found.name, "BRAVIA-4K-VH22-a1b2");
        assert_eq!(found.model, None);
    }

    #[test]
    fn an_answer_without_an_id_or_an_address_is_skipped() {
        let ip: IpAddr = "10.0.0.2".parse().unwrap();
        assert_eq!(
            device("x._googlecast._tcp.local.", 8009, [ip], txt(&[("fn", "X")])),
            None
        );
        assert_eq!(
            device(
                "x._googlecast._tcp.local.",
                8009,
                Vec::<IpAddr>::new(),
                txt(&[("id", "1")])
            ),
            None
        );
    }

    #[test]
    fn loopback_and_multicast_addresses_are_not_a_receiver() {
        let addresses: [IpAddr; 2] = ["127.0.0.1".parse().unwrap(), "224.0.0.251".parse().unwrap()];
        assert_eq!(
            device(
                "x._googlecast._tcp.local.",
                8009,
                addresses,
                txt(&[("id", "1")])
            ),
            None
        );
    }

    #[test]
    fn an_id_two_hosts_claim_is_not_offered_until_one_goes() {
        let at = |name: &str, ip: &str| {
            let found = device(
                name,
                8009,
                [ip.parse::<IpAddr>().unwrap()],
                txt(&[("id", "1")]),
            )
            .unwrap();
            (name.to_string(), found)
        };
        let mut found = HashMap::from([
            at("a._googlecast._tcp.local.", "10.0.0.2"),
            at("b._googlecast._tcp.local.", "10.0.0.9"),
            at("c._googlecast._tcp.local.", "10.0.0.2"),
        ]);
        assert!(listed(&found).is_empty());
        found.remove("b._googlecast._tcp.local.");
        assert_eq!(listed(&found).len(), 1);
    }

    #[test]
    fn a_link_local_only_receiver_keeps_its_interface() {
        let found = device(
            "x._googlecast._tcp.local.",
            8009,
            [Scoped("fe80::1".parse().unwrap(), 7)],
            txt(&[("id", "1")]),
        )
        .unwrap();
        let SocketAddr::V6(address) = found.address else {
            panic!("an IPv6 address: {found:?}");
        };
        assert_eq!(address.scope_id(), 7);
        assert_eq!(address.port(), 8009);
    }

    #[test]
    fn a_group_keeps_its_own_port() {
        let found = device(
            "Google-Cast-Group-9._googlecast._tcp.local.",
            32187,
            ["10.0.0.3".parse::<IpAddr>().unwrap()],
            txt(&[
                ("id", "9"),
                ("fn", "Downstairs"),
                ("md", "Google Cast Group"),
            ]),
        )
        .unwrap();
        assert_eq!(found.address.port(), 32187);
    }
}
