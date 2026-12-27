use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FAILED: &str = "Could not install Soloist. Install it from Spotify or choose browser playback in Spotify settings.";
/// Spotify's archives, by OS and architecture. Their addresses name no version and Spotify
/// publishes no checksums, so a download is trusted for coming from Spotify over HTTPS.
const BUILDS: &[(&str, &str, &str)] = &[
    ("macos", "aarch64", "osx_arm64.tar.gz"),
    ("linux", "aarch64", "arm64.tar.gz"),
    ("linux", "arm", "arm32.tar.gz"),
    ("linux", "x86_64", "x86_64.tar.gz"),
    ("windows", "x86_64", "windows_x86_64.zip"),
];
const MAX_ARCHIVE_BYTES: usize = 40 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 200 * 1024 * 1024;

/// The person's own Soloist, or the one kopuz keeps. `replace` skips `$PATH`
/// and downloads the latest into kopuz's local install so an expired `$PATH`
/// binary does not keep looping.
pub(super) async fn executable(replace: bool) -> Result<PathBuf, &'static str> {
    let name = if cfg!(windows) {
        "soloist.exe"
    } else {
        "soloist"
    };
    if !replace
        && let Some(path) = std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(name))
                .find(|p| is_executable(p))
        })
    {
        return Ok(path);
    }
    let (_, _, file) = BUILDS
        .iter()
        .find(|(os, arch, _)| *os == std::env::consts::OS && *arch == std::env::consts::ARCH)
        .ok_or(
            "Soloist is unavailable on this platform. Choose browser playback or Spotify Connect.",
        )?;
    let path = config::flavor::project_dirs()
        .ok_or(FAILED)?
        .data_local_dir()
        .join("soloist")
        .join(name);
    if replace || !path.is_file() {
        download(file, &path).await?;
    }
    Ok(path)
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

fn is_spotify_https_host(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|host| {
            host == "spotifycdn.com"
                || host.ends_with(".spotifycdn.com")
                || host == "spotify.com"
                || host.ends_with(".spotify.com")
        })
}

async fn download(file: &str, path: &Path) -> Result<(), &'static str> {
    let redirects = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 || !is_spotify_https_host(attempt.url()) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    let mut response = utils::http::builder()
        .https_only(true)
        .redirect(redirects)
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
    if response.status() != reqwest::StatusCode::OK {
        return Err(FAILED);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| FAILED)? {
        if bytes.len() + chunk.len() > MAX_ARCHIVE_BYTES {
            return Err(FAILED);
        }
        bytes.extend_from_slice(&chunk);
    }
    let destination = path.to_owned();
    tokio::task::spawn_blocking(move || unpack(&bytes, &destination))
        .await
        .map_err(|_| FAILED)?
        .map_err(|_| FAILED)
}

fn copy(from: impl Read, to: &mut std::fs::File) -> std::io::Result<()> {
    if std::io::copy(&mut from.take(MAX_BINARY_BYTES + 1), to)? > MAX_BINARY_BYTES {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    Ok(())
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
            copy(archive.by_name("soloist.exe")?, &mut out)?;
        } else {
            let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
            for entry in archive.entries()? {
                let entry = entry?;
                if entry.header().entry_type().is_file()
                    && entry.path()?.as_ref() == Path::new("soloist")
                {
                    copy(entry, &mut out)?;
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
        std::fs::rename(&tmp, destination)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_newer_build_replaces_the_installed_one() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("soloist");
        std::fs::write(&dest, b"expired").unwrap();
        let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(6);
        header.set_mode(0o755);
        archive
            .append_data(&mut header, "soloist", &b"latest"[..])
            .unwrap();
        let bytes = archive.into_inner().unwrap().finish().unwrap();
        unpack(&bytes, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"latest");
        assert!(cfg!(windows) || is_executable(&dest));
    }

    #[test]
    fn redirect_host_check_only_allows_spotify_https_hosts() {
        assert!(is_spotify_https_host(
            &reqwest::Url::parse("https://soloist-builds.spotifycdn.com/a.tar.gz").unwrap()
        ));
        assert!(is_spotify_https_host(
            &reqwest::Url::parse("https://cdn.spotify.com/a.tar.gz").unwrap()
        ));
        assert!(!is_spotify_https_host(
            &reqwest::Url::parse("http://soloist-builds.spotifycdn.com/a.tar.gz").unwrap()
        ));
        assert!(!is_spotify_https_host(
            &reqwest::Url::parse("https://evil.example/a.tar.gz").unwrap()
        ));
        assert!(!is_spotify_https_host(
            &reqwest::Url::parse("https://notspotifycdn.com/a.tar.gz").unwrap()
        ));
    }

    #[tokio::test]
    #[ignore = "downloads the current desktop archives from Spotify"]
    async fn official_archives_extract() {
        let dir = tempfile::tempdir().unwrap();
        for (_, _, file) in BUILDS {
            let dest = dir.path().join(file).join("binary");
            download(file, &dest).await.unwrap();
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
