//! What a plugin can reach: the host side of its imports.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use wasmtime::component::ResourceTable;
use wasmtime::{StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};

use crate::bindings::kopuz::plugin::{browser, decryption, details, http, log, tcp};
use crate::manifest::Permissions;

pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

const MAX_BODY_BYTES: usize = 512 * 1024 * 1024;

/// Room for the largest upload a plugin takes (Clippsly's 500 MiB) twice over:
/// wrapping it in a request body can move it to a bigger allocation, and the
/// old one is still live while it is copied.
const MAX_MEMORY_BYTES: usize = 1280 * 1024 * 1024;

const MAX_CONNECTIONS: usize = 8;

/// Background requests a plugin may have at once, answered or not.
const MAX_BACKGROUND: usize = 8;

/// An answer held between calls lives outside the plugin's memory limit, so
/// it is kept far smaller than one `send` reads during its call.
const MAX_BACKGROUND_BODY_BYTES: usize = 16 * 1024 * 1024;

/// A background request outlives any call, so its own timeout is bounded.
const MAX_BACKGROUND_TIMEOUT: Duration = Duration::from_secs(5 * 60);

type HttpAnswer = Result<http::Response, http::HttpError>;

const MAX_READ_BYTES: usize = 64 * 1024;

/// How long the person has to finish a sign-in in their browser.
pub(crate) const SIGN_IN_LIMIT: Duration = Duration::from_secs(5 * 60);

/// Opens a URL in the person's browser.
pub type Opener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// How the host reads a stream its plugin said is encrypted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decryption {
    pub key: [u8; 16],
    pub iv: [u8; 16],
    /// Decrypted bytes at the start of the file that are not audio.
    pub skip: u32,
}

pub(crate) struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    pub(crate) limits: StoreLimits,
    plugin_id: Arc<str>,
    permissions: Arc<Permissions>,
    /// What `$server` names.
    server_host: Option<String>,
    /// Nothing when it failed to build, since a client without the gate and
    /// redirect policy is no substitute.
    client: Option<reqwest::Client>,
    /// Bit depths the running call reported, by item id; the session takes them once it returns.
    pub(crate) bit_depths: HashMap<String, u8>,
    /// Tempos the running call reported, by item id; taken like `bit_depths`.
    pub(crate) bpms: HashMap<String, f32>,
    /// Decryptions the running call reported, by stream URL; taken like `bit_depths`.
    pub(crate) decryptions: HashMap<String, Decryption>,
    connections: HashMap<u32, tokio::net::TcpStream>,
    next_connection: u32,
    background: Background,
    /// Set only while a call that may sign in runs.
    opener: Option<Opener>,
    /// Set only for an integration the host runs.
    bridge: Option<std::sync::Arc<dyn crate::Bridge>>,
}

impl State {
    pub(crate) fn new(
        plugin_id: Arc<str>,
        permissions: Arc<Permissions>,
        server_url: &str,
        folders: &[String],
    ) -> Self {
        let server_host = host_of(server_url);
        let client = client_for(&permissions, server_host.clone());
        // Linked so `std` runs, with no sockets or environment, and no files
        // beyond the source's folders for a plugin allowed to read them.
        let mut wasi = WasiCtx::builder();
        if permissions.reads_folders() {
            for folder in folders {
                let guest = crate::folders::guest_path(folder);
                if let Err(error) = wasi.preopened_dir(folder, &guest, FsPerms::ReadOnly) {
                    tracing::warn!(plugin = %plugin_id, %folder, error = %format!("{error:#}"), "a source folder could not be opened for the plugin");
                }
            }
        }
        let wasi = wasi.build();
        Self {
            wasi,
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new()
                .memory_size(MAX_MEMORY_BYTES)
                .build(),
            plugin_id,
            permissions,
            server_host,
            client,
            bit_depths: HashMap::new(),
            bpms: HashMap::new(),
            decryptions: HashMap::new(),
            connections: HashMap::new(),
            next_connection: 0,
            background: Background::default(),
            opener: None,
            bridge: None,
        }
    }

