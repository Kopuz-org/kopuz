use super::*;
use crate::*;

pub fn intent_to_proto(value: &api::Intent) -> Intent {
    let kind = match value {
        api::Intent::Stopped => intent::Kind::Stopped(Unit {}),
        api::Intent::Loading { token, from_token } => intent::Kind::Loading(intent::Loading {
            token: *token,
            from_token: *from_token,
        }),
        api::Intent::Committed { token } => {
            intent::Kind::Committed(intent::Committed { token: *token })
        }
    };
    Intent { kind: Some(kind) }
}

pub fn intent_from_proto(value: Option<&Intent>) -> api::Intent {
    match value.and_then(|intent| intent.kind.as_ref()) {
        Some(intent::Kind::Loading(loading)) => api::Intent::Loading {
            token: loading.token,
            from_token: loading.from_token,
        },
        Some(intent::Kind::Committed(committed)) => api::Intent::Committed {
            token: committed.token,
        },
        Some(intent::Kind::Stopped(_)) | None => api::Intent::Stopped,
    }
}

pub fn external_device_to_proto(value: &api::ExternalDevice) -> ExternalDevice {
    ExternalDevice {
        id: value.id.clone(),
        name: value.name.clone(),
        kind: value.kind.clone(),
        icon: Some(icon_to_proto(&value.icon)),
        active: value.active,
        output: value.output.map(|kind| output_kind_to_proto(kind) as i32),
        picker: value.picker.clone(),
    }
}

pub fn external_device_from_proto(value: &ExternalDevice) -> api::ExternalDevice {
    api::ExternalDevice {
        id: value.id.clone(),
        name: value.name.clone(),
        kind: value.kind.clone(),
        icon: value.icon.as_ref().map(icon_from_proto).unwrap_or_default(),
        active: value.active,
        output: value.output.map(output_kind_from_proto),
        picker: value.picker.clone(),
    }
}

pub fn output_device_to_proto(value: &api::OutputDevice) -> OutputDevice {
    OutputDevice {
        id: value.id.clone(),
        name: value.name.clone(),
        kind: output_kind_to_proto(value.kind) as i32,
        is_default: value.is_default,
        exclusive: value.exclusive,
    }
}

pub fn output_device_from_proto(value: &OutputDevice) -> api::OutputDevice {
    api::OutputDevice {
        id: value.id.clone(),
        name: value.name.clone(),
        kind: output_kind_from_proto(value.kind),
        is_default: value.is_default,
        exclusive: value.exclusive,
    }
}

pub fn output_kind_to_proto(value: api::OutputKind) -> OutputKind {
    match value {
        api::OutputKind::Unknown => OutputKind::Unspecified,
        api::OutputKind::BuiltIn => OutputKind::BuiltIn,
        api::OutputKind::Wired => OutputKind::Wired,
        api::OutputKind::Display => OutputKind::Display,
        api::OutputKind::Bluetooth => OutputKind::Bluetooth,
        api::OutputKind::AirPlay => OutputKind::AirPlay,
        api::OutputKind::Network => OutputKind::Network,
        api::OutputKind::Virtual => OutputKind::Virtual,
        api::OutputKind::Aggregate => OutputKind::Aggregate,
        api::OutputKind::Cast => OutputKind::Cast,
    }
}

pub fn output_kind_from_proto(value: i32) -> api::OutputKind {
    match OutputKind::try_from(value).unwrap_or(OutputKind::Unspecified) {
        OutputKind::Unspecified => api::OutputKind::Unknown,
        OutputKind::BuiltIn => api::OutputKind::BuiltIn,
        OutputKind::Wired => api::OutputKind::Wired,
        OutputKind::Display => api::OutputKind::Display,
        OutputKind::Bluetooth => api::OutputKind::Bluetooth,
        OutputKind::AirPlay => api::OutputKind::AirPlay,
        OutputKind::Network => api::OutputKind::Network,
        OutputKind::Virtual => api::OutputKind::Virtual,
        OutputKind::Aggregate => api::OutputKind::Aggregate,
        OutputKind::Cast => api::OutputKind::Cast,
    }
}

pub fn output_mode_to_proto(value: api::OutputMode) -> OutputMode {
    match value {
        api::OutputMode::Shared => OutputMode::Shared,
        api::OutputMode::WasapiExclusive => OutputMode::WasapiExclusive,
        api::OutputMode::CoreAudioHog => OutputMode::CoreAudioHog,
        api::OutputMode::AlsaHardware => OutputMode::AlsaHardware,
    }
}

pub fn output_mode_from_proto(value: i32) -> api::OutputMode {
    match OutputMode::try_from(value).unwrap_or(OutputMode::Unspecified) {
        OutputMode::Unspecified | OutputMode::Shared => api::OutputMode::Shared,
        OutputMode::WasapiExclusive => api::OutputMode::WasapiExclusive,
        OutputMode::CoreAudioHog => api::OutputMode::CoreAudioHog,
        OutputMode::AlsaHardware => api::OutputMode::AlsaHardware,
    }
}

