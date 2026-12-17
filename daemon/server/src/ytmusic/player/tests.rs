use super::*;
use serde_json::json;

#[tokio::test]
async fn a_brand_account_never_takes_the_google_accounts_tracking() {
    let cookies = "SAPISID=abc";
    let own = tracking_key(cookies, "v").unwrap();
    let brand = innertube::as_account(Some("42".into()), async {
        tracking_key(cookies, "v").unwrap()
    })
    .await;
    assert_ne!(own, brand);
}

/// The anonymous client ends on LOGIN_REQUIRED for anything YouTube gates,
/// so that line alone told a signed-in user to sign in. The reason their
/// own path failed has to travel with it.
#[test]
fn the_failure_names_the_signed_in_reason_not_just_the_last_client() {
    let message = all_paths_failed(
        Some("WEB_REMIX playability UNPLAYABLE: try again later"),
        "VISIONOS playability LOGIN_REQUIRED: Sign in to confirm you're not a bot",
        "PO mint: minter unavailable",
    )
    .message;

    assert!(
        message.contains("signed-in: WEB_REMIX playability UNPLAYABLE: try again later"),
        "{message}"
    );
    assert!(message.contains("anonymous: VISIONOS"), "{message}");
    assert!(message.contains("anonymous+pot: PO mint"), "{message}");
}

#[test]
fn a_skipped_signed_in_path_says_so_rather_than_looking_like_a_success() {
    let message = all_paths_failed(None, "VISIONOS: nope", "PO mint: minter unavailable").message;
    assert!(message.contains("signed-in: not attempted"), "{message}");
}

fn refusal(decipher: Option<&str>, anonymous: &str) -> Refusal {
    all_paths_failed(decipher, anonymous, "PO mint: minter unavailable").refusal
}

/// A bot check is about the network, so it wins over everything a
/// client said next to it, including the signed-in LOGIN_REQUIRED it
/// arrives as.
#[test]
fn a_bot_check_anywhere_is_reported_as_one() {
    assert_eq!(
        refusal(
            Some("WEB_REMIX playability LOGIN_REQUIRED: Sign in to confirm you're not a bot"),
            "VISIONOS playability LOGIN_REQUIRED: Sign in to confirm you're not a bot",
        ),
        Refusal::Challenged
    );
    assert_eq!(
        refusal(None, &format!("{}: HTTP 403", innertube::GOOGLE_BLOCK)),
        Refusal::Challenged
    );
}

/// The anonymous client says LOGIN_REQUIRED for anything gated, so only
/// the signed-in client saying it means the session is gone.
#[test]
fn only_a_signed_in_login_required_blames_the_session() {
    assert_eq!(
        refusal(
            Some("WEB_REMIX playability LOGIN_REQUIRED: Please sign in"),
            "VISIONOS playability LOGIN_REQUIRED: Please sign in",
        ),
        Refusal::SessionExpired
    );
    assert_eq!(
        refusal(None, "VISIONOS playability LOGIN_REQUIRED: Please sign in"),
        Refusal::ServiceRefused
    );
}

#[test]
fn an_item_youtube_calls_unavailable_is_reported_as_such() {
    assert_eq!(
        refusal(None, "VISIONOS playability ERROR: Video unavailable"),
        Refusal::Unavailable
    );
    assert_eq!(
        refusal(
            Some("WEB_REMIX playability LOGIN_REQUIRED: This video is private"),
            "VISIONOS playability LOGIN_REQUIRED: This video is private",
        ),
        Refusal::Unavailable
    );
}

#[test]
fn no_answer_from_any_client_is_a_network_failure() {
    assert_eq!(
        refusal(
            Some("watch page fetch: error sending request"),
            "VISIONOS: player HTTP: error sending request",
        ),
        Refusal::Network
    );
    assert_eq!(
        refusal(
            Some("WEB_REMIX playability UNPLAYABLE: try again later"),
            "VISIONOS: player HTTP: error sending request",
        ),
        Refusal::ServiceRefused
    );
}

