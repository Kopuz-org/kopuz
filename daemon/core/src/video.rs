//! Music video pictures served to a frontend by range. The stream URL is signed for
//! this session and never leaves the daemon; a frontend asks by track key.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use api::{ApiError, VideoChunk, VideoRequest};
use server::source::VideoStream;

use crate::session::SessionHandle;

/// What one request answers at most. A webview asks again from where it got
/// to, so this bounds memory per request rather than what can be watched.
const MAX_CHUNK: u64 = 2 * 1024 * 1024;
/// googlevideo URLs live for hours; resolving again well before that costs
/// one player call per half hour of watching.
const STREAM_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_STREAMS: usize = 8;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

pub struct VideoService {
    db: db::Db,
    session: SessionHandle,
    http: &'static reqwest::Client,
    streams: Mutex<HashMap<String, (VideoStream, Instant)>>,
}

#[derive(Debug)]
enum Failure {
    Api(ApiError),
    /// The remote's own refusal; 403 and 410 mean the URL went stale.
    Status(reqwest::StatusCode),
}

impl Failure {
    fn stale(&self) -> bool {
        matches!(self, Self::Status(status) if matches!(status.as_u16(), 403 | 410))
    }

    fn into_api(self) -> ApiError {
        match self {
            Self::Api(error) => error,
            Self::Status(status) => ApiError::new(
                api::ErrorCode::SourceUnreachable,
                format!("the video stream answered {status}"),
            ),
        }
    }
}

impl VideoService {
    pub fn new(db: db::Db, session: SessionHandle) -> Arc<Self> {
        Arc::new(Self {
            db,
            session,
            http: server::ytmusic::innertube::http_client(),
            streams: Mutex::new(HashMap::new()),
        })
    }

    pub async fn chunk(&self, request: VideoRequest) -> Result<VideoChunk, ApiError> {
        let track = self
            .session
            .queued_track(&request.key)
            .await
            .ok_or_else(|| ApiError::not_found("that track is not queued"))?;
        if track.counterpart.as_deref().is_none_or(|other| other.video) {
            return Err(ApiError::invalid_input("that track is not a music video"));
        }
        let item_id = track.id.key().into_owned();
        let length = request.length.unwrap_or(MAX_CHUNK).clamp(1, MAX_CHUNK);
        tracing::debug!(start = request.start, length, "video range");
        let stream = self.stream(&item_id).await?;
        match self.fetch(&stream, request.start, length).await {
            Err(failure) if failure.stale() => {
                self.discard(&item_id, &stream);
                let stream = self.stream(&item_id).await?;
                let result = self.fetch(&stream, request.start, length).await;
                if result.as_ref().is_err_and(Failure::stale) {
                    self.discard(&item_id, &stream);
                }
                result.map_err(Failure::into_api)
            }
            other => other.map_err(Failure::into_api),
        }
    }

    fn discard(&self, item_id: &str, rejected: &VideoStream) {
        if let Ok(mut streams) = self.streams.lock()
            && streams
                .get(item_id)
                .is_some_and(|(s, _)| s.url == rejected.url)
        {
            streams.remove(item_id);
        }
    }

    async fn stream(&self, item_id: &str) -> Result<VideoStream, ApiError> {
        if let Ok(streams) = self.streams.lock()
            && let Some((stream, at)) = streams.get(item_id)
            && at.elapsed() < STREAM_TTL
        {
            return Ok(stream.clone());
        }
        let sources = self.session.sources();
        let source = server::source::active(self.db.clone(), &sources);
        if !source.capabilities().music_videos {
            return Err(ApiError::unsupported("this source has no music videos"));
        }
        let stream = source
            .video_stream(item_id)
            .await
            .map_err(crate::sources::source_error)?;
        if let Ok(mut streams) = self.streams.lock() {
            streams.retain(|_, (_, at)| at.elapsed() < STREAM_TTL);
            if streams.len() >= MAX_STREAMS {
                streams.clear();
            }
            streams.insert(item_id.to_string(), (stream.clone(), Instant::now()));
        }
        Ok(stream)
    }

