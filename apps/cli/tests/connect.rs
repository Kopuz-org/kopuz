use std::process::Command;

/// What `kopuzctl <args> status` prints when `KOPUZ_SOCKET` names a socket nobody serves.
fn failure(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_kopuzctl"))
        .args(args)
        .arg("status")
        .env("KOPUZ_SOCKET", "/nowhere/kopuzd.sock")
        .output()
        .expect("run kopuzctl");
    assert_eq!(output.status.code(), Some(1));
    String::from_utf8(output.stderr).expect("utf-8")
}

#[test]
fn a_missing_daemon_is_named_with_the_socket_it_was_sought_at() {
    let said = failure(&[]);
    assert!(
        said.contains("no Kopuz daemon answers at /nowhere/kopuzd.sock"),
        "{said}"
    );
}

#[test]
fn an_address_on_the_command_line_wins_over_the_socket_in_the_environment() {
    for address in ["127.0.0.1:1", "[::1]:1"] {
        let said = failure(&["--address", address]);
        assert!(!said.contains("/nowhere"), "{said}");
        let wanted = format!("no Kopuz daemon answers at {address}");
        assert!(said.contains(&wanted), "{said}");
    }
}
