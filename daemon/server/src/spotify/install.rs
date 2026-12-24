use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

const FAILED: &str = "Could not install Soloist. Install it from Spotify or choose browser playback in Spotify settings.";
const CHANGED: &str =
    "The Soloist download has changed. Install the latest version from Spotify or update Kopuz.";
const BUILDS: &[(&str, &str, &str, &str)] = &[
    (
        "macos",
        "aarch64",
        "osx_arm64.tar.gz",
        "a22cb9f1d41eaca3da4912fa274fb2add81dbc3170f38262dff2bd5b5c47e97e",
    ),
    (
        "linux",
        "aarch64",
        "arm64.tar.gz",
        "78a50cfb5bb4dbe3cc053fabbd0cef4dbdcc7146dc3eb9cda04dfa1dea7a1921",
    ),
    (
        "linux",
        "arm",
        "arm32.tar.gz",
        "91f5298e4449757cf80217a41e289694b5b9c55bbc9018a1dcde0aaf795d398f",
    ),
    (
        "linux",
        "x86_64",
        "x86_64.tar.gz",
        "d8ef34deea63951466f695521d4f090302b34eeaf6adc339d2420053dbe6007f",
    ),
    (
        "windows",
        "x86_64",
        "windows_x86_64.zip",
        "410cdbe4b15d241d752215ab8608596d9fc408394c2a4b36b38c78b9c668c1c7",
    ),
];

pub(super) async fn executable() -> Result<PathBuf, &'static str> {
    let name = if cfg!(windows) {
        "soloist.exe"
    } else {
        "soloist"
    };
    if let Some(path) = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(name))
            .find(|p| is_executable(p))
    }) {
        return Ok(path);
    }
    let (_, _, file, hash) = BUILDS
        .iter()
        .find(|(os, arch, _, _)| *os == std::env::consts::OS && *arch == std::env::consts::ARCH)
        .ok_or(
            "Soloist is unavailable on this platform. Choose browser playback or Spotify Connect.",
        )?;
    let dir = config::flavor::project_dirs()
        .ok_or(FAILED)?
        .data_local_dir()
        .join("soloist")
        .join(hash);
    let path = dir.join(name);
    if path.is_file() {
        // An install from before these pointers existed is recorded here, so the next update knows what it replaced.
        record_current(&path);
    } else {
        download(file, hash, &path).await?;
    }
    Ok(path)
}

/// Point `.current` at `installed`, and `.prev` at the install it takes over from.
fn record_current(installed: &Path) {
    let Some(root) = installed.parent().and_then(Path::parent) else {
        return;
    };
    let current_ptr = root.join(".current");
    if let Ok(prev) = std::fs::read_to_string(&current_ptr) {
        let prev = Path::new(prev.trim());
        if prev == installed {
            return;
        }
        if prev.is_file() {
            let _ = std::fs::write(root.join(".prev"), prev.to_string_lossy().as_bytes());
        }
    }
    let _ = std::fs::write(&current_ptr, installed.to_string_lossy().as_bytes());
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

async fn download(file: &str, hash: &str, path: &Path) -> Result<(), &'static str> {
    let mut response = utils::http::builder()
        .https_only(true)
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|_| FAILED)?
        .get(format!(
            "https://soloist-builds.spotifycdn.com/soloist_release_{file}"
        ))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| FAILED)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| FAILED)? {
        if bytes.len() + chunk.len() > 40 * 1024 * 1024 {
            return Err(FAILED);
        }
        bytes.extend_from_slice(&chunk);
    }
    if hex::encode(Sha256::digest(&bytes)) != hash {
        return Err(CHANGED);
    }
    let destination = path.to_owned();
    tokio::task::spawn_blocking(move || unpack(&bytes, &destination))
        .await
        .map_err(|_| FAILED)?
        .map_err(|_| FAILED)
}

fn unpack(bytes: &[u8], destination: &Path) -> std::io::Result<()> {
    let dir = destination
        .parent()
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(uuid::Uuid::new_v4().to_string());
    let mut out = std::fs::File::create_new(&tmp)?;
    let result = (|| {
        if bytes.starts_with(b"PK") {
            let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
            std::io::copy(&mut archive.by_name("soloist.exe")?, &mut out)?;
        } else {
            let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
            for entry in archive.entries()? {
                let mut entry = entry?;
                if entry.header().entry_type().is_file()
                    && entry.path()?.as_ref() == Path::new("soloist")
                {
                    std::io::copy(&mut entry, &mut out)?;
                    break;
                }
            }
        }
        if out.metadata()?.len() == 0 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        }
        drop(out);
        // Record a rollback pointer across hashed install dirs, plus a local `.bak` copy when overwriting.
        if destination.is_file() {
            let backup = destination.with_extension("bak");
            let _ = std::fs::copy(destination, &backup);
        }
        record_current(destination);
        std::fs::rename(&tmp, destination)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

/// Restore the previously installed Soloist binary (across hash directories via `.prev`,
/// or from a same-dir `.bak` fallback) if a newer release fails playback.
#[allow(dead_code)]
pub(super) fn rollback_previous(destination: &Path) -> Option<PathBuf> {
    if let Some(root) = destination.parent().and_then(Path::parent) {
        let prev_ptr = root.join(".prev");
        if let Ok(prev) = std::fs::read_to_string(&prev_ptr) {
            let prev_path = PathBuf::from(prev.trim());
            if prev_path.is_file() && is_executable(&prev_path) {
                return Some(prev_path);
            }
        }
    }
    let backup = destination.with_extension("bak");
    if backup.is_file() && std::fs::rename(&backup, destination).is_ok() {
        return Some(destination.to_path_buf());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn incomplete_download_never_replaces_installed_player() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("soloist");
        std::fs::write(&dest, b"existing").unwrap();
        assert!(unpack(b"incomplete", &dest).is_err());
        assert_eq!(std::fs::read(dest).unwrap(), b"existing");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn an_install_from_before_the_pointers_can_be_rolled_back_to() {
        let root = tempfile::tempdir().unwrap();
        let [old, new] = ["hash1", "hash2"].map(|hash| root.path().join(hash).join("soloist"));
        for path in [&old, &new] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"binary").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        record_current(&old);
        record_current(&old);
        assert_eq!(rollback_previous(&old), None);
        record_current(&new);
        assert_eq!(rollback_previous(&new), Some(old));
    }

    #[tokio::test]
    #[ignore = "downloads the current desktop archives from Spotify"]
    async fn official_archives_match_and_extract() {
        let dir = tempfile::tempdir().unwrap();
        for (_, _, file, hash) in BUILDS {
            let dest = dir.path().join(file).join("binary");
            download(file, hash, &dest).await.unwrap();
            let mut magic = [0u8; 4];
            std::fs::File::open(dest)
                .unwrap()
                .read_exact(&mut magic)
                .unwrap();
            assert!(
                magic.starts_with(b"MZ") || magic == *b"\x7fELF" || magic == [207, 250, 237, 254]
            );
        }
    }
}
