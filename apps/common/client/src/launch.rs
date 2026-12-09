//! The kopuzd a frontend runs on its own socket: starting it when nothing answers there, and
//! stopping the older one an upgrade leaves behind. Everything here runs on tokio, so any
//! frontend can drive it from the runtime its client already needs.

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The app's flag for running the kopuzd packaged beside it instead of itself.
pub const DAEMON_FLAG: &str = "--daemon";

const RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// How many times a frontend starts its own kopuzd before giving up.
const START_TRIES: u32 = 3;
/// A kopuzd still alive but silent this long is stuck, not slow.
const START_WAIT: Duration = Duration::from_secs(60);
const START_POLL: Duration = Duration::from_millis(250);
/// How long an asked-to-stop kopuzd gets to let go of the socket before it is killed.
const STOP_WAIT: Duration = Duration::from_secs(10);
const STOP_POLL: Duration = Duration::from_millis(250);

/// Start kopuzd on `socket` until `answers` says it is up, up to [`START_TRIES`] times; the error says why it never was.
pub async fn start<F, Fut>(socket: PathBuf, answers: F) -> Result<(), String>
where
    F: Fn() -> Fut,
    Fut: Future<Output = bool>,
{
    let mut reason = String::new();
    for attempt in 1..=START_TRIES {
        if attempt > 1 {
            tokio::time::sleep(RETRY_INTERVAL).await;
        }
        // Another app or a service manager may have started one meanwhile.
        if answers().await {
            return Ok(());
        }
        let mut child = match spawn(&socket) {
            Ok(child) => child,
            Err(error) => {
                reason = format!("could not run kopuzd: {error}");
                tracing::warn!(attempt, %reason, "kopuzd did not start");
                continue;
            }
        };
        let spawned = Instant::now();
        loop {
            tokio::time::sleep(START_POLL).await;
            if answers().await {
                tracing::info!(attempt, "started kopuzd");
                return Ok(());
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    reason = format!("kopuzd exited with {status}");
                    break;
                }
                // Alive but silent: killing it could cut a migration short, and a second one would only fail to bind.
                Ok(None) if spawned.elapsed() >= START_WAIT => {
                    return Err(format!(
                        "kopuzd started but did not answer within {} seconds",
                        START_WAIT.as_secs()
                    ));
                }
                Ok(None) => {}
                Err(error) => {
                    reason = format!("could not watch kopuzd: {error}");
                    break;
                }
            }
        }
        tracing::warn!(attempt, %reason, "kopuzd did not start");
    }
    Err(format!(
        "kopuzd did not start after {START_TRIES} tries: {reason}"
    ))
}

/// Start `kopuzd` detached on `socket`, told to exit once no app is left on it.
fn spawn(socket: &Path) -> std::io::Result<Child> {
    let (program, through_app) = daemon_program();
    let mut command = Command::new(program);
    if through_app {
        command.arg(DAEMON_FLAG);
    }
    command
        .arg("--socket")
        .arg(socket)
        .arg("--exit-with-app")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn()
}

/// `KOPUZD`, else the AppImage run with [`DAEMON_FLAG`], else this flavour's kopuzd beside this binary, else `PATH`; true when it goes through the app.
fn daemon_program() -> (OsString, bool) {
    if let Some(program) = std::env::var_os("KOPUZD") {
        return (program, false);
    }
    // The AppImage's mount goes when the app exits, so a daemon outliving it must run from a mount of its own.
    if let Some(image) = std::env::var_os("APPIMAGE").filter(|image| Path::new(image).is_file()) {
        return (image, true);
    }
    (bundled_daemon(), false)
}

/// This flavour's kopuzd beside this binary (an .app or install dir is off `PATH`), else `PATH`.
fn bundled_daemon() -> OsString {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().and_then(sibling_daemon))
        .map(PathBuf::into_os_string)
        .unwrap_or_else(|| daemon_name().into())
}

/// `kopuzd`, or `kopuzd-nightly` for Kopuz Nightly, so the two apps never start each other's daemon.
fn daemon_name() -> String {
    config::flavor::Flavor::current().binary("kopuzd")
}

/// Run as kopuzd when the app is started with [`DAEMON_FLAG`], answering its exit code; `None` when it was not.
pub fn run_daemon_flag(args: &[OsString]) -> Option<i32> {
    let (flag, rest) = args.split_first()?;
    if flag != DAEMON_FLAG {
        return None;
    }
    let mut command = Command::new(bundled_daemon());
    command.args(rest);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // exec only returns on failure; the daemon's own pid is what a service manager tracks.
        let _ = command.exec();
        Some(1)
    }
    #[cfg(not(unix))]
    Some(
        command
            .status()
            .ok()
            .and_then(|status| status.code())
            .unwrap_or(1),
    )
}

