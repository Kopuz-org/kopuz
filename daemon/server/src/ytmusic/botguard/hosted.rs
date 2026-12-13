//! A content pot minter for hosts without V8, such as Android: BotGuard runs in
//! a browser the host provides, and this side speaks YouTube's attestation API.
//!
//! BotGuard fingerprints the page it runs in, so the host's engine has to be a
//! real browser (a WebView), not a bare JS sandbox: that is what the desktop
//! minter's jsdom shim stands in for.

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use serde_json::Value;
use tokio::sync::mpsc;

use super::MintRequest;

const CREATE_URL: &str = "https://www.youtube.com/api/jnn/v1/Create";
const GENERATE_IT_URL: &str = "https://www.youtube.com/api/jnn/v1/GenerateIT";
const GOOG_API_KEY: &str = "AIzaSyDyT5W0Jh49F30Pqqtyfdf7pDLFKLJoAnw";
const REQUEST_KEY: &str = "O43z0dpjhgX20SCx4KAo";
const CONTENT_TYPE: &str = "application/json+protobuf";
const X_USER_AGENT: &str = "grpc-web-javascript/0.1";

/// bgutils' BotGuard client and minter, defined on the page before each negotiation.
const GLUE: &str = include_str!("hosted.js");

/// A browser that runs BotGuard.
pub trait BotguardHost: Send + 'static {
    /// Runs `body` as the body of an async function and answers the string it returns.
    fn eval(&mut self, body: &str) -> Result<String, String>;

    /// The browser's user agent, which the attestation requests must match.
    fn user_agent(&mut self) -> Result<String, String>;

    /// Throws the page away, so the next [`BotguardHost::eval`] starts on a fresh one.
    fn reset(&mut self);
}

/// Serves content pots from `host`; false when a minter is already registered.
pub fn start(host: Box<dyn BotguardHost>) -> bool {
    let (tx, rx) = mpsc::unbounded_channel();
    if super::set_minter(tx).is_err() {
        return false;
    }
    if let Err(error) = std::thread::Builder::new()
        .name("botguard-host".into())
        .spawn(move || run(host, rx))
    {
        tracing::error!(%error, "failed to spawn the hosted BotGuard thread");
    }
    true
}

struct Minter {
    host: Box<dyn BotguardHost>,
    http: Option<reqwest::Client>,
    refresh_at: Option<Instant>,
}

fn run(host: Box<dyn BotguardHost>, mut rx: mpsc::UnboundedReceiver<MintRequest>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "hosted BotGuard: runtime build failed");
            return;
        }
    };
    let mut minter = Minter {
        host,
        http: None,
        refresh_at: None,
    };
    // The host's eval blocks, which is fine: this runtime serves nothing else.
    runtime.block_on(async move {
        while let Some(request) = rx.recv().await {
            // Its caller timed out while an earlier request held the page; spare the browser.
            if request.reply.is_closed() {
                continue;
            }
            let result = minter.mint(&request.video_id, request.fresh).await;
            if result.is_err() {
                minter.refresh_at = None;
            }
            let _ = request.reply.send(result);
        }
    });
}

impl Minter {
    async fn mint(&mut self, video_id: &str, fresh: bool) -> Result<String, String> {
        let stale = self.refresh_at.is_none_or(|at| Instant::now() >= at);
        if fresh || stale {
            self.negotiate().await?;
        }
        let pot = self
            .host
            .eval(&format!("return await kopuzMint({});", js_string(video_id)))
            .map_err(|error| format!("mint: {error}"))?;
        validate(&pot)?;
        Ok(pot)
    }