pub fn signal_path_to_proto(value: &api::SignalPath) -> SignalPath {
    SignalPath {
        source_codec: value.source_codec.clone(),
        source_sample_rate: value.source_sample_rate,
        source_bit_depth: value.source_bit_depth,
        source_channels: value.source_channels,
        resampled_to: value.resampled_to,
        replay_gain_db: value.replay_gain_db,
        eq_active: value.eq_active,
        channel_mode: super::config::channel_mode_to_proto(value.channel_mode) as i32,
        speed: value.speed,
        volume: value.volume,
        output_device: value.output_device.clone(),
        output_mode: output_mode_to_proto(value.output_mode) as i32,
        output_sample_rate: value.output_sample_rate,
        output_channels: value.output_channels,
        output_bit_depth: value.output_bit_depth,
        output_format: value.output_format.clone(),
        buffer_frames: value.buffer_frames,
        bit_perfect: value.bit_perfect,
    }
}

pub fn signal_path_from_proto(value: &SignalPath) -> api::SignalPath {
    api::SignalPath {
        source_codec: value.source_codec.clone(),
        source_sample_rate: value.source_sample_rate,
        source_bit_depth: value.source_bit_depth,
        source_channels: value.source_channels,
        resampled_to: value.resampled_to,
        replay_gain_db: value.replay_gain_db,
        eq_active: value.eq_active,
        channel_mode: super::config::channel_mode_from_proto(value.channel_mode),
        speed: value.speed,
        volume: value.volume,
        output_device: value.output_device.clone(),
        output_mode: output_mode_from_proto(value.output_mode),
        output_sample_rate: value.output_sample_rate,
        output_channels: value.output_channels,
        output_bit_depth: value.output_bit_depth,
        output_format: value.output_format.clone(),
        buffer_frames: value.buffer_frames,
        bit_perfect: value.bit_perfect,
    }
}

pub fn output_route_to_proto(value: &api::OutputRoute) -> OutputRoute {
    OutputRoute {
        id: value.id.clone(),
        name: value.name.clone(),
        kind: output_kind_to_proto(value.kind) as i32,
        system_default: value.system_default,
    }
}

pub fn output_route_from_proto(value: &OutputRoute) -> api::OutputRoute {
    api::OutputRoute {
        id: value.id.clone(),
        name: value.name.clone(),
        kind: output_kind_from_proto(value.kind),
        system_default: value.system_default,
    }
}

pub fn anchor_to_proto(value: &api::PositionAnchor) -> PositionAnchor {
    PositionAnchor {
        ms: value.ms,
        at_ms: value.at_ms,
        playing: value.playing,
    }
}

pub fn anchor_from_proto(value: &PositionAnchor) -> api::PositionAnchor {
    api::PositionAnchor {
        ms: value.ms,
        at_ms: value.at_ms,
        playing: value.playing,
    }
}

pub fn buffered_to_proto(value: &api::BufferedRange) -> BufferedRange {
    BufferedRange {
        start: value.start,
        end: value.end,
        total: value.total,
    }
}

pub fn buffered_from_proto(value: &BufferedRange) -> api::BufferedRange {
    api::BufferedRange {
        start: value.start,
        end: value.end,
        total: value.total,
    }
}

pub fn queue_summary_to_proto(value: &api::QueueSummary) -> QueueSummary {
    QueueSummary {
        rev: value.rev,
        length: value.length,
        index: value.index,
        shuffle: value.shuffle,
        r#loop: loop_to_proto(value.loop_mode) as i32,
        context: value.context.as_ref().map(queue_context_to_proto),
    }
}

