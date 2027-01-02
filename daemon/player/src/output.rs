//! Which output device the sink opens, and the list a frontend picks one from.

use std::str::FromStr;

use cpal::traits::{DeviceTrait, HostTrait};

/// How the output sink accesses the audio hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputMode {
    #[default]
    Shared,
    WasapiExclusive,
    CoreAudioHog,
    AlsaHardware,
}

impl OutputMode {
    pub const fn is_exclusive(self) -> bool {
        !matches!(self, Self::Shared)
    }
}

/// An output the sink can open. `id` is a cpal [`cpal::DeviceId`] in its
/// `host:device` form, which is what `Playback::output_device` stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    pub is_default: bool,
    /// Exclusive hardware access is supported on this output (ALSA `hw:`,
    /// Windows WASAPI Exclusive or macOS CoreAudio Hog Mode).
    pub exclusive: bool,
}

/// How an output reaches the listener, whatever the platform calls it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputKind {
    #[default]
    Unknown,
    BuiltIn,
    /// USB, PCI, FireWire, Thunderbolt, line or S/PDIF.
    Wired,
    /// HDMI or DisplayPort, usually a monitor or TV.
    Display,
    Bluetooth,
    AirPlay,
    /// Any other network audio, such as AVB or Dante.
    Network,
    Virtual,
    Aggregate,
    /// A Google Cast receiver.
    Cast,
}

/// The device the sink plays through now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputRoute {
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    /// The system's default output, not one `Playback::output_device` named.
    pub system_default: bool,
}

impl OutputRoute {
    pub(crate) fn of(device: &cpal::Device, pick: Pick) -> Self {
        let id = device.id().map(|id| id.to_string()).unwrap_or_default();
        Self {
            name: device_name(device).unwrap_or_else(|| id.clone()),
            kind: kind_of(device),
            system_default: pick.follows_default(),
            id,
        }
    }
}

fn device_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        // ALSA leaves "card, " when a PCM has no name of its own.
        .map(|description| description.name().trim_end_matches([',', ' ']).to_string())
}

#[cfg(target_os = "macos")]
fn kind_of(device: &cpal::Device) -> OutputKind {
    // cpal's CoreAudio host reports no interface type beyond aggregates, so read the transport itself.
    device
        .id()
        .ok()
        .and_then(|id| coreaudio::transport_type(id.id()))
        .map_or(OutputKind::Unknown, transport_kind)
}

#[cfg(not(target_os = "macos"))]
fn kind_of(device: &cpal::Device) -> OutputKind {
    device
        .description()
        .map_or(OutputKind::Unknown, |description| {
            interface_kind(description.interface_type())
        })
}

#[cfg(not(target_os = "macos"))]
fn interface_kind(interface: cpal::InterfaceType) -> OutputKind {
    use cpal::InterfaceType as I;
    match interface {
        I::BuiltIn => OutputKind::BuiltIn,
        I::Usb | I::Pci | I::FireWire | I::Thunderbolt | I::Line | I::Spdif => OutputKind::Wired,
        I::Hdmi | I::DisplayPort => OutputKind::Display,
        I::Bluetooth => OutputKind::Bluetooth,
        I::Network => OutputKind::Network,
        I::Virtual => OutputKind::Virtual,
        I::Aggregate => OutputKind::Aggregate,
        _ => OutputKind::Unknown,
    }
}

/// A CoreAudio `kAudioDevicePropertyTransportType` value.
#[cfg(any(target_os = "macos", test))]
fn transport_kind(transport: u32) -> OutputKind {
    match &transport.to_be_bytes() {
        b"bltn" => OutputKind::BuiltIn,
        b"usb " | b"pci " | b"1394" | b"thun" => OutputKind::Wired,
        b"hdmi" | b"dprt" => OutputKind::Display,
        b"blue" | b"blea" => OutputKind::Bluetooth,
        b"airp" => OutputKind::AirPlay,
        b"eavb" => OutputKind::Network,
        b"virt" => OutputKind::Virtual,
        b"grup" => OutputKind::Aggregate,
        _ => OutputKind::Unknown,
    }
}

