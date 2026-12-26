//! The receiver's control connection: RTSP and HTTP/1.1 requests on one TCP stream, which
//! [`Secure`] encrypts once pairing has agreed on keys.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use crate::secure::Secure;

pub(crate) const USER_AGENT: &str = "AirPlay/550.10";
pub(crate) const BINARY_PLIST: &str = "application/x-apple-binary-plist";
pub(crate) const OCTET_STREAM: &str = "application/octet-stream";
pub(crate) const RTSP: &str = "RTSP/1.0";
pub(crate) const HTTP: &str = "HTTP/1.1";
/// The longest message head and body a receiver is let send; its answers are a few kilobytes.
const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;

/// A request or a response: its first line, headers and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub start: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Message {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The status code of a response; `None` for a request.
    pub(crate) fn status(&self) -> Option<u16> {
        let mut parts = self.start.split(' ');
        let protocol = parts.next()?;
        if !protocol.starts_with("RTSP/") && !protocol.starts_with("HTTP/") {
            return None;
        }
        parts.next()?.parse().ok()
    }

    /// One complete message at the front of `bytes` and its length, or `None` until more
    /// arrives. A head or body past what any receiver sends is an error.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Option<(Self, usize)>, String> {
        let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
            if bytes.len() > MAX_HEAD {
                return Err("a message head runs past 64 KiB".to_string());
            }
            return Ok(None);
        };
        if end > MAX_HEAD {
            return Err("a message head runs past 64 KiB".to_string());
        }
        let head = std::str::from_utf8(&bytes[..end])
            .map_err(|_| "a message head is not text".to_string())?;
        let mut lines = head.split("\r\n");
        let start = lines.next().unwrap_or_default().to_string();
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
            .collect();
        let message = Self {
            start,
            headers,
            body: Vec::new(),
        };
        let length = match message.header("Content-Length") {
            Some(length) => length
                .parse::<usize>()
                .map_err(|_| format!("Content-Length {length:?} is not a number"))?,
            None => 0,
        };
        if length > MAX_BODY {
            return Err(format!("a message body of {length} bytes is past 4 MiB"));
        }
        let body_start = end + 4;
        let body_end = body_start + length;
        let Some(body) = bytes.get(body_start..body_end) else {
            return Ok(None);
        };
        Ok(Some((
            Self {
                body: body.to_vec(),
                ..message
            },
            body_end,
        )))
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut head = self.start.clone();
        for (key, value) in &self.headers {
            head.push_str(&format!("\r\n{key}: {value}"));
        }
        head.push_str(&format!("\r\nContent-Length: {}\r\n\r\n", self.body.len()));
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// One request on the connection, before the headers every request carries.
pub(crate) struct Request<'a> {
    pub method: &'a str,
    pub uri: &'a str,
    pub protocol: &'a str,
    pub headers: Vec<(&'a str, String)>,
    pub content_type: Option<&'a str>,
    pub body: Vec<u8>,
}

impl<'a> Request<'a> {
    pub(crate) fn new(method: &'a str, uri: &'a str) -> Self {
        Self {
            method,
            uri,
            protocol: RTSP,
            headers: Vec::new(),
            content_type: None,
            body: Vec::new(),
        }
    }

    pub(crate) fn http(mut self) -> Self {
        self.protocol = HTTP;
        self
    }

    pub(crate) fn header(mut self, name: &'a str, value: impl ToString) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }

    pub(crate) fn body(mut self, content_type: &'a str, body: Vec<u8>) -> Self {
        self.content_type = Some(content_type);
        self.body = body;
        self
    }

    pub(crate) fn plist(self, value: &plist::Value) -> Result<Self, String> {
        let mut body = Vec::new();
        value
            .to_writer_binary(&mut body)
            .map_err(|error| error.to_string())?;
        Ok(self.body(BINARY_PLIST, body))
    }
}

/// Decodes a binary plist body.
pub(crate) fn plist(body: &[u8]) -> Result<plist::Value, String> {
    plist::Value::from_reader(std::io::Cursor::new(body)).map_err(|error| error.to_string())
}

pub(crate) struct Connection {
    stream: TcpStream,
    secure: Option<Secure>,
    /// Plaintext read past the last message.
    buffer: Vec<u8>,
    /// Reusable scratch buffer for socket reads.
    read_buf: Vec<u8>,
    cseq: u32,
    /// Identifies this sender to the receiver across its requests.
    dacp_id: String,
    active_remote: u32,
    pub timeout: Duration,
}

/// The error a request the receiver let time out fails with.
pub(crate) fn no_answer(method: &str) -> String {
    format!("the receiver did not answer {method}")
}

impl Connection {
    pub(crate) async fn connect(address: SocketAddr, timeout: Duration) -> Result<Self, String> {
        let stream = tokio::time::timeout(timeout, TcpStream::connect(address))
            .await
            .map_err(|_| "the receiver did not answer".to_string())?
            .map_err(|error| error.to_string())?;
        Ok(Self::over(stream, timeout))
    }

    /// The connection on an open stream, from either end.
    pub(crate) fn over(stream: TcpStream, timeout: Duration) -> Self {
        let _ = stream.set_nodelay(true);
        let [a, b, c, d, e, f, g, h, i, j, k, l, ..] = *uuid::Uuid::new_v4().as_bytes();
        Self {
            stream,
            secure: None,
            buffer: Vec::new(),
            read_buf: Vec::new(),
            cseq: 0,
            dacp_id: format!("{:016X}", u64::from_be_bytes([a, b, c, d, e, f, g, h])),
            active_remote: u32::from_be_bytes([i, j, k, l]),
            timeout,
        }
    }

