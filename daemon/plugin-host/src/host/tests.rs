use super::*;

async fn resolves(gate: &Gate, host: &str) -> bool {
    use reqwest::dns::Resolve as _;
    gate.resolve(host.parse().expect("a host name"))
        .await
        .is_ok()
}

#[tokio::test]
async fn only_the_server_may_lead_to_this_machine_or_its_network() {
    let elsewhere = Gate {
        server_host: Some("music.example".into()),
    };
    assert!(!resolves(&elsewhere, "localhost").await);
    let server = Gate {
        server_host: Some("localhost".into()),
    };
    assert!(resolves(&server, "localhost").await);
    assert!(resolves(&server, "LOCALHOST.").await);
}

#[test]
fn a_local_address_written_into_a_url_is_only_the_servers() {
    assert!(local_literal("192.168.1.20", None));
    assert!(local_literal("127.0.0.1", Some("music.example")));
    assert!(local_literal("[::1]", None));
    assert!(local_literal("0.0.0.0", None));
    assert!(!local_literal("192.168.1.20", Some("192.168.1.20")));
    assert!(!local_literal("93.184.216.34", None));
    assert!(!local_literal("music.example", None));
}

fn state(network: &[&str], server_url: &str) -> State {
    let permissions = Permissions {
        network: network.iter().map(|host| host.to_string()).collect(),
        ..Permissions::default()
    };
    State::new("test".into(), Arc::new(permissions), server_url, &[])
}

#[tokio::test]
async fn a_connection_is_held_to_the_manifests_hosts() {
    use tcp::Host as _;
    let mut state = state(&["ap.example"], "");
    for host in ["evil.example", "127.0.0.1", "localhost", "[::1]"] {
        assert!(
            matches!(
                state.connect(host.into(), 4070, None).await,
                Err(tcp::TcpError::Denied(_))
            ),
            "{host} is not on the plugin's hosts"
        );
    }
    // Allowed by name, but a name may not lead to this machine.
    let mut local = state_named_localhost();
    assert!(matches!(
        local.connect("localhost".into(), 4070, None).await,
        Err(tcp::TcpError::Connect(_))
    ));
}

fn state_named_localhost() -> State {
    state(&["localhost"], "")
}

#[tokio::test]
async fn a_connection_to_the_server_writes_and_reads() {
    use tcp::Host as _;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut asked = [0; 4];
        stream.read_exact(&mut asked).await.expect("read");
        stream.write_all(&asked).await.expect("write");
    });
    let mut state = state(&["$server"], &format!("http://127.0.0.1:{port}"));
    let id = state
        .connect("127.0.0.1".into(), port, Some(5000))
        .await
        .expect("the server is the one local address allowed");
    state.write(id, b"ping".to_vec()).await.expect("write");
    assert_eq!(state.read(id, 16, Some(5000)).await.expect("read"), b"ping");
    assert!(matches!(
        state.read(id, 16, Some(5000)).await,
        Err(tcp::TcpError::Closed)
    ));
    state.close(id).await;
    assert!(matches!(
        state.read(id, 16, None).await,
        Err(tcp::TcpError::Other(_))
    ));
}

#[tokio::test]
async fn a_browser_sign_in_runs_only_for_login_and_on_the_manifests_hosts() {
    use browser::Host as _;
    let mut state = state(&["accounts.example"], "");
    let url = "https://accounts.example/authorize?state=1";
    assert!(matches!(
        state.sign_in(url.into(), 18898, "/login".into()).await,
        Err(browser::SignInError::Unavailable(_))
    ));

    // Stands in for the browser: asks for a favicon, then follows the redirect.
    state.allow_sign_in(Some(Arc::new(|opened| {
        assert_eq!(opened, "https://accounts.example/authorize?state=1");
        tokio::spawn(async {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            for target in ["/favicon.ico", "/login?code=abc&state=1"] {
                let mut stream = tokio::net::TcpStream::connect("127.0.0.1:18898")
                    .await
                    .expect("connect");
                let request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
                stream.write_all(request.as_bytes()).await.expect("write");
                let mut answer = Vec::new();
                let _ = stream.read_to_end(&mut answer).await;
            }
        });
        Ok(())
    })));
    assert!(matches!(
        state
            .sign_in(
                "https://elsewhere.example/authorize".into(),
                18898,
                "/login".into()
            )
            .await,
        Err(browser::SignInError::Denied(_))
    ));
    assert_eq!(
        state.sign_in(url.into(), 18898, "/login".into()).await.ok(),
        Some("/login?code=abc&state=1".to_string())
    );
}