#[cfg(target_os = "macos")]
mod coreaudio {
    use std::ptr::NonNull;

    use objc2_core_audio::{
        AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
        kAudioDevicePropertyTransportType, kAudioHardwarePropertyTranslateUIDToDevice,
        kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    };
    use objc2_core_foundation::CFString;

    /// The transport of the device whose `kAudioDevicePropertyDeviceUID` is `uid`, the id cpal gives it.
    pub(super) fn transport_type(uid: &str) -> Option<u32> {
        let uid = CFString::from_str(uid);
        let uid_ref: *const CFString = &*uid;
        let device: AudioObjectID = read(
            kAudioObjectSystemObject as AudioObjectID,
            kAudioHardwarePropertyTranslateUIDToDevice,
            Some(&uid_ref),
        )?;
        // An unknown UID translates to kAudioObjectUnknown rather than an error.
        if device == 0 {
            return None;
        }
        read(device, kAudioDevicePropertyTransportType, None::<&()>)
    }

    fn read<T: Default, Q>(
        object: AudioObjectID,
        selector: u32,
        qualifier: Option<&Q>,
    ) -> Option<T> {
        let address = AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let mut value = T::default();
        let mut size = size_of::<T>() as u32;
        let (qualifier_size, qualifier) = match qualifier {
            Some(qualifier) => (size_of::<Q>() as u32, std::ptr::from_ref(qualifier).cast()),
            None => (0, std::ptr::null()),
        };
        // SAFETY: both selectors write a plain `u32` (an AudioObjectID or a transport type)
        // into `value`, whose size is passed alongside it; the qualifier outlives the call.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                NonNull::from(&address),
                qualifier_size,
                qualifier,
                NonNull::from(&mut size),
                NonNull::from(&mut value).cast(),
            )
        };
        (status == 0).then_some(value)
    }
}

/// Every output the default host offers. On ALSA this includes the raw
/// `hw:` and `plughw:` devices, so a card reserved from the sound server
/// can be opened directly.
/// `chosen` stays listed under its own id even when another alias of the same device would stand for it.
pub fn output_devices(chosen: Option<&str>) -> Vec<OutputDevice> {
    let host = cpal::default_host();
    let default = host
        .default_output_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let devices = match host.output_devices() {
        Ok(devices) => devices,
        Err(error) => {
            tracing::warn!(%error, "failed to enumerate output devices");
            return Vec::new();
        }
    };
    let listed = devices
        .filter_map(|device| {
            let id = device.id().ok()?;
            Some(Listed {
                name: device_name(&device).unwrap_or_else(|| id.id().to_string()),
                kind: kind_of(&device),
                id: id.to_string(),
                backend_id: id.id().to_string(),
            })
        })
        .collect();
    labelled(listed, default.as_deref(), chosen)
}

struct Listed {
    id: String,
    backend_id: String,
    name: String,
    kind: OutputKind,
}

/// ALSA's `null` PCM, which throws every sample away; a stored choice of it still opens, it is just never offered.
const SILENT: &str = "alsa:null";

/// ALSA virtual plugin prefixes that only duplicate an already-listed hardware PCM.
/// `iec958:` and `spdif:` are not among them: opening one also turns the card's digital switch on.
const ALSA_NOISE_PREFIXES: &[&str] = &[
    "front:",
    "rear:",
    "center_lfe:",
    "side:",
    "surround21:",
    "surround40:",
    "surround41:",
    "surround50:",
    "surround51:",
    "surround71:",
    "dmix:",
    "dsnoop:",
    "modem:",
    "phoneline:",
    "default:",
];

fn alsa_noise(id: &str) -> bool {
    let Some(pcm) = id.strip_prefix("alsa:") else {
        return false;
    };
    ALSA_NOISE_PREFIXES
        .iter()
        .any(|prefix| pcm.starts_with(prefix))
}