pub fn queue_summary_from_proto(value: Option<&QueueSummary>) -> api::QueueSummary {
    let value = value.cloned().unwrap_or_default();
    api::QueueSummary {
        rev: value.rev,
        length: value.length,
        index: value.index,
        shuffle: value.shuffle,
        loop_mode: loop_from_proto(value.r#loop),
        context: value.context.as_ref().and_then(queue_context_from_proto),
    }
}

pub fn player_state_to_proto(value: &api::PlayerState) -> PlayerState {
    PlayerState {
        rev: value.rev,
        now_ms: value.now_ms,
        phase: phase_to_proto(value.phase) as i32,
        intent: Some(intent_to_proto(&value.intent)),
        row: value.track.as_ref().map(track_info_to_proto),
        position: value.position.as_ref().map(anchor_to_proto),
        queue: Some(queue_summary_to_proto(&value.queue)),
        volume: value.volume,
        muted: value.muted,
        buffered: value.buffered.iter().map(buffered_to_proto).collect(),
        fading: value.fading.as_ref().map(|fading| FadingState {
            from_token: fading.from_token,
            row: Some(track_info_to_proto(&fading.track)),
        }),
        external: value.external.as_ref().map(|external| ExternalPlayback {
            kind: external.kind.clone(),
            device: external.device.clone(),
        }),
        error: value.error.as_ref().map(error_body_to_proto),
        output_latency_ms: value.output_latency_ms,
        output: value.output.as_ref().map(output_route_to_proto),
        signal_path: value.signal_path.as_ref().map(signal_path_to_proto),
        sleep: value.sleep.map(|timer| SleepTimer {
            kind: Some(match timer {
                api::SleepTimer::At { at_ms, duration_ms } => {
                    sleep_timer::Kind::Deadline(sleep_timer::Deadline { at_ms, duration_ms })
                }
                api::SleepTimer::EndOfTrack => sleep_timer::Kind::EndOfTrack(Unit {}),
            }),
        }),
        speed: value.speed,
    }
}

pub fn player_state_from_proto(value: &PlayerState) -> api::PlayerState {
    api::PlayerState {
        rev: value.rev,
        now_ms: value.now_ms,
        phase: phase_from_proto(value.phase),
        intent: intent_from_proto(value.intent.as_ref()),
        track: value.row.as_ref().map(track_info_from_proto),
        position: value.position.as_ref().map(anchor_from_proto),
        queue: queue_summary_from_proto(value.queue.as_ref()),
        volume: value.volume,
        muted: value.muted,
        buffered: value.buffered.iter().map(buffered_from_proto).collect(),

        fading: value.fading.as_ref().and_then(|fading| {
            Some(api::FadingState {
                from_token: fading.from_token,
                track: track_info_from_proto(fading.row.as_ref()?),
            })
        }),
        external: value
            .external
            .as_ref()
            .map(|external| api::ExternalPlayback {
                kind: external.kind.clone(),
                device: external.device.clone(),
            }),
        error: value.error.as_ref().map(error_body_from_proto),
        output_latency_ms: value.output_latency_ms,
        output: value.output.as_ref().map(output_route_from_proto),
        signal_path: value.signal_path.as_ref().map(signal_path_from_proto),
        sleep: value
            .sleep
            .as_ref()
            .and_then(|timer| match timer.kind.as_ref()? {
                sleep_timer::Kind::Deadline(d) => Some(api::SleepTimer::At {
                    at_ms: d.at_ms,
                    duration_ms: d.duration_ms,
                }),
                sleep_timer::Kind::EndOfTrack(_) => Some(api::SleepTimer::EndOfTrack),
            }),
        speed: value.speed,
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::sample_state;
    use super::*;

    #[test]
    fn player_state_round_trips() {
        let mut state = sample_state();
        for sleep in [
            None,
            Some(api::SleepTimer::At {
                at_ms: 250_000,
                duration_ms: 120_000,
            }),
            Some(api::SleepTimer::EndOfTrack),
        ] {
            state.sleep = sleep;
            let back = player_state_from_proto(&player_state_to_proto(&state));
            assert_eq!(state, back);
        }
    }

    #[test]
    fn an_output_device_round_trips() {
        let device = api::OutputDevice {
            id: "alsa:hw:CARD=0,DEV=0".into(),
            name: "HDA Intel PCH, ALC892 Analog".into(),
            kind: api::OutputKind::BuiltIn,
            is_default: true,
            exclusive: true,
        };
        assert_eq!(
            device,
            output_device_from_proto(&output_device_to_proto(&device))
        );
    }

    #[test]
    fn every_output_kind_round_trips() {
        for kind in [
            api::OutputKind::Unknown,
            api::OutputKind::BuiltIn,
            api::OutputKind::Wired,
            api::OutputKind::Display,
            api::OutputKind::Bluetooth,
            api::OutputKind::AirPlay,
            api::OutputKind::Network,
            api::OutputKind::Virtual,
            api::OutputKind::Aggregate,
            api::OutputKind::Cast,
        ] {
            assert_eq!(
                output_kind_from_proto(output_kind_to_proto(kind) as i32),
                kind
            );
        }
    }

    #[test]
    fn an_external_device_keeps_its_glyph() {
        let device = api::ExternalDevice {
            id: "d1".into(),
            name: "Kitchen".into(),
            kind: "Speaker".into(),
            icon: api::Icon::Class("ph-speaker-high".into()),
            active: true,
            output: None,
            picker: None,
        };
        assert_eq!(
            device,
            external_device_from_proto(&external_device_to_proto(&device))
        );
    }

    #[test]
    fn a_playback_target_keeps_its_output_kind() {
        let device = api::ExternalDevice {
            id: "cast:tv".into(),
            name: "Living Room TV".into(),
            kind: "Google Cast".into(),
            icon: api::Icon::default(),
            active: false,
            output: Some(api::OutputKind::Cast),
            picker: None,
        };
        assert_eq!(
            device,
            external_device_from_proto(&external_device_to_proto(&device))
        );
    }

    #[test]
    fn an_airplay_target_keeps_its_picker_context() {
        let device = api::ExternalDevice {
            id: "airplay:D2F1A3".into(),
            name: "Living Room".into(),
            kind: "AirPlay".into(),
            icon: api::Icon::default(),
            active: true,
            output: Some(api::OutputKind::AirPlay),
            picker: Some("D2F1A3".into()),
        };
        assert_eq!(
            device,
            external_device_from_proto(&external_device_to_proto(&device))
        );
    }
}