    /// Runs BotGuard's challenge and trades its answer for an integrity token.
    async fn negotiate(&mut self) -> Result<(), String> {
        self.refresh_at = None;
        self.host.reset();
        let http = self.http().await?;
        let challenge = attest(&http, CREATE_URL, &[REQUEST_KEY]).await?;
        let challenge = parse_challenge(&challenge)?;
        let interpreter = match challenge.interpreter {
            Interpreter::Script(script) => script,
            Interpreter::Url(url) => fetch_interpreter(&http, &url).await?,
        };
        self.host
            .eval(&format!("{GLUE}\nreturn 'ok';"))
            .map_err(|error| format!("glue: {error}"))?;
        let answer = self
            .host
            .eval(&format!(
                "return await kopuzRunBotguard({}, {}, {});",
                js_string(&interpreter),
                js_string(&challenge.program),
                js_string(&challenge.global_name),
            ))
            .map_err(|error| format!("BotGuard: {error}"))?;
        let token = attest(&http, GENERATE_IT_URL, &[REQUEST_KEY, &answer]).await?;
        let (token, lifetime) = parse_integrity_token(&token)?;
        self.host
            .eval(&format!(
                "await kopuzNewMinter({}); return 'ok';",
                js_string(&token)
            ))
            .map_err(|error| format!("minter: {error}"))?;
        self.refresh_at = Some(Instant::now() + lifetime.mul_f32(0.8));
        tracing::info!(
            lifetime_secs = lifetime.as_secs(),
            "hosted BotGuard: integrity token negotiated"
        );
        Ok(())
    }

    async fn http(&mut self) -> Result<reqwest::Client, String> {
        if let Some(http) = &self.http {
            return Ok(http.clone());
        }
        let http = utils::http::builder()
            .user_agent(self.host.user_agent()?)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| format!("http client: {error}"))?;
        self.http = Some(http.clone());
        Ok(http)
    }
}

async fn attest(http: &reqwest::Client, url: &str, body: &[&str]) -> Result<Value, String> {
    http.post(url)
        .header(reqwest::header::CONTENT_TYPE, CONTENT_TYPE)
        .header("x-goog-api-key", GOOG_API_KEY)
        .header("x-user-agent", X_USER_AGENT)
        .json(body)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("{url}: {error}"))?
        .json()
        .await
        .map_err(|error| format!("{url}: {error}"))
}

async fn fetch_interpreter(http: &reqwest::Client, url: &str) -> Result<String, String> {
    let url = if url.starts_with("//") {
        format!("https:{url}")
    } else {
        url.to_string()
    };
    let parsed = reqwest::Url::parse(&url).map_err(|error| format!("interpreter url: {error}"))?;
    if parsed.scheme() != "https" {
        return Err(format!("interpreter over {}, not https", parsed.scheme()));
    }
    let domain = parsed.domain().unwrap_or_default();
    let domain = domain.strip_prefix("www.").unwrap_or(domain);
    if !matches!(domain, "google.com" | "youtube.com") {
        return Err(format!("interpreter from an unexpected domain: {domain}"));
    }
    http.get(parsed)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("interpreter: {error}"))?
        .text()
        .await
        .map_err(|error| format!("interpreter: {error}"))
}

#[derive(Debug, PartialEq, Eq)]
enum Interpreter {
    Script(String),
    Url(String),
}

#[derive(Debug)]
struct Challenge {
    interpreter: Interpreter,
    program: String,
    global_name: String,
}

/// `Create` answers the challenge either scrambled at `[1]` or plain at `[0]`.
fn parse_challenge(response: &Value) -> Result<Challenge, String> {
    let scrambled;
    let fields = match response.get(1).and_then(Value::as_str) {
        Some(text) => {
            scrambled = descramble(text)?;
            scrambled.as_array()
        }
        None => response.get(0).and_then(Value::as_array),
    }
    .ok_or("challenge in an unknown shape")?;
    if fields.len() < 6 {
        return Err("challenge too short".into());
    }
    let first_string = |value: &Value| {
        value.as_array().and_then(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .find(|item| !item.is_empty())
                .map(str::to_string)
        })
    };
    let interpreter = first_string(&fields[1])
        .map(Interpreter::Script)
        .or_else(|| first_string(&fields[2]).map(Interpreter::Url))
        .ok_or("challenge without an interpreter")?;
    let text = |index: usize, what: &str| {
        fields[index]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("challenge without a {what}"))
    };
    Ok(Challenge {
        interpreter,
        program: text(4, "program")?,
        global_name: text(5, "global name")?,
    })
}