/// Canonical `(card, dev)` key for collapsing duplicate ALSA entries (`hw:`, `plughw:`, `sysdefault:`)
/// that point to the exact same physical playback endpoint.
fn alsa_endpoint_key(id: &str) -> Option<(String, String)> {
    let (card, dev) = parse_alsa_card_dev(id)?;
    let card = alsa_card_index(card).map_or_else(|| card.to_string(), |index| index.to_string());
    Some((card, dev.to_string()))
}

/// Preference rank when collapsing multiple ALSA entries for the same hardware endpoint:
/// prefer `plughw:` (works in shared mode and upgrades to `hw:` when Exclusive is on),
/// then `hw:`, then `sysdefault:` / others.
fn alsa_endpoint_rank(id: &str) -> u8 {
    let Some(pcm) = id.strip_prefix("alsa:") else {
        return 3;
    };
    if pcm.starts_with("plughw:") {
        0
    } else if pcm.starts_with("hw:") {
        1
    } else if pcm.starts_with("sysdefault:") {
        2
    } else {
        3
    }
}

/// Collapse noisy ALSA aliases and duplicate `hw:`/`plughw:`/`sysdefault:` entries for the same hardware endpoint,
/// then disambiguate any devices that still share a display name.
fn labelled(
    mut listed: Vec<Listed>,
    default: Option<&str>,
    chosen: Option<&str>,
) -> Vec<OutputDevice> {
    listed.retain(|device| device.id != SILENT);
    let all_ids: std::collections::HashSet<String> =
        listed.iter().map(|device| device.id.clone()).collect();

    let has_sound_server = all_ids.contains("alsa:pipewire") || all_ids.contains("alsa:pulse");
    listed.retain(|device| {
        if chosen == Some(device.id.as_str()) {
            return true;
        }
        if alsa_noise(&device.id) {
            return false;
        }
        if has_sound_server && device.id == "alsa:default" {
            return false;
        }
        true
    });

    let mut best_rank: std::collections::HashMap<(String, String), (u8, usize)> =
        std::collections::HashMap::new();
    for (idx, device) in listed.iter().enumerate() {
        if let Some(key) = alsa_endpoint_key(&device.id) {
            let rank = match chosen == Some(device.id.as_str()) {
                true => 0,
                false => 1 + alsa_endpoint_rank(&device.id),
            };
            best_rank
                .entry(key)
                .and_modify(|best| {
                    if rank < best.0 {
                        *best = (rank, idx);
                    }
                })
                .or_insert((rank, idx));
        }
    }
    let kept_indices: std::collections::HashSet<usize> =
        best_rank.values().map(|&(_, idx)| idx).collect();
    let mut deduped = Vec::with_capacity(listed.len());
    for (idx, device) in listed.into_iter().enumerate() {
        if alsa_endpoint_key(&device.id).is_none() || kept_indices.contains(&idx) {
            deduped.push(device);
        }
    }

    let mut seen = std::collections::HashSet::new();
    let shared: std::collections::HashSet<String> = deduped
        .iter()
        .filter(|device| !seen.insert(device.name.as_str()))
        .map(|device| device.name.clone())
        .collect();
    deduped
        .into_iter()
        .map(|device| OutputDevice {
            is_default: default == Some(device.id.as_str()),
            kind: device.kind,
            exclusive: supports_exclusive(&device.id, device.kind, &all_ids),
            name: if shared.contains(&device.name) {
                format!("{} ({})", device.name, device.backend_id)
            } else {
                device.name
            },
            id: device.id,
        })
        .collect()
}

/// Whether this device supports bit-perfect exclusive hardware access.
pub(crate) fn supports_exclusive(
    id: &str,
    kind: OutputKind,
    listed_ids: &std::collections::HashSet<String>,
) -> bool {
    if id.starts_with("alsa:") {
        return exclusive_target_candidates(id)
            .into_iter()
            .any(|target| listed_ids.contains(&target));
    }
    if id.starts_with("wasapi:") {
        return kind != OutputKind::Virtual;
    }
    if id.starts_with("coreaudio:") {
        return !matches!(
            kind,
            OutputKind::AirPlay
                | OutputKind::Bluetooth
                | OutputKind::Virtual
                | OutputKind::Aggregate
                | OutputKind::Network
                | OutputKind::Cast
        );
    }
    false
}

