use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_get_playlists(
        &self,
        _request: Request<proto::GetPlaylistsRequest>,
    ) -> Result<Response<proto::PlaylistCatalog>, Status> {
        let catalog = self.0.api.playlists().await.map_err(failed)?;
        Ok(Response::new(convert::playlist_catalog_to_proto(&catalog)))
    }

    pub(super) async fn rpc_create_playlist(
        &self,
        request: Request<proto::CreatePlaylistRequest>,
    ) -> Result<Response<proto::PlaylistId>, Status> {
        let request = request.into_inner();
        let id = self
            .0
            .api
            .create_playlist(request.name, request.keys)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::PlaylistId { id }))
    }

    pub(super) async fn rpc_import_external_playlist(
        &self,
        request: Request<proto::ImportExternalPlaylistRequest>,
    ) -> Result<Response<proto::PlaylistImport>, Status> {
        use proto::import_external_playlist_request::Source;
        let source = match request.into_inner().source {
            Some(Source::Link(link)) => api::ExternalPlaylist::Link(link),
            Some(Source::Csv(csv)) => api::ExternalPlaylist::Csv {
                name: csv.name,
                text: csv.text,
            },
            None => return Err(Status::invalid_argument("no playlist to import")),
        };
        let import = self
            .0
            .api
            .import_external_playlist(source)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::PlaylistImport {
            id: import.id,
            matched: import.matched,
            missing: import.missing,
        }))
    }

    pub(super) async fn rpc_import_playlist(
        &self,
        request: Request<proto::ImportPlaylistRequest>,
    ) -> Result<Response<proto::PlaylistImport>, Status> {
        let request = request.into_inner();
        let import = self
            .0
            .api
            .import_playlist(request.name, request.m3u, request.base_dir)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::PlaylistImport {
            id: import.id,
            matched: import.matched,
            missing: import.missing,
        }))
    }

    pub(super) async fn rpc_rename_playlist(
        &self,
        request: Request<proto::RenamePlaylistRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        let privacy = match request.privacy {
            Some(value) => Some(
                convert::playlist_privacy_from_proto(value)
                    .ok_or_else(|| failed(ApiError::invalid_input("unknown playlist privacy")))?,
            ),
            None => None,
        };
        if request.description.is_none() && privacy.is_none() {
            self.0
                .api
                .rename_playlist(request.id, request.name)
                .await
                .map_err(failed)?;
            return Ok(Response::new(proto::Unit {}));
        }
        let edit = api::PlaylistEdit {
            name: (!request.name.is_empty()).then_some(request.name),
            description: request.description,
            privacy,
        };
        self.0
            .api
            .edit_playlist(request.id, edit)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_delete_playlist(
        &self,
        request: Request<proto::PlaylistId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .delete_playlist(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_add_playlist_tracks(
        &self,
        request: Request<proto::AddPlaylistTracksRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .add_playlist_tracks(request.id, request.keys)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_remove_playlist_track(
        &self,
        request: Request<proto::RemovePlaylistTrackRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .remove_playlist_track(request.id, request.index)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_reorder_playlist(
        &self,
        request: Request<proto::ReorderPlaylistRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .reorder_playlist(
                request.id,
                api::PlaylistReorder {
                    from: request.from,
                    to: request.to,
                },
            )
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_refresh_playlist(
        &self,
        request: Request<proto::PlaylistId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .refresh_playlist(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_create_playlist_folder(
        &self,
        request: Request<proto::CreatePlaylistFolderRequest>,
    ) -> Result<Response<proto::PlaylistFolderId>, Status> {
        let id = self
            .0
            .api
            .create_playlist_folder(request.into_inner().name)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::PlaylistFolderId { id }))
    }

    pub(super) async fn rpc_rename_playlist_folder(
        &self,
        request: Request<proto::RenamePlaylistFolderRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .rename_playlist_folder(request.id, request.name)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_delete_playlist_folder(
        &self,
        request: Request<proto::PlaylistFolderId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .delete_playlist_folder(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_move_playlist(
        &self,
        request: Request<proto::MovePlaylistRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .move_playlist(request.playlist_id, request.folder_id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }
}