/// The anonymous path decides whether to mint a content token by asking
/// `is_google_block` about the error it just got, and that answer is a
/// `starts_with` on the transport's own prefix. A client label in front of
/// it made the block unrecognisable and bought a pointless mint.
#[test]
fn the_abuse_page_stays_recognisable_through_the_client_label() {
    let block = labelled(format!("{}: HTTP 403", innertube::GOOGLE_BLOCK));
    assert!(innertube::is_google_block(&block), "{block}");

    let other = labelled("returned no plain audio format".to_string());
    assert!(!innertube::is_google_block(&other), "{other}");
    assert_eq!(other, "VISIONOS: returned no plain audio format");
}

async fn googlevideo() -> std::net::SocketAddr {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 4096];
            let n = socket.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            let status = if request.starts_with("GET /gated") {
                "403 Forbidden"
            } else {
                "206 Partial Content"
            };
            let _ = socket
                .write_all(
                    format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .await;
        }
    });
    addr
}

fn stream_at(addr: std::net::SocketAddr, path: &str) -> YtStreamInfo {
    YtStreamInfo {
        url: format!("http://{addr}/{path}"),
        format: AudioFormat::Webm,
        user_agent: VISIONOS.user_agent.to_string(),
        content_length: Some(4096),
        duration_secs: Some(212),
        bitrate: Some(136544),
        itag: Some(251),
        range_safe: true,
        loudness_db: None,
    }
}

#[tokio::test]
async fn a_gated_url_is_replaced_by_a_working_one() {
    let addr = googlevideo().await;
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let info = recheck_gated(
        stream_at(addr, "gated"),
        || {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move { Ok(stream_at(addr, "good")) }
        },
        "VISIONOS",
    )
    .await
    .unwrap();
    assert!(info.url.ends_with("/good"), "{}", info.url);
    assert!(info.range_safe);
    assert_eq!(calls.into_inner(), 1);
}

#[tokio::test]
async fn a_url_gated_on_every_resolve_is_refused() {
    let addr = googlevideo().await;
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let result = recheck_gated(
        stream_at(addr, "gated"),
        || {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move { Ok(stream_at(addr, "gated")) }
        },
        "VISIONOS",
    )
    .await;
    assert!(result.is_err());
    assert_eq!(calls.into_inner(), GATED_RETRIES);
}

#[tokio::test]
async fn a_failed_resolve_of_a_gated_url_reports_its_error() {
    let addr = googlevideo().await;
    let result = recheck_gated(
        stream_at(addr, "gated"),
        || async { Err("VISIONOS playability ERROR: nope".to_string()) },
        "VISIONOS",
    )
    .await;
    assert_eq!(result.unwrap_err(), "VISIONOS playability ERROR: nope");
}

#[tokio::test]
async fn a_working_url_is_not_resolved_again() {
    let addr = googlevideo().await;
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let info = recheck_gated(
        stream_at(addr, "good"),
        || {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move { Ok(stream_at(addr, "gated")) }
        },
        "VISIONOS",
    )
    .await
    .unwrap();
    assert!(info.url.ends_with("/good"), "{}", info.url);
    assert!(info.range_safe);
    assert_eq!(calls.into_inner(), 0);
}

#[test]
fn pick_plain_format_carries_bitrate_and_itag() {
    let json = json!({
        "streamingData": { "adaptiveFormats": [
            { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"",
              "bitrate": 136544, "contentLength": "3433755",
              "url": "https://r.googlevideo.com/v?n=N" }
        ]},
        "videoDetails": { "lengthSeconds": "212" }
    });
    let info = pick_plain_format(&json, WEB_REMIX, StreamQuality::High)
        .expect("should pick a plain format");
    assert_eq!(info.itag, Some(251));
    assert_eq!(info.bitrate, Some(136544));
    assert_eq!(info.duration_secs, Some(212));
}

