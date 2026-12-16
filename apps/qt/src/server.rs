use std::collections::HashMap;
use std::sync::Mutex;

use futures_util::StreamExt as _;
use prost_reflect::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::link::{Failure, Link};
use crate::palette;

pub async fn start(link: &'static Link) -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let token = token();
    let base = format!("http://127.0.0.1:{port}/{token}");
    let prefix = format!("/{token}/");
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let prefix = prefix.clone();
                    tokio::spawn(async move {
                        if let Err(error) = serve(link, stream, &prefix).await {
                            tracing::debug!(%error, "a local request failed");
                        }
                    });
                }
                Err(error) => tracing::warn!(%error, "the local endpoint stopped accepting"),
            }
        }
    });
    Ok(base)
}

fn token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or_default();
        bytes = nanos.to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    range: Option<String>,
    body: Vec<u8>,
}

struct Response {
    status: u16,
    kind: &'static str,
    body: Vec<u8>,
    cache: bool,
    headers: String,
}

impl Response {
    fn json(status: u16, body: String) -> Self {
        Self {
            status,
            kind: "application/json; charset=utf-8",
            body: body.into_bytes(),
            cache: false,
            headers: String::new(),
        }
    }

    fn missing() -> Self {
        Self::json(404, "{}".to_owned())
    }
}

async fn serve(link: &'static Link, stream: TcpStream, prefix: &str) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let Some(request) = read(&mut stream).await? else {
            return Ok(());
        };
        let response = match request.path.strip_prefix(prefix) {
            Some(route) => handle(link, &request, route).await,
            None => Response::missing(),
        };
        write(stream.get_mut(), response, request.method == "HEAD").await?;
    }
}

async fn handle(link: &'static Link, request: &Request, route: &str) -> Response {
    if let Some(name) = route.strip_prefix("call/") {
        if request.method != "POST" {
            return Response::missing();
        }
        let body = String::from_utf8_lossy(&request.body);
        return match link.call(name, &body).await {
            Ok(json) => Response::json(200, json),
            Err(failure) => Response::json(500, failure.json()),
        };
    }
    if route == "inspect-upload" && request.method == "POST" {
        return match inspect_upload(&request.body).await {
            Ok(json) => Response::json(200, json),
            Err(failure) => Response::json(500, failure.json()),
        };
    }
    if route == "upload" && request.method == "POST" {
        return match upload(link, &request.body).await {
            Ok(()) => Response::json(200, "{}".to_owned()),
            Err(failure) => Response::json(500, failure.json()),
        };
    }
    let artwork = request.query.get("q").map(String::as_str).unwrap_or("{}");
    match route {
        "art" => match cover(link, artwork).await {
            Ok(bytes) if !bytes.is_empty() => Response {
                status: 200,
                kind: sniff(&bytes),
                body: bytes,
                cache: true,
                headers: String::new(),
            },
            _ => Response::missing(),
        },
        "palette" => match cover(link, artwork).await {
            Ok(bytes) if !bytes.is_empty() => {
                match tokio::task::spawn_blocking(move || palette::from_image(&bytes)).await {
                    Ok(Some(json)) => Response::json(200, json),
                    _ => Response::missing(),
                }
            }
            _ => Response::missing(),
        },
        "video" => match video(link, request).await {
            Ok(response) => response,
            Err(failure) => Response::json(500, failure.json()),
        },
        _ => Response::missing(),
    }
}

