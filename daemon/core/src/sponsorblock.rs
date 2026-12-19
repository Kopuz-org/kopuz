//! Opt-in SponsorBlock lookup. Send a short hash prefix and match locally.

use api::{ApiError, ErrorCode, SponsorSegment};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Recording {
    #[serde(rename = "videoID")]
    video_id: String,
    segments: Vec<Segment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Segment {
    segment: [f64; 2],
    category: String,
    action_type: String,
}

fn sponsored(id: &str, records: Vec<Recording>) -> Vec<SponsorSegment> {
    let mut result: Vec<_> = records
        .into_iter()
        .filter(|record| record.video_id == id)
        .flat_map(|record| record.segments)
        .filter(|s| s.category == "sponsor" && s.action_type == "skip")
        .filter_map(|s| {
            let [start, end] = s.segment;
            (start >= 0. && end > start && end <= 86400.).then_some(SponsorSegment {
                start_ms: (start * 1000.).round() as u64,
                end_ms: (end * 1000.).round() as u64,
            })
        })
        .collect();
    result.sort_unstable_by_key(|s| s.start_ms);
    result
}

pub(crate) async fn lookup(url: &str) -> Result<Vec<SponsorSegment>, ApiError> {
    let Some(id) = url.strip_prefix("https://music.youtube.com/watch?v=") else {
        return Ok(Vec::new());
    };
    lookup_video(id).await
}

pub(crate) async fn lookup_video(id: &str) -> Result<Vec<SponsorSegment>, ApiError> {
    if id.len() != 11
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Ok(Vec::new());
    }
    let hash = Sha256::digest(id.as_bytes());
    let endpoint = format!(
        "https://sponsor.ajay.app/api/skipSegments/{:02x}{:02x}",
        hash[0], hash[1]
    );
    let unavailable =
        |_: reqwest::Error| ApiError::new(ErrorCode::SourceUnreachable, "SponsorBlock unavailable");
    let response = server::ytmusic::innertube::http_client()
        .get(endpoint)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .map_err(unavailable)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let records = response
        .error_for_status()
        .map_err(unavailable)?
        .json()
        .await
        .map_err(unavailable)?;
    Ok(sponsored(id, records))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_valid_sponsors_for_the_exact_recording_are_kept() {
        let records = serde_json::from_str(r#"[
            {"videoID":"another","segments":[{"segment":[0,1],"actionType":"skip","category":"sponsor"}]},
            {"videoID":"wanted","segments":[
                {"segment":[2,1],"actionType":"skip","category":"sponsor"},
                {"segment":[2,3],"actionType":"mute","category":"sponsor"},
                {"segment":[4,5],"actionType":"skip","category":"intro"},
                {"segment":[2.25,4.5],"actionType":"skip","category":"sponsor"}
            ]}
        ]"#).unwrap();
        assert_eq!(
            sponsored("wanted", records),
            [SponsorSegment {
                start_ms: 2250,
                end_ms: 4500
            }]
        );
    }
}