#[test]
fn the_video_is_the_tallest_h264_under_the_cap() {
    let json = json!({ "streamingData": { "adaptiveFormats": [
        { "itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "height": 1080,
          "bitrate": 4000000, "url": "https://x/137", "contentLength": "80911999" },
        { "itag": 401, "mimeType": "video/mp4; codecs=\"av01.0.12M.08\"", "height": 2160,
          "bitrate": 9000000, "url": "https://x/401" },
        { "itag": 248, "mimeType": "video/webm; codecs=\"vp9\"", "height": 1080,
          "bitrate": 2000000, "url": "https://x/248" },
        { "itag": 299, "mimeType": "video/mp4; codecs=\"avc1.64002a\"", "height": 1440,
          "bitrate": 6000000, "url": "https://x/299" },
        { "itag": 136, "mimeType": "video/mp4; codecs=\"avc1.4D401F\"", "height": 720,
          "bitrate": 1500000, "signatureCipher": "s=abc" },
        { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 136544,
          "url": "https://x/251" }
    ]}});
    let format = pick_video_format(&json, true).expect("a plain H.264 format");
    assert_eq!(format["itag"], 137);
    let stream = video_stream_from(format, "https://x/137".into(), VISIONOS).unwrap();
    assert_eq!(stream.mime, "video/mp4");
    assert_eq!(stream.content_length, Some(80_911_999));

    let mut ciphered = json.clone();
    ciphered["streamingData"]["adaptiveFormats"][0]["url"] = Value::Null;
    assert!(pick_video_format(&ciphered, true).is_none());
    assert_eq!(pick_video_format(&ciphered, false).unwrap()["itag"], 137);
}

#[test]
fn stream_info_from_carries_bitrate_and_itag() {
    let json = json!({ "videoDetails": { "lengthSeconds": "212" } });
    let fmt = json!({ "itag": 774, "mimeType": "audio/webm; codecs=\"opus\"",
                          "bitrate": 270204, "contentLength": "6852699" });
    let info = stream_info_from(&json, &fmt, "https://x/y".into(), WEB_REMIX)
        .expect("should build stream info");
    assert_eq!(info.itag, Some(774));
    assert_eq!(info.bitrate, Some(270204));
    assert_eq!(info.duration_secs, Some(212));
}

#[test]
fn a_recorded_player_response_carries_its_loudness() {
    let json: Value =
        serde_json::from_str(include_str!("../testdata/player_web_remix.json")).unwrap();
    let formats = json
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten();
    let fmt = choose_format(formats, StreamQuality::High, false).expect("an audio format");
    let info = stream_info_from(&json, fmt, "https://x/y".into(), WEB_REMIX)
        .expect("should build stream info");
    let loudness = info.loudness_db.expect("loudnessDb");
    assert!((loudness - -6.11).abs() < 1e-3, "{loudness}");
}

#[test]
fn visionos_loudness_is_rebased_onto_the_web_target() {
    let json = json!({ "playerConfig": { "audioConfig": {
        "perceptualLoudnessDb": -5.24,
        "trackAbsoluteLoudnessLkfs": -5.24,
        "loudnessTargetLkfs": -14
    }}});
    let loudness = loudness_db(&json).expect("loudness");
    assert!((loudness - 1.76).abs() < 1e-3, "{loudness}");

    let only_relative = json!({ "playerConfig": { "audioConfig": { "loudnessDb": 2.5 }}});
    assert_eq!(loudness_db(&only_relative), Some(2.5));
}