fn grpc(link: &'static Link) -> Result<&'static client::GrpcApi, Failure> {
    static API: std::sync::OnceLock<client::GrpcApi> = std::sync::OnceLock::new();
    if let Some(api) = API.get() {
        return Ok(api);
    }
    let api = match &link.address {
        client::Address::Socket(path) => client::GrpcApi::new(path.clone()),
        client::Address::Tcp(host) => client::GrpcApi::connect_tcp(host.clone()),
    }
    .map_err(|error| Failure::invalid(error.to_string()))?;
    Ok(API.get_or_init(|| api))
}

async fn video(link: &'static Link, request: &Request) -> Result<Response, Failure> {
    use api::PlayerApi as _;
    const STEP: u64 = 1024 * 1024;
    let key = request
        .query
        .get("key")
        .cloned()
        .ok_or_else(|| Failure::invalid("a video request without a key".to_owned()))?;
    let (start, end) = request
        .range
        .as_deref()
        .and_then(|range| range.strip_prefix("bytes="))
        .and_then(|range| range.split_once('-'))
        .map(|(start, end)| (start.parse::<u64>().unwrap_or(0), end.parse::<u64>().ok()))
        .unwrap_or((0, None));
    if end.is_some_and(|end| end < start) {
        return Ok(Response {
            status: 416,
            kind: "text/plain",
            body: Vec::new(),
            cache: false,
            headers: "Content-Range: bytes */*\r\n".to_owned(),
        });
    }
    let length = end
        .map_or(STEP, |end| end.saturating_sub(start) + 1)
        .min(STEP);
    let chunk = grpc(link)?
        .video(api::VideoRequest {
            key,
            start,
            length: Some(length),
        })
        .await
        .map_err(|error| Failure::invalid(error.to_string()))?;
    let total = chunk
        .total
        .map_or("*".to_owned(), |total| total.to_string());
    if chunk.bytes.is_empty() {
        return Ok(Response {
            status: 416,
            kind: "text/plain",
            body: Vec::new(),
            cache: false,
            headers: format!("Content-Range: bytes */{total}\r\n"),
        });
    }
    let last = chunk.start + chunk.bytes.len() as u64 - 1;
    let kind = match chunk.content_type.as_str() {
        "video/webm" => "video/webm",
        "video/mp4" => "video/mp4",
        _ => "application/octet-stream",
    };
    Ok(Response {
        status: 206,
        kind,
        body: chunk.bytes,
        cache: false,
        headers: format!(
            "Accept-Ranges: bytes\r\nContent-Range: bytes {}-{last}/{total}\r\n",
            chunk.start
        ),
    })
}

async fn cover(link: &'static Link, request: &str) -> Result<Vec<u8>, Failure> {
    static RECENT: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
    if let Ok(recent) = RECENT.lock()
        && let Some((_, bytes)) = recent.iter().find(|(key, _)| key == request)
    {
        return Ok(bytes.clone());
    }
    let mut chunks = link.stream("GetArtwork", request).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk?;
        if let Some(value) = chunk.get_field_by_name("data")
            && let Value::Bytes(data) = value.as_ref()
        {
            bytes.extend_from_slice(data);
        }
    }
    if !bytes.is_empty()
        && let Ok(mut recent) = RECENT.lock()
    {
        recent.retain(|(key, _)| key != request);
        recent.push((request.to_owned(), bytes.clone()));
        if recent.len() > 24 {
            recent.remove(0);
        }
    }
    Ok(bytes)
}

fn sniff(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        [b'G', b'I', b'F', ..] => "image/gif",
        _ => "application/octet-stream",
    }
}