    async fn fetch(
        &self,
        stream: &VideoStream,
        start: u64,
        length: u64,
    ) -> Result<VideoChunk, Failure> {
        let chunk = |total, bytes| VideoChunk {
            content_type: stream.content_type.clone(),
            start,
            total,
            bytes,
        };
        if stream.content_length.is_some_and(|total| start >= total) {
            return Ok(chunk(stream.content_length, Vec::new()));
        }
        let end = start.saturating_add(length.saturating_sub(1));
        let end = stream
            .content_length
            .map_or(end, |total| end.min(total.saturating_sub(1)));
        let mut request = self
            .http
            .get(&stream.url)
            .timeout(FETCH_TIMEOUT)
            .header(reqwest::header::RANGE, format!("bytes={start}-{end}"));
        if let Some(agent) = &stream.user_agent {
            request = request.header(reqwest::header::USER_AGENT, agent);
        }
        let unreachable = |_| {
            Failure::Api(ApiError::new(
                api::ErrorCode::SourceUnreachable,
                "the video stream could not be reached",
            ))
        };
        let response = request.send().await.map_err(unreachable)?;
        let (total, bytes) =
            read_bounded_chunk(response, start, length, stream.content_length).await?;
        Ok(chunk(total, bytes))
    }
}

/// Validates the range response status and reads at most `length` bytes so a
/// server ignoring `Range` (returning `200 OK` with a whole file) neither
/// corrupts non-zero offsets nor buffers an unbounded body into RAM.
async fn read_bounded_chunk(
    mut response: reqwest::Response,
    start: u64,
    length: u64,
    fallback_total: Option<u64>,
) -> Result<(Option<u64>, Vec<u8>), Failure> {
    let status = response.status();
    let partial = status == reqwest::StatusCode::PARTIAL_CONTENT;
    if !(partial || (status == reqwest::StatusCode::OK && start == 0)) {
        return Err(Failure::Status(status));
    }
    let total = if partial {
        response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.rsplit('/').next())
            .and_then(|total| total.parse().ok())
    } else {
        response.content_length()
    }
    .or(fallback_total);

    let limit = usize::try_from(length.min(MAX_CHUNK)).unwrap_or(MAX_CHUNK as usize);
    let mut bytes = Vec::with_capacity(limit.min(64 * 1024));
    while bytes.len() < limit {
        let Some(chunk) = response.chunk().await.map_err(|_| {
            Failure::Api(ApiError::new(
                api::ErrorCode::SourceUnreachable,
                "the video stream could not be reached",
            ))
        })?
        else {
            break;
        };
        let remaining = limit - bytes.len();
        let take = chunk.len().min(remaining);
        bytes.extend_from_slice(&chunk[..take]);
        if take < chunk.len() {
            break;
        }
    }
    Ok((total, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn serve_once(response: Vec<u8>) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(&response).await;
            }
        });
        format!("http://{addr}/video")
    }

    #[tokio::test]
    async fn rejects_200_ok_when_nonzero_offset_requested() {
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n0123456789abcdef"
                .to_vec(),
        )
        .await;
        let resp = utils::http::client().get(&url).send().await.expect("send");
        let err = read_bounded_chunk(resp, 10, 4, None).await.unwrap_err();
        assert!(matches!(err, Failure::Status(reqwest::StatusCode::OK)));
    }

    #[tokio::test]
    async fn caps_body_bytes_to_requested_length() {
        let body = vec![b'x'; 2048];
        let mut raw = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-2047/4096\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(&body);
        let url = serve_once(raw).await;
        let resp = utils::http::client().get(&url).send().await.expect("send");
        let (total, bytes) = read_bounded_chunk(resp, 0, 128, None).await.expect("chunk");
        assert_eq!(total, Some(4096));
        assert_eq!(bytes.len(), 128);
    }

    #[tokio::test]
    async fn accepts_200_ok_at_offset_zero_and_caps_to_length() {
        let body = vec![b'a'; 1024];
        let mut raw = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(&body);
        let url = serve_once(raw).await;
        let resp = utils::http::client().get(&url).send().await.expect("send");
        let (total, bytes) = read_bounded_chunk(resp, 0, 64, None).await.expect("chunk");
        assert_eq!(total, Some(1024));
        assert_eq!(bytes.len(), 64);
    }
}