/// Whether `device` can be held alone on platforms that decide per device.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn device_supports_exclusive(device: &cpal::Device) -> bool {
    device
        .id()
        .is_ok_and(|id| supports_exclusive(&id.to_string(), kind_of(device), &Default::default()))
}

/// Whether the device an open would land on now can be held alone.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn can_open_exclusive(preferred: Option<&str>) -> bool {
    pick_device(preferred, false).is_some_and(|(device, _)| device_supports_exclusive(&device))
}

/// Whether `preferred` names a device with a hardware path to hold alone.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) fn can_open_exclusive(preferred: Option<&str>) -> bool {
    preferred.and_then(parse_alsa_card_dev).is_some()
}

/// How the sink came by the device it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// The device the setting names.
    Chosen,
    /// No device is set, so the system default.
    Default,
    /// The named device is gone or unreadable; the system default stands in.
    Fallback,
    /// The raw hardware device behind the named one, held alone.
    Exclusive,
}

impl Pick {
    /// Whether a change of the system default should move the stream.
    pub(crate) fn follows_default(self) -> bool {
        matches!(self, Self::Default | Self::Fallback)
    }
}

/// The card and device behind a card-level ALSA id (`hw:`, `plughw:`, `front:`, `sysdefault:`, `dmix:`).
/// `hdmi:` has none: its `DEV` counts HDMI ports, not PCM devices, so the same number can be the analog output.
fn parse_alsa_card_dev(id: &str) -> Option<(&str, &str)> {
    let pcm = id.strip_prefix("alsa:")?;
    let (prefix, args) = pcm.split_once(':')?;
    if !matches!(prefix, "hw" | "plughw" | "front" | "sysdefault" | "dmix") {
        return None;
    }
    let (mut card, mut dev) = (None, None);
    for (index, part) in args.split(',').map(str::trim).enumerate() {
        match (part.split_once('='), index) {
            (Some(("CARD", value)), _) => card = Some(value),
            (Some(("DEV", value)), _) => dev = Some(value),
            (None, 0) => card = Some(part),
            (None, 1) => dev = Some(part),
            _ => return None,
        }
    }
    let card = card.filter(|card| !card.is_empty())?;
    let dev = dev.unwrap_or("0");
    dev.parse::<u32>().ok()?;
    Some((card, dev))
}

/// The ALSA `hw:` device behind a card-level id, which no other client can share: the named form
/// (`CARD=sofhdadsp`) and the numeric one (`CARD=0`) that `cpal` synthesizes.
fn exclusive_target_candidates(id: &str) -> Vec<String> {
    let Some((card, dev)) = parse_alsa_card_dev(id) else {
        return Vec::new();
    };
    std::iter::once(format!("alsa:hw:CARD={card},DEV={dev}"))
        .chain(alsa_card_index(card).map(|index| format!("alsa:hw:CARD={index},DEV={dev}")))
        .collect()
}

/// The number of the card behind a card-level ALSA id.
#[cfg(target_os = "linux")]
pub(crate) fn alsa_card_number(id: &str) -> Option<u32> {
    let (card, _) = parse_alsa_card_dev(id)?;
    card.parse().ok().or_else(|| alsa_card_index(card))
}

/// The number of the card named `card`; none when that is a number already.
fn alsa_card_index(card: &str) -> Option<u32> {
    if card.parse::<u32>().is_ok() {
        return None;
    }
    parse_alsa_card_index(&std::fs::read_to_string("/proc/asound/cards").ok()?, card)
}

fn parse_alsa_card_index(proc_cards: &str, card_name: &str) -> Option<u32> {
    for line in proc_cards.lines() {
        let trimmed = line.trim_start();
        let Some((idx_str, rest)) = trimmed.split_once('[') else {
            continue;
        };
        let Some((name_part, _)) = rest.split_once(']') else {
            continue;
        };
        if name_part.trim() == card_name
            && let Ok(index) = idx_str.trim().parse::<u32>()
        {
            return Some(index);
        }
    }
    None
}