    pub(crate) fn allow_sign_in(&mut self, opener: Option<Opener>) {
        self.opener = opener;
    }

    pub(crate) fn bridge_to(&mut self, bridge: std::sync::Arc<dyn crate::Bridge>) {
        self.bridge = Some(bridge);
    }

    fn bridge_for(
        &self,
        permitted: bool,
        refusal: &'static str,
        missing: &'static str,
    ) -> Result<std::sync::Arc<dyn crate::Bridge>, String> {
        if !permitted {
            tracing::warn!(plugin = %self.plugin_id, "{refusal}");
            return Err(refusal.into());
        }
        self.bridge.clone().ok_or_else(|| missing.into())
    }

    /// The bridge, if the manifest lets this plugin read the library.
    fn library(&self) -> Result<std::sync::Arc<dyn crate::Bridge>, String> {
        self.bridge_for(
            self.permissions.reads_library(),
            "the plugin's manifest does not ask to read the library",
            "the library cannot be read from here",
        )
    }

    /// The bridge, if the manifest lets this plugin read audio.
    fn audio(&self) -> Result<std::sync::Arc<dyn crate::Bridge>, String> {
        self.bridge_for(
            self.permissions.reads_audio(),
            "the plugin's manifest does not ask to read audio",
            "audio cannot be read from here",
        )
    }

    /// The bridge, if the manifest lets this plugin keep a store.
    fn storage(&self) -> Result<std::sync::Arc<dyn crate::Bridge>, String> {
        self.bridge_for(
            self.permissions.keeps_storage(),
            "the plugin's manifest does not ask to keep a store",
            "a store cannot be kept from here",
        )
    }

    /// The bridge, if the manifest lets this plugin control playback.
    fn playback(&self) -> Result<&std::sync::Arc<dyn crate::Bridge>, String> {
        if !self.permissions.controls_playback() {
            tracing::warn!(plugin = %self.plugin_id, "the plugin's manifest does not ask to control playback");
            return Err("the plugin's manifest does not ask to control playback".into());
        }
        self.bridge
            .as_ref()
            .ok_or_else(|| "playback cannot be controlled from here".into())
    }

    fn reaches(&self, host: &str) -> bool {
        allowed(&self.permissions, self.server_host.as_deref(), host)
    }
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// Redirects are held to the same allowlist, so an allowed server cannot
/// bounce a plugin elsewhere.
fn client_for(
    permissions: &Arc<Permissions>,
    server_host: Option<String>,
) -> Option<reqwest::Client> {
    let permissions = Arc::clone(permissions);
    let gate = Gate {
        server_host: server_host.clone(),
    };
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        let allowed = attempt
            .url()
            .host_str()
            .is_some_and(|host| allowed(&permissions, server_host.as_deref(), host));
        if !allowed {
            attempt.error("redirected to a host the plugin's manifest does not allow")
        } else if attempt.previous().len() >= 10 {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    });
    // Not `utils::http::builder`, whose resolver this one stands in for.
    utils::http::internet_builder()
        .dns_resolver(Arc::new(gate))
        .redirect(policy)
        .build()
        .inspect_err(|error| tracing::warn!(%error, "a plugin's HTTP client failed to build"))
        .ok()
}