/// A server on this machine that answers its one request with 204 once
/// `release` fires.
async fn held_server() -> (u16, tokio::sync::oneshot::Sender<()>) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (release, held) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).await;
        let _ = held.await;
        let answer = b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";
        stream.write_all(answer).await.expect("write");
    });
    (port, release)
}

fn get(url: String) -> http::Request {
    http::Request {
        method: "GET".into(),
        url,
        headers: Vec::new(),
        body: None,
        timeout_ms: Some(5000),
    }
}

#[tokio::test]
async fn a_background_request_is_collected_once_it_is_answered() {
    use http::Host as _;
    let (port, release) = held_server().await;
    let url = format!("http://127.0.0.1:{port}/slow");
    let mut state = state(&["$server"], &url);

    let id = state
        .start(get(url))
        .await
        .expect("the server may be reached");
    assert!(state.collect(id).await.is_none(), "still running");

    release.send(()).expect("the server waits");
    let answer = loop {
        if let Some(answer) = state.collect(id).await {
            break answer;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(answer.expect("answered").status, 204);
    assert!(matches!(
        state.collect(id).await,
        Some(Err(http::HttpError::Other(_)))
    ));
}

#[tokio::test]
async fn a_background_request_is_held_to_the_manifest_and_a_limit() {
    use http::Host as _;
    let mut state = state(&["$server"], "http://127.0.0.1:9");
    assert!(matches!(
        state.start(get("https://evil.example/".into())).await,
        Err(http::HttpError::Denied(_))
    ));

    let mut held = Vec::new();
    for _ in 0..MAX_BACKGROUND {
        let (port, release) = held_server().await;
        let url = format!("http://127.0.0.1:{port}/");
        state.start(get(url)).await.expect("under the limit");
        held.push(release);
    }
    assert!(matches!(
        state.start(get("http://127.0.0.1:9/".into())).await,
        Err(http::HttpError::Other(_))
    ));
}

#[tokio::test]
async fn a_background_answer_past_its_cap_is_refused() {
    use http::Host as _;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).await;
        let length = MAX_BACKGROUND_BODY_BYTES + 1;
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(&vec![0; length]).await;
    });
    let url = format!("http://127.0.0.1:{port}/big");
    let mut state = state(&["$server"], &url);

    let id = state
        .start(get(url))
        .await
        .expect("the server may be reached");
    let answer = loop {
        if let Some(answer) = state.collect(id).await {
            break answer;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(
        matches!(answer, Err(http::HttpError::Other(_))),
        "{:?}",
        answer.map(|r| r.status)
    );
}

#[tokio::test]
async fn a_discarded_request_gives_its_place_back() {
    use http::Host as _;
    let mut state = state(&["$server"], "http://127.0.0.1:9");
    let mut held = Vec::new();
    let mut ids = Vec::new();
    for _ in 0..MAX_BACKGROUND {
        let (port, release) = held_server().await;
        ids.push(
            state
                .start(get(format!("http://127.0.0.1:{port}/")))
                .await
                .expect("under the limit"),
        );
        held.push(release);
    }

    state.discard(ids[0]).await;
    let (port, release) = held_server().await;
    held.push(release);
    assert!(
        state
            .start(get(format!("http://127.0.0.1:{port}/")))
            .await
            .is_ok()
    );
    assert!(matches!(
        state.collect(ids[0]).await,
        Some(Err(http::HttpError::Other(_)))
    ));
}

#[tokio::test]
async fn a_stream_key_of_the_wrong_length_is_ignored() {
    use decryption::Host as _;
    let mut state = state(&[], "");
    state
        .aes_ctr(
            "https://cdn.example/a".into(),
            vec![1; 16],
            vec![2; 16],
            167,
        )
        .await;
    state
        .aes_ctr("https://cdn.example/b".into(), vec![1; 8], vec![2; 16], 0)
        .await;
    assert_eq!(
        state.decryptions.get("https://cdn.example/a"),
        Some(&Decryption {
            key: [1; 16],
            iv: [2; 16],
            skip: 167
        })
    );
    assert!(!state.decryptions.contains_key("https://cdn.example/b"));
}

#[test]
fn the_server_host_is_read_from_its_url() {
    assert_eq!(
        host_of("https://Music.Home.test:4533/navidrome").as_deref(),
        Some("music.home.test")
    );
    assert_eq!(host_of("not a url"), None);
}