async fn read(stream: &mut BufReader<TcpStream>) -> std::io::Result<Option<Request>> {
    let mut head = Vec::with_capacity(1024);
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read_until(b'\n', &mut head).await? == 0 {
            return Ok(None);
        }
        if head.len() > 64 * 1024 {
            return Err(std::io::Error::other("request head too large"));
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let method = first.next().unwrap_or_default().to_owned();
    let target = first.next().unwrap_or_default();
    let headers: Vec<(&str, &str)> = lines.filter_map(|line| line.split_once(':')).collect();
    let header = |wanted: &str| {
        headers
            .iter()
            .find(|(name, _)| name.trim().eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.trim())
    };
    let length = header("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let range = header("range").map(str::to_owned);
    if length > 16 * 1024 * 1024 {
        return Err(std::io::Error::other("request body too large"));
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (decode_query(key), decode_query(value)))
        .collect();
    Ok(Some(Request {
        method,
        path: decode_path(path),
        query,
        range,
        body,
    }))
}

async fn write(stream: &mut TcpStream, response: Response, head_only: bool) -> std::io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        206 => "Partial Content",
        416 => "Range Not Satisfiable",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let cache = if response.cache {
        "Cache-Control: max-age=86400\r\n"
    } else {
        "Cache-Control: no-store\r\n"
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{cache}{}Connection: keep-alive\r\n\r\n",
        response.status,
        response.kind,
        response.body.len(),
        response.headers
    );
    stream.write_all(head.as_bytes()).await?;
    if !head_only {
        stream.write_all(&response.body).await?;
    }
    stream.flush().await
}

fn decode_path(text: &str) -> String {
    percent_decode(text, false)
}

fn decode_query(text: &str) -> String {
    percent_decode(text, true)
}

fn percent_decode(text: &str, plus_as_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' if plus_as_space => out.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(value) => {
                        out.push(value);
                        index += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadRequest {
    source_id: String,
    files: Vec<String>,
    album: Option<String>,
    new_album: Option<NewAlbum>,
}

#[derive(serde::Deserialize)]
struct NewAlbum {
    title: String,
    artist: Option<String>,
}

async fn inspect_upload(body: &[u8]) -> Result<String, Failure> {
    let paths: Vec<String> = serde_json::from_slice(body)
        .map_err(|error| Failure::invalid(format!("invalid selection: {error}")))?;
    let mut files = Vec::new();
    for path in paths {
        let metadata = tokio::fs::metadata(&path).await;
        let (size, error) = match metadata {
            Ok(info) if info.is_file() => (info.len(), None),
            Ok(_) => continue,
            Err(error) => (0, Some(error.to_string())),
        };
        files.push(serde_json::json!({ "path":path, "bytes":size, "error":error }));
    }
    Ok(serde_json::json!({ "files":files, "limit":api::MAX_MUSIC_UPLOAD_BYTES }).to_string())
}

async fn read_upload(path: &str, room: usize, album: bool) -> Result<Vec<u8>, Failure> {
    let too_large = || {
        Failure::invalid(i18n::t(if album {
            "upload_album_too_large"
        } else {
            "music_upload_too_large"
        }))
    };
    let failed = |error: std::io::Error| Failure::invalid(format!("{path}: {error}"));
    let file = tokio::fs::File::open(path).await.map_err(failed)?;
    let info = file.metadata().await.map_err(failed)?;
    if !info.is_file() || info.len() > room as u64 {
        return Err(too_large());
    }
    let mut content = Vec::with_capacity(info.len() as usize + 1);
    file.take(room as u64 + 1)
        .read_to_end(&mut content)
        .await
        .map_err(failed)?;
    if content.len() > room {
        return Err(too_large());
    }
    Ok(content)
}

async fn upload(link: &'static Link, body: &[u8]) -> Result<(), Failure> {
    use api::SourceApi as _;
    let request: UploadRequest = serde_json::from_slice(body)
        .map_err(|error| Failure::invalid(format!("a malformed upload: {error}")))?;
    let api = grpc(link)?;
    let mut files = Vec::with_capacity(request.files.len());
    let mut room = api::MAX_MUSIC_UPLOAD_BYTES;
    for path in &request.files {
        let content = read_upload(path, room, request.new_album.is_some()).await?;
        room -= content.len();
        let filename = std::path::Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        files.push(api::UploadFile { filename, content });
    }
    let sent = match request.new_album {
        Some(album) => {
            api.upload_album(api::AlbumUpload {
                source_id: request.source_id,
                title: album.title,
                artist: album.artist.filter(|artist| !artist.is_empty()),
                files,
            })
            .await
        }
        None => {
            for file in files {
                api.upload_track(api::TrackUpload {
                    source_id: request.source_id.clone(),
                    filename: file.filename,
                    content: file.content,
                    album: request.album.clone(),
                })
                .await
                .map_err(|error| Failure::invalid(error.to_string()))?;
            }
            Ok(())
        }
    };
    sent.map_err(|error| Failure::invalid(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{inspect_upload, read_upload};

    #[tokio::test]
    async fn upload_selection_checks_size_before_reading() -> Result<(), String> {
        let path = "Cargo.toml";
        let expected = tokio::fs::read(path).await.unwrap();
        let reply = inspect_upload(br#"["Cargo.toml", "src", "missing-audio-file"]"#)
            .await
            .map_err(|error| error.message)?;
        let data: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(data["files"][0]["bytes"], expected.len());
        assert!(data["files"][1]["error"].is_string());
        assert_eq!(data["limit"], api::MAX_MUSIC_UPLOAD_BYTES);
        assert!(read_upload(path, expected.len() - 1, false).await.is_err());
        assert!(read_upload(path, expected.len() - 1, true).await.is_err());
        assert_eq!(
            read_upload(path, expected.len(), false)
                .await
                .map_err(|error| error.message)?,
            expected
        );
        Ok(())
    }
}