/// This flavour's kopuzd for an app whose binary is in `dir`: the helper app a macOS bundle carries it in, else the file beside the app.
fn sibling_daemon(dir: &Path) -> Option<PathBuf> {
    let name = format!("{}{}", daemon_name(), std::env::consts::EXE_SUFFIX);
    let beside = dir.join(&name);
    [helper_daemon(dir, &name), Some(beside)]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

/// `Contents/Helpers/<app name>.app/Contents/MacOS/kopuzd` of the bundle whose `Contents/MacOS` is `dir`.
fn helper_daemon(dir: &Path, name: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let helper = format!("{}.app", config::flavor::Flavor::current().display_name());
    Some(
        dir.parent()?
            .join("Helpers")
            .join(helper)
            .join("Contents/MacOS")
            .join(name),
    )
}

/// Something accepts connections on `socket`, so a kopuzd started there could not bind it.
#[cfg(unix)]
pub fn socket_taken(socket: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(socket).is_ok()
}

/// Opening a named pipe connects to it; a busy one is held all the same.
#[cfg(windows)]
pub fn socket_taken(pipe: &Path) -> bool {
    const ERROR_PIPE_BUSY: i32 = 231;
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe)
    {
        Ok(_) => true,
        Err(error) => error.raw_os_error() == Some(ERROR_PIPE_BUSY),
    }
}

/// Whether a daemon at version `daemon` is older than an `app` at its own, which only a newer release than it could be.
pub fn older_than(daemon: &str, app: &str) -> bool {
    match (semver::Version::parse(daemon), semver::Version::parse(app)) {
        (Ok(daemon), Ok(app)) => daemon < app,
        _ => false,
    }
}

/// Stop the kopuzd holding `socket`; false when what holds it is not a kopuzd, or it would not go.
pub async fn stop(socket: PathBuf) -> bool {
    let Some(pid) = os::holder(&socket) else {
        tracing::warn!("could not tell which process holds the daemon socket");
        return false;
    };
    if !os::is_kopuzd(pid) {
        tracing::warn!(
            pid,
            "the daemon socket is held by something other than kopuzd"
        );
        return false;
    }
    tracing::info!(pid, "stopping the older kopuzd");
    for force in [false, true] {
        os::stop(pid, force);
        let asked = Instant::now();
        while asked.elapsed() < STOP_WAIT {
            tokio::time::sleep(STOP_POLL).await;
            if !socket_taken(&socket) {
                return true;
            }
        }
    }
    false
}

/// Whether an executable's file name is a kopuzd's. A replaced binary still reads as
/// `kopuzd (deleted)`, Nightly's as `kopuzd-nightly`, and a Nix `wrapProgram` runs it
/// as `.kopuzd-wrapped`.
#[cfg_attr(not(any(target_os = "linux", windows, test)), allow(dead_code))]
fn names_kopuzd(file_name: &str) -> bool {
    file_name
        .strip_prefix('.')
        .unwrap_or(file_name)
        .starts_with("kopuzd")
}

#[cfg(target_os = "linux")]
mod os {
    use std::os::fd::AsRawFd as _;
    use std::path::Path;

    pub(super) fn holder(socket: &Path) -> Option<u32> {
        let stream = std::os::unix::net::UnixStream::connect(socket).ok()?;
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: `cred` and `len` describe a writable ucred, as SO_PEERCRED expects.
        let read = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &mut len,
            )
        };
        (read == 0 && cred.pid > 0).then_some(cred.pid as u32)
    }

    pub(super) fn is_kopuzd(pid: u32) -> bool {
        std::fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .and_then(|exe| {
                exe.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .is_some_and(|name| super::names_kopuzd(&name))
    }

    pub(super) fn stop(pid: u32, force: bool) {
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        // SAFETY: kill only sends a signal; the pid was just read off the socket's peer.
        unsafe { libc::kill(pid as libc::pid_t, signal) };
    }
}

#[cfg(windows)]
mod os {
    use std::os::windows::io::AsRawHandle as _;
    use std::path::Path;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess,
    };
    use windows::core::PWSTR;

    pub(super) fn holder(pipe: &Path) -> Option<u32> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe)
            .ok()?;
        let mut pid = 0;
        // SAFETY: the handle is the open pipe client `file` owns.
        unsafe { GetNamedPipeServerProcessId(HANDLE(file.as_raw_handle()), &mut pid) }.ok()?;
        (pid != 0).then_some(pid)
    }

    pub(super) fn is_kopuzd(pid: u32) -> bool {
        // SAFETY: the process handle is closed before returning, and the buffer outlives the call.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            let named = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(process);
            named.is_ok()
                && Path::new(&String::from_utf16_lossy(&buffer[..len as usize]))
                    .file_name()
                    .is_some_and(|name| super::names_kopuzd(&name.to_string_lossy()))
        }
    }

    /// A windowless process has no gentler way to be asked, so both tries terminate it.
    pub(super) fn stop(pid: u32, _force: bool) {
        // SAFETY: the process handle is closed before returning.
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(process, 0);
                let _ = CloseHandle(process);
            }
        }
    }
}