/// The device to open for `preferred`, falling back to the default when it cannot be found.
pub(crate) fn resolve<D>(
    preferred: Option<&str>,
    find: impl FnOnce(&cpal::DeviceId) -> Option<D>,
    default: impl FnOnce() -> Option<D>,
) -> Option<(D, Pick)> {
    let Some(preferred) = preferred else {
        return default().map(|device| (device, Pick::Default));
    };
    let found = match cpal::DeviceId::from_str(preferred) {
        Ok(id) => find(&id),
        Err(error) => {
            tracing::warn!(device = preferred, %error, "output device id is not readable");
            None
        }
    };
    match found {
        Some(device) => Some((device, Pick::Chosen)),
        None => {
            tracing::warn!(
                device = preferred,
                "chosen output device is not available; using the system default"
            );
            default().map(|device| (device, Pick::Fallback))
        }
    }
}

/// Where a stream the backend rerouted plays now: the current default when the stream was opened following it,
/// whatever the preferred device does meanwhile, and nothing new for a stream pinned to its device.
pub(crate) fn rerouted<D>(opened: Pick, default: impl FnOnce() -> Option<D>) -> Option<(D, Pick)> {
    if !opened.follows_default() {
        return None;
    }
    default().map(|device| (device, opened))
}

/// The system default output, described as a stream following it would be.
#[cfg(target_os = "macos")]
pub(crate) fn default_route() -> Option<OutputRoute> {
    let device = cpal::default_host().default_output_device()?;
    Some(OutputRoute::of(&device, Pick::Default))
}

/// Work around `cpal` 0.18 ALSA `device_by_id` canonicalizing `CARD=foo` to
/// `CARD=foo,DEV=0` while enumerated hints like `sysdefault:CARD=Q3` omit `,DEV=0`.
fn find_output_device(host: &cpal::Host, id: &cpal::DeviceId) -> Option<cpal::Device> {
    host.device_by_id(id).or_else(|| {
        host.output_devices()
            .ok()?
            .find(|device| device.id().ok().as_ref() == Some(id))
    })
}

