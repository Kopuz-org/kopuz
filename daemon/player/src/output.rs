//! Which output device the sink opens, and the list a frontend picks one from.

use std::str::FromStr;

use cpal::traits::{DeviceTrait, HostTrait};

/// An output the sink can open. `id` is a cpal [`cpal::DeviceId`] in its
/// `host:device` form, which is what `Playback::output_device` stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    pub is_default: bool,
    /// Its card's raw `hw:` device is listed, so exclusive output can hold it.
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
/// `hw:` and `plughw:` devices, so a card PipeWire has released (`pw-reserve`)
/// can be opened directly.
pub fn output_devices() -> Vec<OutputDevice> {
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
    labelled(listed, default.as_deref())
}

struct Listed {
    id: String,
    backend_id: String,
    name: String,
    kind: OutputKind,
}

/// ALSA's `null` PCM, which throws every sample away; a stored choice of it still opens, it is just never offered.
const SILENT: &str = "alsa:null";

/// ALSA names a card's `hw:`, `plughw:` and `front:` paths alike, so a shared name gets its device path.
fn labelled(mut listed: Vec<Listed>, default: Option<&str>) -> Vec<OutputDevice> {
    listed.retain(|device| device.id != SILENT);
    let ids: std::collections::HashSet<String> =
        listed.iter().map(|device| device.id.clone()).collect();
    let mut seen = std::collections::HashSet::new();
    let shared: std::collections::HashSet<String> = listed
        .iter()
        .filter(|device| !seen.insert(device.name.as_str()))
        .map(|device| device.name.clone())
        .collect();
    listed
        .into_iter()
        .map(|device| OutputDevice {
            is_default: default == Some(device.id.as_str()),
            kind: device.kind,
            exclusive: exclusive_target(&device.id).is_some_and(|target| ids.contains(&target)),
            name: if shared.contains(&device.name) {
                format!("{} ({})", device.name, device.backend_id)
            } else {
                device.name
            },
            id: device.id,
        })
        .collect()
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

/// The ALSA `hw:` device id behind a card-level id (`plughw:`, `front:`, `sysdefault:`, `dmix:`), which no other client can share.
pub(crate) fn exclusive_target(id: &str) -> Option<String> {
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
    Some(format!("alsa:hw:CARD={card},DEV={dev}"))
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

/// The device the setting names on the default host, with how it was picked; `exclusive` swaps in its raw hardware device.
pub(crate) fn pick_device(
    preferred: Option<&str>,
    exclusive: bool,
) -> Option<(cpal::Device, Pick)> {
    let host = cpal::default_host();
    if exclusive {
        match preferred.and_then(exclusive_target) {
            Some(target) => {
                let found = cpal::DeviceId::from_str(&target)
                    .ok()
                    .and_then(|id| host.device_by_id(&id));
                match found {
                    Some(device) => return Some((device, Pick::Exclusive)),
                    None => tracing::warn!(
                        device = target,
                        "hardware device for exclusive output is not available; sharing the chosen one"
                    ),
                }
            }
            None => tracing::warn!(
                device = ?preferred,
                "exclusive output needs an ALSA hardware device; sharing the chosen one"
            ),
        }
    }
    resolve(
        preferred,
        |id| host.device_by_id(id),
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
            ],
            Some("alsa:default"),
        );
        let names: Vec<&str> = devices.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Default ALSA Output",
                "HDA Intel PCH, ALC892 Analog (hw:CARD=PCH,DEV=0)",
                "HDA Intel PCH, ALC892 Analog (plughw:CARD=PCH,DEV=0)",
            ]
        );
        let defaults: Vec<bool> = devices.iter().map(|device| device.is_default).collect();
        assert_eq!(defaults, vec![true, false, false]);
        let exclusive: Vec<bool> = devices.iter().map(|device| device.exclusive).collect();
        assert_eq!(exclusive, vec![false, true, true]);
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
        );
        let ids: Vec<&str> = devices.iter().map(|device| device.id.as_str()).collect();
        assert_eq!(ids, ["alsa:pipewire"]);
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
            assert_eq!(exclusive_target(id).as_deref(), target, "{id}");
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
}