// macOS is left to say what is wrong, as before.
#[cfg(not(any(target_os = "linux", windows)))]
mod os {
    use std::path::Path;

    pub(super) fn holder(_: &Path) -> Option<u32> {
        None
    }

    pub(super) fn is_kopuzd(_: u32) -> bool {
        false
    }

    pub(super) fn stop(_: u32, _: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_leading_daemon_flag_turns_the_app_into_kopuzd() {
        assert_eq!(run_daemon_flag(&[]), None);
        assert_eq!(
            run_daemon_flag(&["--socket".into(), DAEMON_FLAG.into()]),
            None
        );
    }

    #[test]
    fn finds_kopuzd_only_when_it_sits_beside_the_app() {
        let dir = std::env::temp_dir().join(format!("kopuz-sibling-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(sibling_daemon(&dir), None);
        let daemon = dir.join(format!("{}{}", daemon_name(), std::env::consts::EXE_SUFFIX));
        std::fs::write(&daemon, b"").unwrap();
        assert_eq!(sibling_daemon(&dir), Some(daemon));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn prefers_the_helper_app_a_bundle_carries_kopuzd_in() {
        let contents = std::env::temp_dir().join(format!("kopuz-helper-{}", std::process::id()));
        let macos = contents.join("MacOS");
        let helper = helper_daemon(&macos, &daemon_name()).unwrap();
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::create_dir_all(helper.parent().unwrap()).unwrap();
        std::fs::write(macos.join(daemon_name()), b"").unwrap();
        assert_eq!(sibling_daemon(&macos), Some(macos.join(daemon_name())));
        std::fs::write(&helper, b"").unwrap();
        assert_eq!(sibling_daemon(&macos), Some(helper));
        std::fs::remove_dir_all(&contents).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_is_taken_only_while_something_listens_on_it() {
        let socket = std::env::temp_dir().join(format!("kopuz-taken-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        assert!(!socket_taken(&socket));
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert!(socket_taken(&socket));
        drop(listener);
        // A file left behind by a daemon that died is not a daemon.
        assert!(!socket_taken(&socket));
        std::fs::remove_file(&socket).unwrap();
    }

    #[test]
    fn only_a_strictly_older_release_is_replaced() {
        assert!(older_than("0.67.0", "0.68.0"));
        assert!(older_than(
            "0.68.0-nightly.20261027",
            "0.68.0-nightly.20261028"
        ));
        assert!(older_than("0.68.0-nightly.20261028", "0.68.0"));
        assert!(!older_than("0.68.0", "0.68.0"));
        assert!(!older_than("0.69.0", "0.68.0"));
        assert!(!older_than("garbage", "0.68.0"));
    }

    #[test]
    fn a_kopuzd_is_known_by_its_file_name_however_it_was_installed() {
        for name in [
            "kopuzd",
            "kopuzd.exe",
            "kopuzd (deleted)",
            "kopuzd-nightly",
            ".kopuzd-wrapped",
            ".kopuzd-nightly-wrapped",
        ] {
            assert!(names_kopuzd(name), "{name}");
        }
        for name in ["kopuz", ".kopuz-wrapped", "bash", "..kopuzd", "my-kopuzd"] {
            assert!(!names_kopuzd(name), "{name}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_holder_of_a_socket_is_found_and_this_test_is_no_kopuzd() {
        let socket = std::env::temp_dir().join(format!("kopuz-holder-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert_eq!(os::holder(&socket), Some(std::process::id()));
        assert!(!os::is_kopuzd(std::process::id()));
        std::fs::remove_file(&socket).unwrap();
    }
}
