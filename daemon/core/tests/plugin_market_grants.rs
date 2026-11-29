//! An install is held to what the person was shown: the hosts and the
//! grants beyond them. A listing that gained a grant since, with the same
//! hosts, is refused.

use daemon::PluginService;
use sha2::{Digest, Sha256};

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A `file://` index in `dir` listing the webhook example, asking to read
/// audio as well when `audio` is set.
fn marketplace(dir: &std::path::Path, audio: bool) -> String {
    let example = bundled_plugins::examples()
        .iter()
        .find(|example| example.manifest.contains("id = \"webhook\""))
        .expect("the webhook example is built with the examples feature");
    let wasm = example.wasm.expect("a component");
    let manifest = if audio {
        example.manifest.replace(
            "network = [\"$server\"]",
            "network = [\"$server\"]\naudio = \"read\"",
        )
    } else {
        example.manifest.to_string()
    };
    std::fs::create_dir_all(dir).unwrap();
    let manifest_path = dir.join("webhook.toml");
    let component_path = dir.join("webhook.wasm");
    std::fs::write(&manifest_path, &manifest).unwrap();
    std::fs::write(&component_path, wasm).unwrap();
    let index = serde_json::json!({
        "schema": 1,
        "plugins": [{
            "id": "webhook",
            "name": "Webhook",
            "version": "0.1.0",
            "api": "0.2",
            "author": "tests",
            "services": [],
            "network": ["$server"],
            "integration": true,
            "audio": if audio { "read" } else { "none" },
            "manifest": { "url": format!("file://{}", manifest_path.display()), "sha256": sha(manifest.as_bytes()) },
            "component": { "url": format!("file://{}", component_path.display()), "sha256": sha(wasm) },
        }],
    });
    let index_path = dir.join("index.json");
    std::fs::write(&index_path, index.to_string()).unwrap();
    format!("file://{}", index_path.display())
}

/// One test, because the plugin directory is per process.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_that_gained_a_grant_since_it_was_shown_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let plugins = dir.path().join("plugins");
    server::plugins::init(Some(plugins.clone()), Vec::new()).await;

    // Shown with its hosts only, the index now also asks to read audio.
    let market = PluginService::new(marketplace(&dir.path().join("audio"), true));
    let hosts_only = vec!["$server".to_string()];
    let refused = market
        .install("webhook", &hosts_only)
        .await
        .expect_err("a grant the person never saw");
    assert_eq!(refused.code, api::ErrorCode::InvalidInput);
    assert!(!plugins.join("webhook").exists());

    // The set the row showed installs.
    let shown = vec!["$server".to_string(), api::AUDIO_GRANT.to_string()];
    market
        .install("webhook", &shown)
        .await
        .expect("installed with what it showed");
    market.uninstall("webhook").await.expect("removed");
}