/// The device the setting names on the default host, with how it was picked; `exclusive` swaps in its raw hardware device.
pub(crate) fn pick_device(
    preferred: Option<&str>,
    exclusive: bool,
) -> Option<(cpal::Device, Pick)> {
    let host = cpal::default_host();
    #[cfg(target_os = "linux")]
    if exclusive {
        let candidates = preferred
            .map(exclusive_target_candidates)
            .unwrap_or_default();
        if candidates.is_empty() {
            tracing::warn!(
                device = ?preferred,
                "exclusive output needs an ALSA hardware device; sharing the chosen one"
            );
        } else {
            for target in &candidates {
                let found = cpal::DeviceId::from_str(target)
                    .ok()
                    .and_then(|id| find_output_device(&host, &id));
                if let Some(device) = found {
                    return Some((device, Pick::Exclusive));
                }
            }
            tracing::warn!(
                device = ?candidates,
                "hardware device for exclusive output is not available; sharing the chosen one"
            );
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = exclusive;
    resolve(
        preferred,
        |id| find_output_device(&host, id),
        || host.default_output_device(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host_prefix() -> String {
        cpal::ALL_HOSTS[0].to_string()
    }

    #[test]
    fn no_preference_takes_the_default() {
        let picked = resolve(
            None,
            |_| -> Option<&str> { panic!("not asked") },
            || Some("default"),
        );
        assert_eq!(picked, Some(("default", Pick::Default)));
    }

    #[test]
    fn a_present_device_is_opened() {
        let id = format!("{}:hw:CARD=0,DEV=0", host_prefix());
        let picked = resolve(
            Some(&id),
            |asked| (asked.id() == "hw:CARD=0,DEV=0").then_some("dac"),
            || Some("default"),
        );
        assert_eq!(picked, Some(("dac", Pick::Chosen)));
    }

    #[test]
    fn a_missing_device_falls_back_to_the_default() {
        let id = format!("{}:hw:CARD=9,DEV=0", host_prefix());
        let picked = resolve(Some(&id), |_| None, || Some("default"));
        assert_eq!(picked, Some(("default", Pick::Fallback)));
    }

    #[test]
    fn an_unreadable_id_falls_back_to_the_default() {
        for id in ["no-host-separator", "nosuchhost:device"] {
            let picked = resolve(
                Some(id),
                |_| -> Option<&str> { panic!("an unreadable id is never looked up") },
                || Some("default"),
            );
            assert_eq!(picked, Some(("default", Pick::Fallback)), "{id}");
        }
    }

    #[test]
    fn a_reroute_follows_the_default_even_once_the_preferred_device_is_back() {
        // Opened on the default because the preferred device was missing; the stream moved to B since.
        assert_eq!(
            rerouted(Pick::Fallback, || Some("B")),
            Some(("B", Pick::Fallback))
        );
        assert_eq!(
            rerouted(Pick::Default, || Some("B")),
            Some(("B", Pick::Default))
        );
    }

    #[test]
    fn a_reroute_leaves_a_pinned_stream_described_as_it_was() {
        for pick in [Pick::Chosen, Pick::Exclusive] {
            let moved = rerouted(pick, || -> Option<&str> {
                panic!("the default is not asked")
            });
            assert_eq!(moved, None);
        }
    }

    #[test]
    fn nothing_to_fall_back_to_is_nothing() {
        let picked = resolve(Some("alsa:gone"), |_| None::<&str>, || None);
        assert_eq!(picked, None);
    }

    #[test]
    fn shared_names_are_told_apart_and_the_default_is_marked() {
        let listed = |id: &str, name: &str| Listed {
            id: format!("alsa:{id}"),
            backend_id: id.to_string(),
            name: name.to_string(),
            kind: OutputKind::Unknown,
        };
        let devices = labelled(
            vec![
                listed("default", "Default ALSA Output"),
                listed("hw:CARD=PCH,DEV=0", "HDA Intel PCH, ALC892 Analog"),
                listed("plughw:CARD=PCH,DEV=0", "HDA Intel PCH, ALC892 Analog"),
                listed("hw:CARD=PCH,DEV=31", "HDA Intel PCH, ALC892 Analog"),
                listed("plughw:CARD=PCH,DEV=31", "HDA Intel PCH, ALC892 Analog"),
            ],
            Some("alsa:default"),
            None,
        );
        let names: Vec<&str> = devices.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Default ALSA Output",
                "HDA Intel PCH, ALC892 Analog (plughw:CARD=PCH,DEV=0)",
                "HDA Intel PCH, ALC892 Analog (plughw:CARD=PCH,DEV=31)",
            ]
        );
        let defaults: Vec<bool> = devices.iter().map(|device| device.is_default).collect();
        assert_eq!(defaults, vec![true, false, false]);
        let exclusive: Vec<bool> = devices.iter().map(|device| device.exclusive).collect();
        assert_eq!(exclusive, vec![false, true, true]);
    }

    #[test]
    fn alsa_surround_and_duplicate_aliases_are_collapsed() {
        let listed = |id: &str, name: &str| Listed {
            id: format!("alsa:{id}"),
            backend_id: id.to_string(),
            name: name.to_string(),
            kind: OutputKind::Unknown,
        };
        let devices = labelled(
            vec![
                listed("pipewire", "PipeWire Sound Server"),
                listed("default", "Default ALSA Output"),
                listed("front:CARD=1,DEV=0", "FiiO Q3, USB Audio"),
                listed("surround51:CARD=1,DEV=0", "FiiO Q3, USB Audio"),
                listed("surround71:CARD=1,DEV=0", "FiiO Q3, USB Audio"),
                listed("iec958:CARD=1,DEV=0", "FiiO Q3, USB Audio"),
                listed("hw:CARD=1,DEV=0", "FiiO Q3, USB Audio"),
                listed("plughw:CARD=1,DEV=0", "FiiO Q3, USB Audio"),
            ],
            Some("alsa:default"),
            None,
        );
        let summary: Vec<(&str, &str, bool)> = devices
            .iter()
            .map(|d| (d.id.as_str(), d.name.as_str(), d.exclusive))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("alsa:pipewire", "PipeWire Sound Server", false),
                (
                    "alsa:iec958:CARD=1,DEV=0",
                    "FiiO Q3, USB Audio (iec958:CARD=1,DEV=0)",
                    false
                ),
                (
                    "alsa:plughw:CARD=1,DEV=0",
                    "FiiO Q3, USB Audio (plughw:CARD=1,DEV=0)",
                    true
                ),
            ]
        );
    }

    #[test]
    fn the_chosen_alias_stays_listed_in_place_of_the_preferred_one() {
        let listed = |id: &str| Listed {
            id: format!("alsa:{id}"),
            backend_id: id.to_string(),
            name: "Analog".into(),
            kind: OutputKind::Unknown,
        };
        for chosen in ["alsa:hw:CARD=9,DEV=0", "alsa:front:CARD=9,DEV=0"] {
            let devices = labelled(
                vec![
                    listed("front:CARD=9,DEV=0"),
                    listed("hw:CARD=9,DEV=0"),
                    listed("plughw:CARD=9,DEV=0"),
                ],
                None,
                Some(chosen),
            );
            let ids: Vec<&str> = devices.iter().map(|device| device.id.as_str()).collect();
            assert_eq!(ids, [chosen]);
            assert!(devices[0].exclusive);
        }
    }

    #[test]
    fn the_silent_null_device_is_not_offered() {
        let devices = labelled(
            vec![
                Listed {
                    id: "alsa:null".into(),
                    backend_id: "null".into(),
                    name: "Discard all samples (playback) or generate zero samples (capture)"
                        .into(),
                    kind: OutputKind::Unknown,
                },
                Listed {
                    id: "alsa:pipewire".into(),
                    backend_id: "pipewire".into(),
                    name: "PipeWire Sound Server".into(),
                    kind: OutputKind::Unknown,
                },
            ],
            Some("alsa:pipewire"),
            None,
        );
        let ids: Vec<&str> = devices.iter().map(|device| device.id.as_str()).collect();
        assert_eq!(ids, ["alsa:pipewire"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn card_numbers_come_from_card_level_ids_only() {
        assert_eq!(alsa_card_number("alsa:hw:CARD=2,DEV=0"), Some(2));
        assert_eq!(alsa_card_number("alsa:plughw:3,1"), Some(3));
        assert_eq!(alsa_card_number("alsa:hw:CARD=NoSuchCard,DEV=0"), None);
        assert_eq!(alsa_card_number("alsa:pipewire"), None);
    }

    #[test]
    fn card_level_alsa_ids_map_to_their_hardware_device() {
        for (id, target) in [
            ("alsa:hw:CARD=0,DEV=0", Some("alsa:hw:CARD=0,DEV=0")),
            ("alsa:plughw:CARD=PCH,DEV=3", Some("alsa:hw:CARD=PCH,DEV=3")),
            ("alsa:front:CARD=DAC,DEV=0", Some("alsa:hw:CARD=DAC,DEV=0")),
            ("alsa:sysdefault:CARD=DAC", Some("alsa:hw:CARD=DAC,DEV=0")),
            ("alsa:dmix:CARD=DAC,DEV=1", Some("alsa:hw:CARD=DAC,DEV=1")),
            ("alsa:hw:1,2", Some("alsa:hw:CARD=1,DEV=2")),
            ("alsa:hw:1", Some("alsa:hw:CARD=1,DEV=0")),
            ("alsa:default", None),
            ("alsa:pipewire", None),
            ("alsa:hdmi:CARD=PCH,DEV=0", None),
            ("alsa:hw:CARD=0,DEV=x", None),
            ("alsa:hw:CARD=0,DEV=0,SUBDEV=1", None),
            ("wasapi:{0.0.0.00000000}.{guid}", None),
            ("coreaudio:BuiltInSpeakerDevice", None),
        ] {
            let candidates = exclusive_target_candidates(id);
            assert_eq!(candidates.first().map(String::as_str), target, "{id}");
        }
    }

    #[test]
    fn a_chosen_or_exclusive_device_ignores_the_default() {
        assert!(Pick::Default.follows_default());
        assert!(Pick::Fallback.follows_default());
        assert!(!Pick::Chosen.follows_default());
        assert!(!Pick::Exclusive.follows_default());
    }

    #[test]
    fn coreaudio_transports_name_their_route() {
        let kind = |code: &[u8; 4]| transport_kind(u32::from_be_bytes(*code));
        assert_eq!(kind(b"airp"), OutputKind::AirPlay);
        assert_eq!(kind(b"bltn"), OutputKind::BuiltIn);
        assert_eq!(kind(b"blue"), OutputKind::Bluetooth);
        assert_eq!(kind(b"blea"), OutputKind::Bluetooth);
        assert_eq!(kind(b"usb "), OutputKind::Wired);
        assert_eq!(kind(b"hdmi"), OutputKind::Display);
        assert_eq!(kind(b"dprt"), OutputKind::Display);
        assert_eq!(kind(b"virt"), OutputKind::Virtual);
        assert_eq!(kind(b"grup"), OutputKind::Aggregate);
        assert_eq!(kind(b"eavb"), OutputKind::Network);
        assert_eq!(transport_kind(0), OutputKind::Unknown);
    }

    #[test]
    fn exclusive_support_needs_real_hardware() {
        let alsa_ids: std::collections::HashSet<String> =
            ["alsa:hw:CARD=DAC,DEV=0".to_string()].into_iter().collect();
        assert!(supports_exclusive(
            "alsa:plughw:CARD=DAC,DEV=0",
            OutputKind::Wired,
            &alsa_ids
        ));
        assert!(!supports_exclusive(
            "alsa:hdmi:CARD=DAC,DEV=0",
            OutputKind::Display,
            &alsa_ids
        ));
        assert!(!supports_exclusive(
            "alsa:pipewire",
            OutputKind::Virtual,
            &alsa_ids
        ));

        let empty = std::collections::HashSet::new();
        assert!(supports_exclusive(
            "wasapi:{0.0.0.00000000}.{guid}",
            OutputKind::Wired,
            &empty
        ));
        assert!(!supports_exclusive(
            "wasapi:{0.0.0.00000000}.{virtual}",
            OutputKind::Virtual,
            &empty
        ));

        assert!(supports_exclusive(
            "coreaudio:AppleUSBAudioEngine:DAC",
            OutputKind::Wired,
            &empty
        ));
        assert!(supports_exclusive(
            "coreaudio:BuiltInSpeakerDevice",
            OutputKind::BuiltIn,
            &empty
        ));
        assert!(!supports_exclusive(
            "coreaudio:AirPlayDevice",
            OutputKind::AirPlay,
            &empty
        ));
        assert!(!supports_exclusive(
            "coreaudio:BluetoothHeadphones",
            OutputKind::Bluetooth,
            &empty
        ));

        assert!(!supports_exclusive(
            "aaudio:usb-dac-1",
            OutputKind::Wired,
            &empty
        ));
        assert!(!supports_exclusive(
            "aaudio:speaker",
            OutputKind::BuiltIn,
            &empty
        ));
    }

    #[test]
    fn parses_linux_proc_asound_card_names_to_indices() {
        let sample = " 0 [sofhdadsp      ]: sof-hda-dsp - sof-hda-dsp\n                      LENOVO-ThinkPad\n 1 [DAC            ]: USB-Audio - Topping E30\n";
        assert_eq!(parse_alsa_card_index(sample, "sofhdadsp"), Some(0));
        assert_eq!(parse_alsa_card_index(sample, "DAC"), Some(1));
        assert_eq!(parse_alsa_card_index(sample, "missing"), None);
    }
}
