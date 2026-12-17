use super::*;

fn manifest(id: &str, version: &str, services: &[&str]) -> String {
    let mut text =
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\napi = \"0.2\"\n");
    for service in services {
        text.push_str(&format!("[[service]]\nid = \"{service}\"\n"));
    }
    text
}

#[tokio::test]
async fn an_installed_plugin_replaces_the_bundled_one_with_its_id() {
    let bundled = manifest("subsonic", "0.1.0", &["subsonic", "custom"]);
    let bundled = [Bundled {
        manifest: Box::leak(bundled.into_boxed_str()),
        wasm: Some(b""),
    }];
    let dir = std::env::temp_dir().join(format!("kopuz-plugins-{}", std::process::id()));
    let fork = dir.join("subsonic-fork");
    std::fs::create_dir_all(&fork).unwrap();
    std::fs::write(
        fork.join(MANIFEST_FILE),
        manifest("subsonic", "0.2.0", &["subsonic"]),
    )
    .unwrap();
    std::fs::write(fork.join(COMPONENT_FILE), EMPTY_COMPONENT).unwrap();
    let broken = dir.join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join(MANIFEST_FILE), "id = ").unwrap();

    let registry = Registry::load(&bundled, Some(&dir), &[]).await;
    std::fs::remove_dir_all(&dir).ok();

    assert_eq!(registry.plugins().len(), 1);
    let serving = registry.for_service("subsonic").expect("subsonic served");
    assert_eq!(serving.manifest().version, "0.2.0");
    assert_eq!(serving.origin(), Origin::Installed);
    assert!(
        registry.for_service("custom").is_none(),
        "the fork dropped the custom service, so nothing serves it"
    );
}

#[test]
fn the_first_plugin_to_claim_a_service_keeps_it() {
    let first = manifest("a", "1.0.0", &["jellyfin"]);
    let second = manifest("b", "1.0.0", &["jellyfin"]);
    let bundled = [
        Bundled {
            manifest: Box::leak(first.into_boxed_str()),
            wasm: Some(b""),
        },
        Bundled {
            manifest: Box::leak(second.into_boxed_str()),
            wasm: Some(b""),
        },
    ];
    let registry = Registry::bundled(&bundled);
    assert_eq!(registry.plugins().len(), 2);
    assert_eq!(registry.for_service("jellyfin").map(|p| p.id()), Some("a"));
}

#[tokio::test]
async fn a_native_plugin_has_no_component_and_a_component_can_replace_it() {
    let native = [Bundled {
        manifest: Box::leak(manifest("ytmusic", "1.0.0", &["ytmusic"]).into_boxed_str()),
        wasm: None,
    }];
    let registry = Registry::bundled(&native);
    assert!(registry.for_service("ytmusic").unwrap().is_native());

    let dir = std::env::temp_dir().join(format!("kopuz-plugins-native-{}", std::process::id()));
    let port = dir.join("ytmusic");
    std::fs::create_dir_all(&port).unwrap();
    std::fs::write(
        port.join(MANIFEST_FILE),
        manifest("ytmusic", "2.0.0", &["ytmusic"]),
    )
    .unwrap();
    std::fs::write(port.join(COMPONENT_FILE), EMPTY_COMPONENT).unwrap();
    let registry = Registry::load(&native, Some(&dir), &[]).await;
    std::fs::remove_dir_all(&dir).ok();
    assert!(!registry.for_service("ytmusic").unwrap().is_native());
}

#[tokio::test]
async fn a_component_that_does_not_compile_leaves_the_bundled_plugin() {
    let bundled = [Bundled {
        manifest: Box::leak(manifest("subsonic", "0.1.0", &["subsonic"]).into_boxed_str()),
        wasm: Some(EMPTY_COMPONENT),
    }];
    let dir = std::env::temp_dir().join(format!("kopuz-plugins-broken-{}", std::process::id()));
    let fork = dir.join("subsonic");
    std::fs::create_dir_all(&fork).unwrap();
    std::fs::write(
        fork.join(MANIFEST_FILE),
        manifest("subsonic", "0.2.0", &["subsonic"]),
    )
    .unwrap();
    std::fs::write(fork.join(COMPONENT_FILE), b"not a component").unwrap();
    let registry = Registry::load(&bundled, Some(&dir), &[]).await;
    std::fs::remove_dir_all(&dir).ok();
    let serving = registry.for_service("subsonic").expect("subsonic served");
    assert_eq!(serving.origin(), Origin::Bundled);
}

