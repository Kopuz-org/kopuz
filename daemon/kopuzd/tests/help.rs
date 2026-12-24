use std::process::Command;

#[test]
fn help_is_printed_without_touching_the_logs() {
    let home = tempfile::tempdir().expect("home");
    let output = Command::new(env!("CARGO_BIN_EXE_kopuzd"))
        .arg("--help")
        .env("HOME", home.path())
        .env("XDG_CACHE_HOME", home.path())
        .output()
        .expect("run kopuzd");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let said = String::from_utf8(output.stdout).expect("utf-8");
    assert!(said.starts_with("usage: kopuzd"), "{said}");
    let left = std::fs::read_dir(home.path()).expect("home").count();
    assert_eq!(left, 0, "nothing is written");
}