fn descramble(text: &str) -> Result<Value, String> {
    let bytes: Vec<u8> = STANDARD
        .decode(text)
        .map_err(|error| format!("scrambled challenge: {error}"))?
        .into_iter()
        .map(|byte| byte.wrapping_add(97))
        .collect();
    serde_json::from_slice(&bytes).map_err(|error| format!("scrambled challenge: {error}"))
}

fn parse_integrity_token(response: &Value) -> Result<(String, Duration), String> {
    let token = response
        .get(0)
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or("no integrity token")?;
    let lifetime = response
        .get(1)
        .and_then(Value::as_u64)
        .ok_or("integrity token without a lifetime")?;
    Ok((token.to_string(), Duration::from_secs(lifetime)))
}

fn validate(pot: &str) -> Result<(), String> {
    match URL_SAFE.decode(pot) {
        Ok(bytes) if !bytes.is_empty() => Ok(()),
        Ok(_) => Err("empty pot".into()),
        Err(error) => Err(format!("pot is not base64: {error}")),
    }
}

/// A JS string literal; JSON's escaping is valid JS.
fn js_string(text: &str) -> String {
    Value::String(text.to_string()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_plain_challenge_names_its_inline_interpreter() {
        let response = json!([[
            "id",
            [null, "interp();"],
            [null, "//www.google.com/js/th/x.js"],
            "hash",
            "program",
            "vmName"
        ]]);
        let challenge = parse_challenge(&response).expect("parsed");
        assert_eq!(
            challenge.interpreter,
            Interpreter::Script("interp();".into())
        );
        assert_eq!(challenge.program, "program");
        assert_eq!(challenge.global_name, "vmName");
    }

    #[test]
    fn a_challenge_without_a_script_falls_back_to_its_url() {
        let response = json!([["id", [], ["", "//www.google.com/js/th/x.js"], "h", "p", "g"]]);
        let challenge = parse_challenge(&response).expect("parsed");
        assert_eq!(
            challenge.interpreter,
            Interpreter::Url("//www.google.com/js/th/x.js".into())
        );
    }

    #[test]
    fn a_scrambled_challenge_is_shifted_back_before_parsing() {
        let plain = json!(["id", ["interp();"], [], "h", "program", "vmName"]).to_string();
        let scrambled: Vec<u8> = plain.bytes().map(|byte| byte.wrapping_sub(97)).collect();
        let response = json!([null, STANDARD.encode(scrambled)]);
        let challenge = parse_challenge(&response).expect("parsed");
        assert_eq!(
            challenge.interpreter,
            Interpreter::Script("interp();".into())
        );
        assert_eq!(challenge.global_name, "vmName");
    }

    #[test]
    fn the_integrity_token_carries_its_lifetime() {
        let (token, lifetime) =
            parse_integrity_token(&json!(["tok", 43200, 1, "x"])).expect("parsed");
        assert_eq!(token, "tok");
        assert_eq!(lifetime, Duration::from_secs(43200));
        assert!(parse_integrity_token(&json!([null, 10])).is_err());
    }

    #[test]
    fn a_pot_must_be_websafe_base64() {
        assert!(validate("Mn-_AA==").is_ok());
        assert!(validate("").is_err());
        assert!(validate("not base64!").is_err());
    }

    #[tokio::test]
    async fn the_interpreter_comes_only_from_google_over_https() {
        let http = utils::http::builder().build().expect("client");
        let plain = fetch_interpreter(&http, "http://www.google.com/js/th/x.js").await;
        assert!(plain.is_err_and(|error| error.contains("not https")));
        let elsewhere = fetch_interpreter(&http, "//example.com/x.js").await;
        assert!(elsewhere.is_err_and(|error| error.contains("unexpected domain")));
    }

    #[test]
    fn script_arguments_are_quoted_for_js() {
        assert_eq!(js_string("a\"b\\c\n"), r#""a\"b\\c\n""#);
    }
}