#[tokio::test]
async fn staging_directories_are_not_plugins_and_any_directory_name_is_found() {
    let dir = std::env::temp_dir().join(format!("kopuz-plugins-staging-{}", std::process::id()));
    for name in [".radio.installing", ".radio.removing", "my-radio-fork"] {
        let path = dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join(MANIFEST_FILE),
            manifest("radio", "1.0.0", &["radio"]),
        )
        .unwrap();
        std::fs::write(path.join(COMPONENT_FILE), EMPTY_COMPONENT).unwrap();
    }
    let registry = Registry::load(&[], Some(&dir), &[]).await;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(registry.plugins().len(), 1);
    assert_eq!(registry.dirs_of("radio"), [dir.join("my-radio-fork")]);
}

/// The smallest valid component: a header and nothing else.
const EMPTY_COMPONENT: &[u8] = b"\0asm\x0d\x00\x01\x00";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kopuz-reload-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("radio")).unwrap();
    dir
}

fn write(dir: &Path, manifest: &str, wasm: &[u8]) {
    std::fs::write(dir.join("radio").join(MANIFEST_FILE), manifest).unwrap();
    std::fs::write(dir.join("radio").join(COMPONENT_FILE), wasm).unwrap();
}

fn radio(id: &str, version: &str, network: &[&str]) -> String {
    let network: Vec<String> = network.iter().map(|host| format!("\"{host}\"")).collect();
    format!(
        "{}[permissions]\nnetwork = [{}]\n[[service]]\nid = \"radio\"\n",
        manifest(id, version, &[]),
        network.join(", ")
    )
}

fn serving(registry: &Registry) -> &Arc<Plugin> {
    registry.for_service("radio").expect("radio served")
}

#[tokio::test]
async fn unchanged_files_keep_the_loaded_plugin() {
    let dir = scratch("unchanged");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;
    let again = first.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();
    assert!(Arc::ptr_eq(serving(&first), serving(&again)));
    assert!(first.same_as(&again));
}

#[tokio::test]
async fn an_update_that_compiles_replaces_the_loaded_plugin() {
    let dir = scratch("update");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;
    write(&dir, &radio("radio", "1.0.1", &["a.test"]), EMPTY_COMPONENT);
    let next = first.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(serving(&next).manifest().version, "1.0.1");
    assert!(!first.same_as(&next));
}

#[tokio::test]
async fn a_failed_load_keeps_the_old_module() {
    let dir = scratch("failed");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;

    write(
        &dir,
        &radio("radio", "1.0.1", &["a.test"]),
        b"not a component",
    );
    let broken_component = first.reload(&dir).await;
    write(&dir, "id = ", EMPTY_COMPONENT);
    let broken_manifest = first.reload(&dir).await;
    std::fs::remove_file(dir.join("radio").join(COMPONENT_FILE)).unwrap();
    let half_copied = first.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();

    for kept in [&broken_component, &broken_manifest, &half_copied] {
        assert!(Arc::ptr_eq(serving(&first), serving(kept)));
        assert!(kept.pending().is_empty());
    }
}

