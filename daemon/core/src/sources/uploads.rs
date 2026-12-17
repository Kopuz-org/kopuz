use super::*;

impl SourceService {
    pub async fn storage_quota(&self, id: &str) -> Result<api::StorageQuota, ApiError> {
        let (_, source) = self.resolve(id).await?;
        let quota = source.storage_quota().await.map_err(source_error)?;
        Ok(api::StorageQuota {
            used_bytes: quota.used_bytes,
            quota_bytes: quota.quota_bytes,
            remaining_bytes: quota.remaining_bytes,
        })
    }

    pub async fn upload_track(&self, upload: api::TrackUpload) -> Result<(), ApiError> {
        if upload.content.is_empty() || upload.content.len() > api::MAX_MUSIC_UPLOAD_BYTES {
            return Err(ApiError::invalid_input(
                "audio files must be between 1 byte and 500 MiB",
            ));
        }
        let _turn = upload_turn().await?;
        let (_, source) = self.resolve(&upload.source_id).await?;
        source
            .upload_track(upload.filename, upload.content, upload.album)
            .await
            .map_err(source_error)
    }

    pub async fn upload_album(&self, upload: api::AlbumUpload) -> Result<(), ApiError> {
        let total: usize = upload.files.iter().map(|file| file.content.len()).sum();
        if upload.files.iter().any(|file| file.content.is_empty())
            || total == 0
            || total > api::MAX_MUSIC_UPLOAD_BYTES
        {
            return Err(ApiError::invalid_input(
                "an album must be between 1 byte and 500 MiB",
            ));
        }
        let title = upload.title.trim().to_string();
        if title.is_empty() {
            return Err(ApiError::invalid_input("an album needs a title"));
        }
        let artist = upload
            .artist
            .map(|artist| artist.trim().to_string())
            .filter(|artist| !artist.is_empty());
        let files = upload
            .files
            .into_iter()
            .map(|file| server::source::UploadFile {
                filename: file.filename,
                content: file.content,
            })
            .collect();
        let _turn = upload_turn().await?;
        let (_, source) = self.resolve(&upload.source_id).await?;
        source
            .upload_album(title, artist, files)
            .await
            .map_err(source_error)
    }

    pub async fn upload_targets(&self, id: &str) -> Result<api::UploadTargets, ApiError> {
        let (_, source) = self.resolve(id).await?;
        let targets = source.upload_targets().await.map_err(source_error)?;
        Ok(api::UploadTargets {
            albums: targets
                .albums
                .into_iter()
                .map(|album| api::UploadAlbum {
                    id: album.id,
                    title: album.title,
                    artist: album.artist,
                })
                .collect(),
            new_albums: targets.new_albums,
        })
    }
}
