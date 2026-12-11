//! A tiny HTTP endpoint on the loopback interface, reachable only under a random path. QML calls
//! the daemon through it with `XMLHttpRequest`, and `Image` loads covers from it, so both get Qt's
//! own asynchronous loading and caching for free.

use std::collections::HashMap;
use std::sync::Mutex;

use futures_util::StreamExt as _;
use prost_reflect::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::link::{Failure, Link};
use crate::palette;

/// The base URL QML prefixes every request with, `http://127.0.0.1:port/token`.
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
    body: Vec<u8>,
}

struct Response {
    status: u16,
    kind: &'static str,
    body: Vec<u8>,
    cache: bool,
}

impl Response {
    fn json(status: u16, body: String) -> Self {
        Self {
            status,
            kind: "application/json; charset=utf-8",
            body: body.into_bytes(),
            cache: false,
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
        write(stream.get_mut(), response).await?;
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
    let artwork = request.query.get("q").map(String::as_str).unwrap_or("{}");
    match route {
        "art" => match cover(link, artwork).await {
            Ok(bytes) if !bytes.is_empty() => Response {
                status: 200,
                kind: sniff(&bytes),
                body: bytes,
                cache: true,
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
        _ => Response::missing(),
    }
}

/// A cover's bytes, from `GetArtwork`'s chunks, cached for a while so the palette and the
/// image of one cover cost one read.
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

/// One HTTP/1.1 request, or `None` when the peer closed the connection between requests.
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
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if length > 16 * 1024 * 1024 {
        return Err(std::io::Error::other("request body too large"));
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (decode(key), decode(value)))
        .collect();
    Ok(Some(Request {
        method,
        path: decode(path),
        query,
        body,
    }))
}

async fn write(stream: &mut TcpStream, response: Response) -> std::io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        404 => "Not Found",
        _ => "Error",
    };
    let cache = if response.cache {
        "Cache-Control: max-age=86400\r\n"
    } else {
        "Cache-Control: no-store\r\n"
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{cache}Connection: keep-alive\r\n\r\n",
        response.status,
        response.kind,
        response.body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&response.body).await?;
    stream.flush().await
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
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