#[tokio::test]
async fn new_files_may_not_change_the_plugin_id() {
    let dir = scratch("id");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;
    write(&dir, &radio("other", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let next = first.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();
    assert!(Arc::ptr_eq(serving(&first), serving(&next)));
    assert_eq!(next.plugins().len(), 1);
}

#[tokio::test]
async fn an_update_reaching_new_hosts_waits_until_they_are_allowed() {
    let dir = scratch("hosts");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;
    write(
        &dir,
        &radio("radio", "1.1.0", &["a.test", "B.test"]),
        EMPTY_COMPONENT,
    );
    let waiting = first.reload(&dir).await;
    let still_waiting = waiting.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();

    assert!(Arc::ptr_eq(serving(&first), serving(&waiting)));
    let [pending] = waiting.pending() else {
        panic!("one update waits");
    };
    assert_eq!(pending.added_hosts, ["b.test"]);
    assert!(
        waiting.same_as(&still_waiting),
        "a waiting update is not compiled again"
    );

    assert!(waiting.approve("radio", &["a.test".into()]).is_none());
    let allowed = waiting
        .approve("radio", &["b.test".into(), "a.test".into()])
        .expect("the hosts shown are the hosts asked for");
    assert_eq!(serving(&allowed).manifest().version, "1.1.0");
    assert!(allowed.pending().is_empty());
}

fn steering(version: &str, playback: bool) -> String {
    format!(
        "id = \"radio\"\nname = \"radio\"\nversion = \"{version}\"\napi = \"0.2\"\n\
             [permissions]\nnetwork = [\"a.test\"]\n{}[integration]\n",
        if playback {
            "playback = \"control\"\n"
        } else {
            ""
        }
    )
}

#[tokio::test]
async fn an_update_newly_asking_to_steer_playback_waits_like_a_new_host() {
    let dir = scratch("grants");
    write(&dir, &steering("1.0.0", false), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;
    write(&dir, &steering("1.1.0", true), EMPTY_COMPONENT);
    let waiting = first.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();

    assert_eq!(waiting.plugins()[0].manifest().version, "1.0.0");
    let [pending] = waiting.pending() else {
        panic!("the update waits");
    };
    assert_eq!(pending.added_hosts, [PLAYBACK_GRANT]);
    // The hosts alone are not what the update was shown with.
    assert!(waiting.approve("radio", &["a.test".into()]).is_none());
    // Shown more than it asks for, such as a grant the update gives up: still agreed.
    let shown_more = ["a.test".into(), PLAYBACK_GRANT.into(), LIBRARY_GRANT.into()];
    assert!(waiting.approve("radio", &shown_more).is_some());
    let allowed = waiting
        .approve("radio", &["a.test".into(), PLAYBACK_GRANT.into()])
        .expect("approving the update it was shown with");
    assert_eq!(allowed.plugins()[0].manifest().version, "1.1.0");
    assert!(allowed.pending().is_empty());
}

#[tokio::test]
async fn an_approved_update_in_another_directory_outlives_a_rescan_once_the_old_copy_goes() {
    let dir = scratch("other-dir");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let first = Registry::load(&[], Some(&dir), &[]).await;
    let update = dir.join("radio-update");
    std::fs::create_dir_all(&update).unwrap();
    std::fs::write(
        update.join(MANIFEST_FILE),
        radio("radio", "1.1.0", &["a.test", "b.test"]),
    )
    .unwrap();
    std::fs::write(update.join(COMPONENT_FILE), EMPTY_COMPONENT).unwrap();
    let waiting = first.reload(&dir).await;
    assert_eq!(serving(&waiting).manifest().version, "1.0.0");

    let allowed = waiting
        .approve("radio", &["a.test".into(), "b.test".into()])
        .expect("the hosts shown are the hosts asked for");
    let kept = allowed.dirs_of("radio");
    let stale: Vec<PathBuf> = waiting
        .dirs_of("radio")
        .into_iter()
        .filter(|copy| !kept.contains(copy))
        .collect();
    assert_eq!(kept, std::slice::from_ref(&update));
    assert_eq!(stale, [dir.join("radio")]);

    for copy in &stale {
        crate::market::uninstall(&dir, copy).unwrap();
    }
    let rescanned = allowed.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(serving(&rescanned).manifest().version, "1.1.0");
    assert!(rescanned.pending().is_empty());
}

#[tokio::test]
async fn an_update_reaching_new_hosts_still_waits_after_a_restart() {
    let dir = scratch("restart");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    Registry::load(&[], Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    write(
        &dir,
        &radio("radio", "1.1.0", &["a.test", "b.test"]),
        EMPTY_COMPONENT,
    );

    let restarted = Registry::load(&[], Some(&dir), &[]).await;
    assert!(restarted.for_service("radio").is_none());
    let [pending] = restarted.pending() else {
        panic!("the update still waits");
    };
    assert_eq!(pending.added_hosts, ["b.test"]);
    assert!(
        restarted.reload(&dir).await.same_as(&restarted),
        "a rescan does not load it either"
    );

    restarted
        .approve("radio", &["a.test".into(), "b.test".into()])
        .expect("the hosts shown are the hosts asked for")
        .save_approved(&dir)
        .unwrap();
    let allowed = Registry::load(&[], Some(&dir), &[]).await;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(serving(&allowed).manifest().version, "1.1.0");
    assert!(allowed.pending().is_empty());
}

#[tokio::test]
async fn an_override_of_a_bundled_plugin_reaching_new_hosts_waits_after_a_restart() {
    let bundled = [Bundled {
        manifest: Box::leak(radio("radio", "1.0.0", &["a.test"]).into_boxed_str()),
        wasm: Some(EMPTY_COMPONENT),
    }];
    let dir = scratch("bundled");
    std::fs::remove_dir_all(dir.join("radio")).unwrap();
    Registry::load(&bundled, Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    std::fs::create_dir_all(dir.join("radio")).unwrap();
    write(
        &dir,
        &radio("radio", "1.1.0", &["a.test", "b.test"]),
        EMPTY_COMPONENT,
    );

    let restarted = Registry::load(&bundled, Some(&dir), &[]).await;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(serving(&restarted).origin(), Origin::Bundled);
    let [pending] = restarted.pending() else {
        panic!("the override waits");
    };
    assert_eq!(pending.added_hosts, ["b.test"]);
}

#[tokio::test]
async fn a_waiting_plugin_whose_files_break_for_a_while_still_waits() {
    let dir = scratch("broken-wait");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    Registry::load(&[], Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    let widened = radio("radio", "1.1.0", &["a.test", "b.test"]);
    write(&dir, &widened, EMPTY_COMPONENT);
    let restarted = Registry::load(&[], Some(&dir), &[]).await;
    assert_eq!(restarted.pending().len(), 1);

    write(&dir, "id = ", EMPTY_COMPONENT);
    let broken = restarted.reload(&dir).await;
    let broken_again = broken.reload(&dir).await;
    write(&dir, &widened, EMPTY_COMPONENT);
    let fixed = broken_again.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();
    assert!(fixed.for_service("radio").is_none());
    let [pending] = fixed.pending() else {
        panic!("the update still waits");
    };
    assert_eq!(pending.added_hosts, ["b.test"]);
}

#[tokio::test]
async fn an_extension_replaces_the_bundled_plugin_and_an_installed_one_wins() {
    let bundled = [Bundled {
        manifest: Box::leak(radio("radio", "1.0.0", &["a.test"]).into_boxed_str()),
        wasm: Some(EMPTY_COMPONENT),
    }];
    let extensions = scratch("ext-layers");
    write(
        &extensions,
        &radio("radio", "2.0.0", &["a.test"]),
        EMPTY_COMPONENT,
    );
    let dir = scratch("ext-layers-installed");
    std::fs::remove_dir_all(dir.join("radio")).unwrap();

    let extended = Registry::load(&bundled, Some(&dir), std::slice::from_ref(&extensions)).await;
    assert_eq!(serving(&extended).origin(), Origin::Extension);
    assert_eq!(serving(&extended).manifest().version, "2.0.0");
    assert!(extended.dirs_of("radio").is_empty());

    std::fs::create_dir_all(dir.join("radio")).unwrap();
    write(&dir, &radio("radio", "3.0.0", &["a.test"]), EMPTY_COMPONENT);
    let installed = Registry::load(&bundled, Some(&dir), std::slice::from_ref(&extensions)).await;
    assert_eq!(serving(&installed).origin(), Origin::Installed);
    assert_eq!(installed.plugins().len(), 1);
    assert_eq!(installed.dirs_of("radio"), [dir.join("radio")]);
    assert!(installed.from_extension("radio"));

    std::fs::remove_dir_all(dir.join("radio")).unwrap();
    let removed = installed.reload(&dir).await;
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&extensions).ok();
    assert_eq!(serving(&removed).origin(), Origin::Extension);
    assert!(removed.pending().is_empty());
}

#[tokio::test]
async fn every_extension_root_is_read() {
    let first = scratch("ext-root-one");
    write(
        &first,
        &radio("radio", "1.0.0", &["a.test"]),
        EMPTY_COMPONENT,
    );
    let second = scratch("ext-root-two");
    write(
        &second,
        &radio("other", "1.0.0", &["b.test"]),
        EMPTY_COMPONENT,
    );
    let registry = Registry::load(&[], None, &[first.clone(), second.clone()]).await;
    std::fs::remove_dir_all(&first).ok();
    std::fs::remove_dir_all(&second).ok();
    let mut ids: Vec<&str> = registry
        .plugins()
        .iter()
        .map(|plugin| plugin.id())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, ["other", "radio"]);
}

#[tokio::test]
async fn a_missing_extension_directory_provides_nothing() {
    let dir = scratch("ext-missing");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    let missing = dir.join("no-such-extensions");
    let registry = Registry::load(&[], Some(&dir), std::slice::from_ref(&missing)).await;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(serving(&registry).origin(), Origin::Installed);
    assert!(!registry.from_extension("radio"));
    assert!(registry.pending().is_empty());
}

#[tokio::test]
async fn of_two_extension_copies_waiting_for_hosts_the_later_root_waits() {
    let dir = scratch("ext-two-waiting");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    Registry::load(&[], Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    std::fs::remove_dir_all(dir.join("radio")).unwrap();
    let lower = scratch("ext-two-waiting-lower");
    write(
        &lower,
        &radio("radio", "1.1.0", &["a.test", "b.test"]),
        EMPTY_COMPONENT,
    );
    let upper = scratch("ext-two-waiting-upper");
    write(
        &upper,
        &radio("radio", "1.2.0", &["a.test", "c.test"]),
        EMPTY_COMPONENT,
    );

    let registry = Registry::load(&[], Some(&dir), &[lower.clone(), upper.clone()]).await;
    for root in [&dir, &lower, &upper] {
        std::fs::remove_dir_all(root).ok();
    }
    let [pending] = registry.pending() else {
        panic!("one copy waits");
    };
    assert_eq!(pending.plugin.manifest().version, "1.2.0");
    assert_eq!(pending.added_hosts, ["c.test"]);
}

#[tokio::test]
async fn a_lower_copy_waiting_for_hosts_is_no_update_to_the_one_that_serves() {
    let dir = scratch("ext-lower-waits");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    Registry::load(&[], Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    std::fs::remove_dir_all(dir.join("radio")).unwrap();
    let lower = scratch("ext-lower-waits-lower");
    write(
        &lower,
        &radio("radio", "1.1.0", &["a.test", "b.test"]),
        EMPTY_COMPONENT,
    );
    let upper = scratch("ext-lower-waits-upper");
    write(
        &upper,
        &radio("radio", "1.2.0", &["a.test"]),
        EMPTY_COMPONENT,
    );

    let registry = Registry::load(&[], Some(&dir), &[lower.clone(), upper.clone()]).await;
    for root in [&dir, &lower, &upper] {
        std::fs::remove_dir_all(root).ok();
    }
    assert!(registry.pending().is_empty(), "nothing is offered");
    let serving = registry.for_service("radio").expect("radio served");
    assert_eq!(serving.manifest().version, "1.2.0");
}

#[cfg(unix)]
#[tokio::test]
async fn an_extension_root_that_cannot_be_read_keeps_every_approval() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("ext-unreadable");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    Registry::load(&[], Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    std::fs::remove_dir_all(dir.join("radio")).unwrap();
    let locked = scratch("ext-unreadable-root");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&locked).is_ok();

    let registry = Registry::load(&[], Some(&dir), std::slice::from_ref(&locked)).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(&locked).ok();
    std::fs::remove_dir_all(&dir).ok();
    if readable {
        return;
    }
    assert!(
        registry.approved.contains_key("radio"),
        "which plugin the root holds is unknown, so its record stays"
    );
}

#[tokio::test]
async fn an_extension_reaching_hosts_not_agreed_to_waits_until_they_are_allowed() {
    let dir = scratch("ext-hosts");
    write(&dir, &radio("radio", "1.0.0", &["a.test"]), EMPTY_COMPONENT);
    Registry::load(&[], Some(&dir), &[])
        .await
        .save_approved(&dir)
        .unwrap();
    std::fs::remove_dir_all(dir.join("radio")).unwrap();
    let extensions = scratch("ext-hosts-mounted");
    write(
        &extensions,
        &radio("radio", "1.1.0", &["a.test", "b.test"]),
        EMPTY_COMPONENT,
    );

    let restarted = Registry::load(&[], Some(&dir), std::slice::from_ref(&extensions)).await;
    assert!(restarted.for_service("radio").is_none());
    let [pending] = restarted.pending() else {
        panic!("the extension waits");
    };
    assert_eq!(pending.added_hosts, ["b.test"]);
    assert!(restarted.reload(&dir).await.same_as(&restarted));
    assert!(restarted.dirs_of("radio").is_empty());

    assert!(restarted.approve("radio", &["a.test".into()]).is_none());
    let allowed = restarted
        .approve("radio", &["a.test".into(), "b.test".into()])
        .expect("the hosts shown are the hosts asked for");
    allowed.save_approved(&dir).unwrap();
    assert_eq!(serving(&allowed).origin(), Origin::Extension);
    assert!(allowed.pending().is_empty());
    assert!(allowed.reload(&dir).await.same_as(&allowed));

    let again = Registry::load(&[], Some(&dir), std::slice::from_ref(&extensions)).await;
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&extensions).ok();
    assert_eq!(serving(&again).manifest().version, "1.1.0");
    assert!(again.pending().is_empty());
}