pub(crate) fn normalize_host(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

/// Whether `permissions` lets a plugin reach `host`; a literal local address
/// only when it is the configured server.
fn allowed(permissions: &Permissions, server_host: Option<&str>, host: &str) -> bool {
    permissions.allows(host, server_host) && !local_literal(host, server_host)
}

/// A host written as an address skips the lookup [`Gate`] filters, so it is
/// held to the same rule here: on this machine or its network, only the
/// configured server.
fn local_literal(host: &str, server_host: Option<&str>) -> bool {
    let normal = normalize_host(host);
    normal.parse::<std::net::IpAddr>().is_ok_and(local)
        && server_host.map(normalize_host).as_deref() != Some(normal.as_str())
}

/// Allowed names are checked before the lookup; this checks where they lead.
/// Only the configured server may be on this machine or its network, so a name
/// a plugin may reach cannot be pointed at the router or a local service.
struct Gate {
    server_host: Option<String>,
}

impl reqwest::dns::Resolve for Gate {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        let local_allowed = self.server_host.as_deref() == Some(host.as_str());
        Box::pin(async move {
            let addrs = lookup(&host, 0, local_allowed).await?;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Where `host` leads, without this machine and its network unless it is the
/// configured server.
async fn lookup(
    host: &str,
    port: u16,
    local_allowed: bool,
) -> Result<Vec<std::net::SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    if utils::http::offline() && !utils::http::local_host(host) {
        return Err(gate_error("offline mode keeps requests off the internet"));
    }
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await?
        .filter(|addr| local_allowed || !local(addr.ip()))
        .collect();
    if addrs.is_empty() {
        return Err(gate_error(
            "the host leads only to this machine or its network",
        ));
    }
    Ok(addrs)
}

fn local(ip: std::net::IpAddr) -> bool {
    ip.is_unspecified() || utils::http::local_ip(ip)
}

fn gate_error(message: &str) -> Box<dyn std::error::Error + Send + Sync> {
    message.into()
}

fn host_of(url: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .ok()?
        .host_str()
        .map(normalize_host)
}

impl State {
    /// `request` as the host sends it, with its host, or why it may not go out.
    fn prepare(
        &self,
        request: http::Request,
    ) -> Result<(reqwest::RequestBuilder, String), http::HttpError> {
        let url = reqwest::Url::parse(&request.url)
            .map_err(|error| http::HttpError::Other(format!("invalid URL: {error}")))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(http::HttpError::Denied(format!(
                "the {} scheme is not allowed",
                url.scheme()
            )));
        }
        let host = url.host_str().unwrap_or_default().to_string();
        if !self.reaches(&host) {
            tracing::warn!(plugin = %self.plugin_id, %host, "plugin request to an undeclared host refused");
            return Err(http::HttpError::Denied(format!(
                "the plugin's manifest does not allow {host}"
            )));
        }
        let method = reqwest::Method::from_bytes(request.method.as_bytes())
            .map_err(|_| http::HttpError::Other(format!("invalid method {}", request.method)))?;
        let timeout = request
            .timeout_ms
            .map_or(DEFAULT_TIMEOUT, |ms| Duration::from_millis(ms.into()));

        let client = self
            .client
            .as_ref()
            .ok_or_else(|| http::HttpError::Other("the plugin has no HTTP client".into()))?;
        let mut builder = client.request(method, url).timeout(timeout);
        for (name, value) in request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        Ok((builder, host))
    }
}

/// Sends `builder` and reads the whole answer.
async fn fetch(
    builder: reqwest::RequestBuilder,
    plugin_id: Arc<str>,
    host: String,
    max_body: usize,
) -> HttpAnswer {
    let mut response = builder.send().await.map_err(|error| {
            tracing::debug!(plugin = %plugin_id, %host, error = %format!("{error:#}"), "plugin request failed");
            request_error(error)
        })?;

    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((name.as_str().to_string(), value.to_str().ok()?.to_string()))
        })
        .collect();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if body.len() + chunk.len() > max_body {
            return Err(http::HttpError::Other(
                "the response body is too large".to_string(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(http::Response {
        status,
        headers,
        body,
    })
}

impl http::Host for State {
    async fn send(&mut self, request: http::Request) -> HttpAnswer {
        let (builder, host) = self.prepare(request)?;
        let task = tokio::spawn(fetch(
            builder,
            Arc::clone(&self.plugin_id),
            host,
            MAX_BODY_BYTES,
        ));
        AbortOnDrop(task).await
    }

    async fn start(&mut self, request: http::Request) -> Result<u64, http::HttpError> {
        let timeout = timeout_of(request.timeout_ms).min(MAX_BACKGROUND_TIMEOUT);
        if self.background.tasks.len() >= MAX_BACKGROUND {
            return Err(http::HttpError::Other(format!(
                "at most {MAX_BACKGROUND} background requests at a time"
            )));
        }
        let (builder, host) = self.prepare(request)?;
        // Builder timeouts override: the later one set wins.
        let builder = builder.timeout(timeout);

        let id = self.background.next;
        self.background.next += 1;
        let plugin_id = Arc::clone(&self.plugin_id);
        let task = tokio::spawn(fetch(builder, plugin_id, host, MAX_BACKGROUND_BODY_BYTES));
        self.background.tasks.insert(id, task);
        Ok(id)
    }

    async fn collect(&mut self, id: u64) -> Option<HttpAnswer> {
        let Some(task) = self.background.tasks.get(&id) else {
            return Some(Err(http::HttpError::Other(format!(
                "no background request {id}"
            ))));
        };
        if !task.is_finished() {
            return None;
        }

        let task = self.background.tasks.remove(&id)?;
        let answer = task.await.unwrap_or_else(|error| {
            Err(http::HttpError::Other(format!(
                "the request stopped: {error}"
            )))
        });
        Some(answer)
    }

    async fn discard(&mut self, id: u64) {
        if let Some(task) = self.background.tasks.remove(&id) {
            task.abort();
        }
    }
}

/// A request run on a runtime worker instead of the wasm fiber: Android's TLS verifier calls into
/// the JVM, and ART kills the process for a JNI call made off a thread's own stack.
struct AbortOnDrop(tokio::task::JoinHandle<HttpAnswer>);

impl std::future::Future for AbortOnDrop {
    type Output = HttpAnswer;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<HttpAnswer> {
        std::pin::Pin::new(&mut self.0).poll(cx).map(|joined| {
            joined.unwrap_or_else(|error| {
                Err(http::HttpError::Other(format!(
                    "the request stopped: {error}"
                )))
            })
        })
    }
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Requests a plugin started and has not collected; dropped with its
/// instance, which stops those still running.
#[derive(Default)]
struct Background {
    tasks: HashMap<u64, tokio::task::JoinHandle<HttpAnswer>>,
    next: u64,
}

impl Drop for Background {
    fn drop(&mut self) {
        for task in self.tasks.values() {
            task.abort();
        }
    }
}

fn request_error(error: reqwest::Error) -> http::HttpError {
    if error.is_timeout() {
        http::HttpError::Timeout
    } else if error.is_connect() {
        http::HttpError::Connect(error.without_url().to_string())
    } else {
        http::HttpError::Other(error.without_url().to_string())
    }
}

impl log::Host for State {
    async fn log(&mut self, level: log::Level, message: String) {
        let plugin = &*self.plugin_id;
        match level {
            log::Level::Trace => tracing::trace!(target: "kopuz_plugin", %plugin, "{message}"),
            log::Level::Debug => tracing::debug!(target: "kopuz_plugin", %plugin, "{message}"),
            log::Level::Info => tracing::info!(target: "kopuz_plugin", %plugin, "{message}"),
            log::Level::Warn => tracing::warn!(target: "kopuz_plugin", %plugin, "{message}"),
            log::Level::Error => tracing::error!(target: "kopuz_plugin", %plugin, "{message}"),
        }
    }
}

/// More than any one library holds, so a plugin cannot grow the host's memory without bound.
pub(crate) const MAX_BIT_DEPTHS: usize = 1_000_000;
pub(crate) const MAX_BPMS: usize = 1_000_000;

impl details::Host for State {
    async fn bit_depth(&mut self, item_id: String, bits: u8) {
        if bits > 0 && self.bit_depths.len() < MAX_BIT_DEPTHS {
            self.bit_depths.insert(item_id, bits);
        }
    }

    async fn bpm(&mut self, item_id: String, bpm: f32) {
        if bpm.is_finite() && bpm > 0.0 && self.bpms.len() < MAX_BPMS {
            self.bpms.insert(item_id, bpm);
        }
    }
}

pub(crate) const MAX_DECRYPTIONS: usize = 256;
const MAX_DECRYPTION_URL_BYTES: usize = 8192;

impl decryption::Host for State {
    async fn aes_ctr(&mut self, url: String, key: Vec<u8>, iv: Vec<u8>, skip: u32) {
        let (Ok(key), Ok(iv)) = (key.try_into(), iv.try_into()) else {
            tracing::warn!(plugin = %self.plugin_id, "plugin stream key ignored: a key and an IV are 16 bytes each");
            return;
        };
        if url.len() > MAX_DECRYPTION_URL_BYTES || self.decryptions.len() >= MAX_DECRYPTIONS {
            return;
        }
        self.decryptions.insert(url, Decryption { key, iv, skip });
    }
}

impl tcp::Host for State {
    async fn connect(
        &mut self,
        host: String,
        port: u16,
        timeout_ms: Option<u32>,
    ) -> Result<u32, tcp::TcpError> {
        let host = normalize_host(&host);
        if !self.reaches(&host) {
            tracing::warn!(plugin = %self.plugin_id, %host, "plugin connection to an undeclared host refused");
            return Err(tcp::TcpError::Denied(format!(
                "the plugin's manifest does not allow {host}"
            )));
        }
        if self.connections.len() >= MAX_CONNECTIONS {
            return Err(tcp::TcpError::Other(
                "the plugin has too many connections open".into(),
            ));
        }
        let local_allowed = self.server_host.as_deref() == Some(host.as_str());
        let addrs = lookup(&host, port, local_allowed)
            .await
            .map_err(|error| tcp::TcpError::Connect(error.to_string()))?;
        let limit = timeout_of(timeout_ms);
        let attempt = async {
            let mut last = None;
            for addr in addrs {
                match tokio::net::TcpStream::connect(addr).await {
                    Ok(stream) => return Ok(stream),
                    Err(error) => last = Some(error),
                }
            }
            Err(last.map_or_else(|| "the host has no address".to_string(), |e| e.to_string()))
        };
        let stream = tokio::time::timeout(limit, attempt)
            .await
            .map_err(|_| tcp::TcpError::Timeout)?
            .map_err(tcp::TcpError::Connect)?;
        // Protocols over this are small request and answer frames.
        let _ = stream.set_nodelay(true);
        self.next_connection = self.next_connection.wrapping_add(1);
        let id = self.next_connection;
        self.connections.insert(id, stream);
        Ok(id)
    }

    async fn write(&mut self, connection: u32, bytes: Vec<u8>) -> Result<(), tcp::TcpError> {
        use tokio::io::AsyncWriteExt as _;
        let stream = self.connection(connection)?;
        tokio::time::timeout(DEFAULT_TIMEOUT, stream.write_all(&bytes))
            .await
            .map_err(|_| tcp::TcpError::Timeout)?
            .map_err(io_error)
    }

    async fn read(
        &mut self,
        connection: u32,
        max: u32,
        timeout_ms: Option<u32>,
    ) -> Result<Vec<u8>, tcp::TcpError> {
        use tokio::io::AsyncReadExt as _;
        let stream = self.connection(connection)?;
        let mut bytes = vec![0; (max as usize).clamp(1, MAX_READ_BYTES)];
        let read = tokio::time::timeout(timeout_of(timeout_ms), stream.read(&mut bytes))
            .await
            .map_err(|_| tcp::TcpError::Timeout)?
            .map_err(io_error)?;
        if read == 0 {
            return Err(tcp::TcpError::Closed);
        }
        bytes.truncate(read);
        Ok(bytes)
    }

    async fn close(&mut self, connection: u32) {
        self.connections.remove(&connection);
    }
}

impl State {
    fn connection(&mut self, id: u32) -> Result<&mut tokio::net::TcpStream, tcp::TcpError> {
        self.connections
            .get_mut(&id)
            .ok_or_else(|| tcp::TcpError::Other("no such connection".into()))
    }
}

fn timeout_of(timeout_ms: Option<u32>) -> Duration {
    timeout_ms.map_or(DEFAULT_TIMEOUT, |ms| Duration::from_millis(ms.into()))
}

fn io_error(error: std::io::Error) -> tcp::TcpError {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    match error.kind() {
        BrokenPipe | ConnectionAborted | ConnectionReset | UnexpectedEof => tcp::TcpError::Closed,
        _ => tcp::TcpError::Other(error.to_string()),
    }
}

impl browser::Host for State {
    async fn sign_in(
        &mut self,
        authorize_url: String,
        port: u16,
        path: String,
    ) -> Result<String, browser::SignInError> {
        use browser::SignInError;
        let Some(open) = self.opener.clone() else {
            return Err(SignInError::Unavailable(
                "a browser sign-in runs only while signing in".into(),
            ));
        };
        let url = reqwest::Url::parse(&authorize_url)
            .map_err(|error| SignInError::Other(format!("invalid URL: {error}")))?;
        let host = url.host_str().unwrap_or_default();
        if url.scheme() != "https" || !self.reaches(host) {
            tracing::warn!(plugin = %self.plugin_id, %host, "plugin sign-in on an undeclared host refused");
            return Err(SignInError::Denied(format!(
                "the plugin's manifest does not allow {host}"
            )));
        }
        if port < 1024 || !path.starts_with('/') {
            return Err(SignInError::Other(
                "the redirect needs an unprivileged port and a path".into(),
            ));
        }
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|error| {
                SignInError::Unavailable(format!("port {port} is not free: {error}"))
            })?;
        open(url.as_str()).map_err(SignInError::Unavailable)?;
        tokio::time::timeout(SIGN_IN_LIMIT, redirected(&listener, &path))
            .await
            .map_err(|_| SignInError::Timeout)?
            .map_err(|error| SignInError::Other(error.to_string()))
    }
}

/// The path and query of the first request for `path`. A browser also asks
/// for a favicon, which is not the redirect.
async fn redirected(listener: &tokio::net::TcpListener, path: &str) -> std::io::Result<String> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    const DONE: &str = "<!doctype html><meta charset=\"utf-8\"><title>Kopuz</title>\
        <body style=\"font-family:sans-serif;text-align:center;padding-top:4rem\">\
        <h2>Signed in.</h2><p>You can close this tab and return to Kopuz.</p></body>";
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut request = Vec::new();
        let mut chunk = [0; 2048];
        let head = async {
            while !request.windows(4).any(|window| window == b"\r\n\r\n") && request.len() < 16384 {
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => request.extend_from_slice(&chunk[..read]),
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(5), head).await;
        let request = String::from_utf8_lossy(&request);
        let target = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or_default();
        let asked = target.split_once('?').map_or(target, |(asked, _)| asked);
        let answer = if asked == path {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DONE}",
                DONE.len()
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        };
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.shutdown().await;
        if asked == path {
            return Ok(target.to_string());
        }
    }
}

impl crate::bindings::kopuz::plugin::types::Host for State {}

impl crate::integration_bindings::kopuz::plugin::library::Host for State {
    async fn search(
        &mut self,
        query: String,
        limit: u32,
    ) -> Result<Vec<crate::wit::library::Track>, String> {
        self.library()?
            .search(query, limit.min(crate::MAX_PAGE))
            .await
    }

    async fn tracks(
        &mut self,
        keys: Vec<String>,
    ) -> Result<Vec<crate::wit::library::Track>, String> {
        if keys.len() > crate::MAX_PAGE as usize {
            return Err(format!("at most {} keys a call", crate::MAX_PAGE));
        }
        self.library()?.tracks(keys).await
    }

    async fn album_tracks(
        &mut self,
        album_id: String,
    ) -> Result<Vec<crate::wit::library::Track>, String> {
        self.library()?.album_tracks(album_id).await
    }

    async fn artist_tracks(
        &mut self,
        artist_key: String,
    ) -> Result<Vec<crate::wit::library::Track>, String> {
        self.library()?.artist_tracks(artist_key).await
    }

    async fn tracks_page(
        &mut self,
        offset: u32,
        limit: u32,
    ) -> Result<crate::wit::library::TrackPage, String> {
        self.library()?
            .tracks_page(offset, limit.min(crate::MAX_PAGE))
            .await
    }

    async fn playlists(&mut self) -> Result<Vec<crate::wit::library::Playlist>, String> {
        self.library()?.playlists().await
    }

    async fn favorites(&mut self) -> Result<Vec<String>, String> {
        self.library()?.favorites().await
    }

    async fn tempos(&mut self, keys: Vec<String>) -> Result<Vec<Option<f32>>, String> {
        if keys.len() > crate::MAX_PAGE as usize {
            return Err(format!("at most {} keys a call", crate::MAX_PAGE));
        }
        self.library()?.tempos(keys).await
    }
}

// The plan types are records only; there is nothing to call.
impl crate::integration_bindings::kopuz::plugin::transitions::Host for State {}

impl crate::integration_bindings::kopuz::plugin::audio::Host for State {
    async fn excerpt(
        &mut self,
        key: String,
        end: crate::wit::audio::End,
        seconds: f32,
    ) -> Result<crate::wit::audio::Clip, String> {
        let bridge = self.audio()?;
        // A NaN passes any clamp.
        if !seconds.is_finite() || seconds <= 0.0 {
            return Err("an excerpt has to last a positive number of seconds".into());
        }
        bridge
            .excerpt(key, end, seconds.min(crate::MAX_EXCERPT_SECONDS))
            .await
    }
}

impl crate::integration_bindings::kopuz::plugin::storage::Host for State {
    async fn get(&mut self, key: String) -> Result<Option<Vec<u8>>, String> {
        self.storage()?
            .store_get(self.plugin_id.to_string(), key)
            .await
    }

    async fn put(&mut self, key: String, value: Vec<u8>) -> Result<(), String> {
        self.storage()?
            .store_put(self.plugin_id.to_string(), key, value)
            .await
    }

    async fn remove(&mut self, key: String) -> Result<(), String> {
        self.storage()?
            .store_remove(self.plugin_id.to_string(), key)
            .await
    }

    async fn trim(&mut self, keep: u32) -> Result<(), String> {
        self.storage()?
            .store_trim(self.plugin_id.to_string(), keep)
            .await
    }
}

impl crate::integration_bindings::kopuz::plugin::playback::Host for State {
    async fn control(&mut self, command: crate::wit::playback::Command) -> Result<(), String> {
        let bridge = std::sync::Arc::clone(self.playback()?);
        // A volume that is not a number passes any clamp and would be stored as the volume.
        if let crate::wit::playback::Command::Volume(volume) = command
            && !volume.is_finite()
        {
            return Err("a volume has to be a number".into());
        }
        bridge.control(command).await
    }

    async fn queue(
        &mut self,
        keys: Vec<String>,
        mode: crate::wit::playback::QueueMode,
    ) -> Result<(), String> {
        let bridge = std::sync::Arc::clone(self.playback()?);
        bridge.queue(keys, mode).await
    }
}

#[cfg(test)]
mod tests;