    pub(crate) fn local_address(&self) -> Result<SocketAddr, String> {
        self.stream.local_addr().map_err(|error| error.to_string())
    }

    pub(crate) fn peer_address(&self) -> Result<SocketAddr, String> {
        self.stream.peer_addr().map_err(|error| error.to_string())
    }

    /// Everything from now on is encrypted.
    pub(crate) fn encrypt(&mut self, secure: Secure) {
        self.secure = Some(secure);
    }

    /// Sends `request` and waits for its response; a status other than 200 is an error that names it.
    pub(crate) async fn exchange(&mut self, request: Request<'_>) -> Result<Message, String> {
        let what = format!("{} {}", request.method, request.uri);
        let response = self.send(request).await?;
        match response.status() {
            Some(200) => Ok(response),
            Some(status) => Err(format!("{what} answered {status}")),
            None => Err(format!("{what} got a request back: {}", response.start)),
        }
    }

    /// Sends `request` and returns its response whatever the status.
    pub(crate) async fn send(&mut self, request: Request<'_>) -> Result<Message, String> {
        self.cseq += 1;
        let mut headers = vec![
            ("CSeq".to_string(), self.cseq.to_string()),
            ("User-Agent".to_string(), USER_AGENT.to_string()),
            ("DACP-ID".to_string(), self.dacp_id.clone()),
            ("Active-Remote".to_string(), self.active_remote.to_string()),
            ("Client-Instance".to_string(), self.dacp_id.clone()),
        ];
        if let Some(content_type) = request.content_type {
            headers.push(("Content-Type".to_string(), content_type.to_string()));
        }
        headers.extend(
            request
                .headers
                .into_iter()
                .map(|(key, value)| (key.to_string(), value)),
        );
        let message = Message {
            start: format!("{} {} {}", request.method, request.uri, request.protocol),
            headers,
            body: request.body,
        };
        let method = request.method;
        let response = tokio::time::timeout(self.timeout, async {
            self.write(&message.encode()).await?;
            self.read().await
        })
        .await
        .map_err(|_| no_answer(method))??;
        tracing::debug!(request = %message.start, answer = %response.start, "AirPlay exchange");
        Ok(response)
    }

    pub(crate) async fn write(&mut self, plain: &[u8]) -> Result<(), String> {
        let bytes = match self.secure.as_mut() {
            Some(secure) => secure.seal(plain),
            None => plain.to_vec(),
        };
        self.stream
            .write_all(&bytes)
            .await
            .map_err(|error| error.to_string())
    }

    /// The next whole message from the receiver.
    pub(crate) async fn read(&mut self) -> Result<Message, String> {
        if self.read_buf.is_empty() {
            self.read_buf.resize(16 * 1024, 0);
        }
        loop {
            if let Some((message, used)) = Message::parse(&self.buffer)? {
                self.buffer.drain(..used);
                return Ok(message);
            }
            let read = self
                .stream
                .read(&mut self.read_buf)
                .await
                .map_err(|error| error.to_string())?;
            if read == 0 {
                return Err("the receiver closed the connection".to_string());
            }
            match self.secure.as_mut() {
                Some(secure) => {
                    let plain = secure.open(&self.read_buf[..read])?;
                    self.buffer.extend(plain);
                }
                None => self.buffer.extend_from_slice(&self.read_buf[..read]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_is_parsed_once_its_body_is_in() {
        let bytes = b"RTSP/1.0 200 OK\r\nCSeq: 3\r\ncontent-length: 4\r\n\r\nbo";
        assert_eq!(Message::parse(bytes).unwrap(), None);
        let whole = [&bytes[..], b"dyRTSP/1.0"].concat();
        let (message, used) = Message::parse(&whole).unwrap().unwrap();
        assert_eq!(message.status(), Some(200));
        assert_eq!(message.header("cseq"), Some("3"));
        assert_eq!(message.body, b"body");
        assert_eq!(&whole[used..], b"RTSP/1.0");
    }

    #[test]
    fn an_oversized_or_unending_message_is_refused() {
        for length in ["18446744073709551615", "4194305"] {
            let head = format!("RTSP/1.0 200 OK\r\nContent-Length: {length}\r\n\r\n");
            assert!(Message::parse(head.as_bytes()).is_err(), "{length}");
        }
        let endless = [&b"RTSP/1.0 200 OK\r\nX: "[..], &[b'a'; MAX_HEAD]].concat();
        assert!(Message::parse(&endless).is_err());
        let short = b"RTSP/1.0 200 OK\r\nX: a";
        assert_eq!(Message::parse(short).unwrap(), None);
    }

    #[test]
    fn a_request_has_no_status() {
        let (message, _) = Message::parse(b"POST /command RTSP/1.0\r\nCSeq: 1\r\n\r\n")
            .unwrap()
            .unwrap();
        assert_eq!(message.status(), None);
        assert_eq!(message.body, b"");
    }

    #[test]
    fn an_encoded_message_parses_back() {
        let message = Message {
            start: "SETUP rtsp://10.0.0.2/1 RTSP/1.0".into(),
            headers: vec![("CSeq".into(), "1".into())],
            body: b"abc".to_vec(),
        };
        let (parsed, _) = Message::parse(&message.encode()).unwrap().unwrap();
        assert_eq!(parsed.body, b"abc");
        assert_eq!(parsed.header("Content-Length"), Some("3"));
    }
}
