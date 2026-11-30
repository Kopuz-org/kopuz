//! The platform's own folder picker, behind one call for every button that adds
//! a folder.

use std::path::PathBuf;

pub async fn pick_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .pick_folder()
        .await
        .map(|handle| handle.path().to_path_buf())
}