#[test]
fn a_response_without_loudness_carries_none() {
    let json = json!({ "videoDetails": { "lengthSeconds": "212" } });
    let fmt = json!({ "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"" });
    let info = stream_info_from(&json, &fmt, "https://x/y".into(), WEB_REMIX).unwrap();
    assert_eq!(info.loudness_db, None);
}

/// Skrillex, "Bangarang", about -5 LKFS.
#[tokio::test]
#[ignore = "hits live YouTube"]
async fn resolve_reports_loudness() {
    let info = resolve("YJVmu6yttiw", None, StreamQuality::High)
        .await
        .expect("resolve should succeed");
    let loudness = info.loudness_db.expect("loudnessDb");
    let gain = config::loudness_gain(loudness);
    tracing::info!(
        loudness,
        gain,
        gain_db = 20.0 * gain.log10(),
        "resolved loudness"
    );
    assert!(gain < 1.0, "a track this loud is turned down");
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../testdata/player_formats.json")).expect("fixture parses")
}

fn chosen(json: &Value, quality: StreamQuality, plain: bool) -> Option<u32> {
    let formats = json
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter(|f| !plain || f.get("url").is_some());
    choose_format(formats, quality, plain).and_then(itag_of)
}

/// Normal stays on 251: its peak bitrate is over the cap, but the cap is on
/// the average.
#[test]
fn the_signed_in_path_picks_by_quality() {
    let json = fixture();
    assert!(offers_premium(&json));
    assert_eq!(chosen(&json, StreamQuality::High, false), Some(774));
    assert_eq!(chosen(&json, StreamQuality::Normal, false), Some(251));
    assert_eq!(chosen(&json, StreamQuality::Low, false), Some(249));
}

/// The anonymous path only sees plain URLs, so Premium never reaches it.
#[test]
fn the_anonymous_path_picks_by_quality() {
    let json = fixture();
    for (quality, itag) in [
        (StreamQuality::High, 251),
        (StreamQuality::Normal, 251),
        (StreamQuality::Low, 249),
    ] {
        assert_eq!(chosen(&json, quality, true), Some(itag), "{quality:?}");
        let info = pick_plain_format(&json, VISIONOS, quality).expect("a plain format");
        assert_eq!(info.itag, Some(itag), "{quality:?}");
    }
}

#[test]
fn quality_falls_back_to_decodable_aac_and_then_to_the_smallest_format() {
    let mut json = fixture();
    let formats = json
        .pointer_mut("/streamingData/adaptiveFormats")
        .and_then(|v| v.as_array_mut())
        .expect("formats");
    formats.retain(|f| !f["mimeType"].as_str().unwrap_or("").contains("webm"));
    assert!(offers_premium(&json), "141 is still offered");
    assert_eq!(chosen(&json, StreamQuality::High, false), Some(141));
    assert_eq!(chosen(&json, StreamQuality::Normal, false), Some(140));
    assert_eq!(chosen(&json, StreamQuality::Low, false), Some(140));

    let only_large = serde_json::json!([
        { "itag": 140, "mimeType": "audio/mp4", "averageBitrate": 129478 },
        { "itag": 251, "mimeType": "audio/webm", "averageBitrate": 131468 },
    ]);
    let pick = choose_format(only_large.as_array().unwrap(), StreamQuality::Low, true);
    assert_eq!(pick.and_then(itag_of), Some(140));

    let he_aac_or_large = serde_json::json!([
        { "itag": 139, "mimeType": "audio/mp4; codecs=\"mp4a.40.5\"", "averageBitrate": 48782 },
        { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "averageBitrate": 131468 },
    ]);
    let pick = choose_format(
        he_aac_or_large.as_array().unwrap(),
        StreamQuality::Low,
        true,
    );
    assert_eq!(pick.and_then(itag_of), Some(251));
}

/// End-to-end: resolve a public track (decipher via the SubprocessEngine)
/// and assert the resolved stream carries a real bitrate + itag — the same
/// `YtStreamInfo` the player controller stamps onto the bottom bar.
#[tokio::test]
#[ignore = "hits live YouTube + needs a system JS runtime"]
async fn resolve_populates_bitrate_itag_duration() {
    let info = resolve("dQw4w9WgXcQ", None, StreamQuality::High)
        .await
        .expect("resolve should succeed");
    tracing::debug!(
        "[test] resolved itag={:?} bitrate={:?} kbps duration={:?}s",
        info.itag,
        info.bitrate.map(|b| b / 1000),
        info.duration_secs,
    );
    assert!(info.itag.is_some(), "itag must be set");
    assert!(
        info.bitrate.unwrap_or(0) > 0,
        "bitrate must be > 0, got {:?}",
        info.bitrate
    );
    assert!(info.duration_secs.unwrap_or(0) > 0, "duration must be set");
}
