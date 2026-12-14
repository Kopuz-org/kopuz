//! Sample `api` values shared by the round-trip tests.

pub(super) fn sample_state() -> api::PlayerState {
    api::PlayerState {
        rev: 41,
        now_ms: 182_734,
        phase: api::Phase::Playing,
        intent: api::Intent::Loading {
            token: 7,
            from_token: Some(6),
        },
        track: Some(api::TrackInfo {
            key: "k".into(),
            uid: "ytmusic:k".into(),
            title: "t".into(),
            artist: "a".into(),
            album: "al".into(),
            album_id: "MPRE1".into(),
            duration_ms: Some(223_000),
            khz: 44,
            bitrate: 320,
            bit_depth: 0,
            kind: api::TrackKind::Normal,
            seekable: true,
            artwork: Some(api::ArtworkRef {
                target: api::ArtworkTarget::Track("k".into()),
                version: 9,
            }),
            credits: vec![api::ArtistCredit {
                name: "a".into(),
                key: Some(String::from("UC-a")),
            }],
            ..Default::default()
        }),
        position: Some(api::PositionAnchor {
            ms: 63_210,
            at_ms: 182_734,
            playing: true,
        }),
        queue: api::QueueSummary {
            rev: 39,
            length: 42,
            index: Some(3),
            shuffle: true,
            loop_mode: api::LoopMode::Queue,
            context: Some(api::QueueContext::Album { id: "MPRE1".into() }),
        },
        volume: 0.8,
        muted: true,
        buffered: vec![api::BufferedRange {
            start: 0,
            end: 4096,
            total: Some(8192),
        }],
        fading: Some(api::FadingState {
            from_token: 6,
            track: api::TrackInfo {
                uid: "f".into(),
                ..Default::default()
            },
        }),
        external: Some(api::ExternalPlayback {
            kind: "spotify".into(),
            device: None,
        }),
        error: Some(api::ErrorBody {
            code: api::ErrorCode::SourceUnreachable,
            message: "m".into(),
            reason: None,
        }),
        output_latency_ms: Some(120),
        output: Some(api::OutputRoute {
            id: "coreaudio:491e7c1f-Audio".into(),
            name: "AirPlay".into(),
            kind: api::OutputKind::AirPlay,
            system_default: true,
        }),
        speed: 1.25,
        sleep: None,
    }
}
