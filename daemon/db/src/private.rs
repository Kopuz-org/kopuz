//! Keeps the database, which holds service credentials in plain text, and its copies readable by their owner only.

use std::path::Path;

/// Create the database at `path` if it is missing, and close it, its sidecars and its backups to everyone but the owner.
#[cfg(unix)]
pub(crate) fn restrict(path: &Path) {
    use std::os::unix::fs::OpenOptionsExt;

    // SQLite gives a new `-wal` or `-shm` the mode of the database itself.
    let created = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path);
    if let Err(error) = created {
        tracing::debug!(%error, path = %path.display(), "the database file could not be opened for writing");
    }
    restrict_file(path);
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let dir = match dir.as_os_str().is_empty() {
        true => Path::new("."),
        false => dir,
    };
    let name = name.to_string_lossy();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let beside = entry.file_name();
        let beside = beside.to_string_lossy();
        // The JSON settings of old versions held the credentials too.
        if beside.starts_with(&*name) || beside.starts_with("config.json.bak") {
            restrict_file(&entry.path());
        }
    }
}

#[cfg(unix)]
fn restrict_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if !meta.is_file() || meta.permissions().mode() & 0o077 == 0 {
        return;
    }
    if let Err(error) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        tracing::warn!(%error, path = %path.display(), "other users may be able to read this file");
    }
}

#[cfg(not(unix))]
pub(crate) fn restrict(_path: &Path) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).expect("file").permissions().mode() & 0o777
    }

    fn write_open(path: &Path) {
        std::fs::write(path, "").expect("write");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    }

    #[tokio::test]
    async fn a_new_database_and_its_sidecars_are_private() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("kopuz.db");
        let _db = crate::init(&path).await.expect("db");
        for name in ["kopuz.db", "kopuz.db-wal", "kopuz.db-shm"] {
            assert_eq!(mode(&dir.path().join(name)), 0o600, "{name}");
        }

        let copy = dir.path().join("copy.db");
        crate::snapshot(&path, &copy).await.expect("snapshot");
        assert_eq!(mode(&copy), 0o600);
    }

    #[tokio::test]
    async fn an_older_database_and_its_backups_are_closed_on_open() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("kopuz.db");
        let private = [
            path.clone(),
            dir.path().join("kopuz.db.pre-20260709000000.bak"),
            dir.path().join("config.json.bak"),
        ];
        let settings = dir.path().join("settings.toml");
        for file in private.iter().chain([&settings]) {
            write_open(file);
        }
        let _db = crate::init(&path).await.expect("db");
        for file in &private {
            assert_eq!(mode(file), 0o600, "{}", file.display());
        }
        assert_eq!(mode(&settings), 0o644);
    }
}
