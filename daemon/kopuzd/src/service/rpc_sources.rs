use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_get_sources(
        &self,
        _: Request<proto::GetSourcesRequest>,
    ) -> Result<Response<proto::SourceList>, Status> {
        let sources = self.0.api.sources().await.map_err(failed)?;
        Ok(Response::new(proto::SourceList {
            sources: sources.iter().map(convert::source_info_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_get_services(
        &self,
        _: Request<proto::GetServicesRequest>,
    ) -> Result<Response<proto::ServiceList>, Status> {
        let services = self.0.api.services().await.map_err(failed)?;
        Ok(Response::new(proto::ServiceList {
            services: services
                .iter()
                .map(convert::service_info_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_select_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let info = self
            .0
            .api
            .switch_source(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_set_source_settings(
        &self,
        request: Request<proto::SetSourceSettingsRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let request = request.into_inner();
        let values = request
            .values
            .iter()
            .map(convert::field_value_from_proto)
            .collect();
        let info = self
            .0
            .api
            .set_source_settings(request.id, values)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_get_storage_quota(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::StorageQuota>, Status> {
        let quota = self
            .0
            .api
            .storage_quota(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::StorageQuota {
            used_bytes: quota.used_bytes,
            quota_bytes: quota.quota_bytes,
            remaining_bytes: quota.remaining_bytes,
        }))
    }

    pub(super) async fn rpc_upload_track(
        &self,
        request: Request<tonic::Streaming<proto::TrackUploadChunk>>,
    ) -> Result<Response<proto::Unit>, Status> {
        let mut stream = request.into_inner();
        let header = next_upload_message(&mut stream)
            .await?
            .ok_or_else(|| Status::invalid_argument("missing upload metadata"))?;
        if header.total_bytes == 0
            || header.total_bytes > api::MAX_MUSIC_UPLOAD_BYTES as u64
            || header.source_id.is_empty()
            || header.filename.is_empty()
            || !header.content.is_empty()
            || header.album.as_deref().is_some_and(str::is_empty)
        {
            return Err(Status::invalid_argument("invalid upload metadata"));
        }
        self.uploads_to(&header.source_id).await?;
        let _buffering = upload_buffer().await?;
        let mut content = Vec::new();
        while let Some(chunk) = next_upload_message(&mut stream).await? {
            if !chunk.source_id.is_empty()
                || !chunk.filename.is_empty()
                || chunk.total_bytes != 0
                || chunk.album.is_some()
                || chunk.content.is_empty()
                || chunk.content.len() > 256 * 1024
                || content.len() as u64 + chunk.content.len() as u64 > header.total_bytes
            {
                return Err(Status::invalid_argument("invalid upload chunk"));
            }
            content.extend(chunk.content);
        }
        if content.len() as u64 != header.total_bytes {
            return Err(Status::invalid_argument("incomplete upload"));
        }
        self.0
            .api
            .upload_track(api::TrackUpload {
                source_id: header.source_id,
                filename: header.filename,
                content,
                album: header.album,
            })
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_upload_album(
        &self,
        request: Request<tonic::Streaming<proto::AlbumUploadChunk>>,
    ) -> Result<Response<proto::Unit>, Status> {
        let mut stream = request.into_inner();
        let header = next_upload_message(&mut stream)
            .await?
            .ok_or_else(|| Status::invalid_argument("missing upload metadata"))?;
        if header.total_bytes == 0
            || header.total_bytes > api::MAX_MUSIC_UPLOAD_BYTES as u64
            || header.source_id.is_empty()
            || header.title.is_empty()
            || !header.filename.is_empty()
            || !header.content.is_empty()
        {
            return Err(Status::invalid_argument("invalid upload metadata"));
        }
        self.uploads_to(&header.source_id).await?;
        let _buffering = upload_buffer().await?;
        // Each file's declared size, checked against what arrives for it.
        let mut declared: Vec<u64> = Vec::new();
        let mut files: Vec<api::UploadFile> = Vec::new();
        let mut received: u64 = 0;
        while let Some(chunk) = next_upload_message(&mut stream).await? {
            if !chunk.source_id.is_empty() || !chunk.title.is_empty() || chunk.artist.is_some() {
                return Err(Status::invalid_argument("invalid upload chunk"));
            }
            if !chunk.filename.is_empty() {
                let complete = files
                    .last()
                    .zip(declared.last())
                    .is_none_or(|(file, size)| file.content.len() as u64 == *size);
                if !complete
                    || files.len() >= MAX_ALBUM_FILES
                    || chunk.filename.len() > MAX_UPLOAD_FILENAME_BYTES
                    || chunk.total_bytes == 0
                    || !chunk.content.is_empty()
                    || received.saturating_add(chunk.total_bytes) > header.total_bytes
                {
                    return Err(Status::invalid_argument("invalid upload chunk"));
                }
                received += chunk.total_bytes;
                declared.push(chunk.total_bytes);
                files.push(api::UploadFile {
                    filename: chunk.filename,
                    content: Vec::new(),
                });
                continue;
            }
            let Some((file, size)) = files.last_mut().zip(declared.last()) else {
                return Err(Status::invalid_argument("invalid upload chunk"));
            };
            if chunk.total_bytes != 0
                || chunk.content.is_empty()
                || chunk.content.len() > 256 * 1024
                || file.content.len() as u64 + chunk.content.len() as u64 > *size
            {
                return Err(Status::invalid_argument("invalid upload chunk"));
            }
            file.content.extend(chunk.content);
        }
        let held: u64 = files.iter().map(|file| file.content.len() as u64).sum();
        if held != header.total_bytes || received != header.total_bytes {
            return Err(Status::invalid_argument("incomplete upload"));
        }
        self.0
            .api
            .upload_album(api::AlbumUpload {
                source_id: header.source_id,
                title: header.title,
                artist: header.artist,
                files,
            })
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_upload_targets(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::UploadTargets>, Status> {
        let targets = self
            .0
            .api
            .upload_targets(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::UploadTargets {
            albums: targets
                .albums
                .into_iter()
                .map(|album| proto::UploadAlbum {
                    id: album.id,
                    title: album.title,
                    artist: album.artist,
                })
                .collect(),
            new_albums: targets.new_albums,
        }))
    }

    pub(super) async fn rpc_check_source_draft(
        &self,
        request: Request<proto::SourceDraft>,
    ) -> Result<Response<proto::DraftCheck>, Status> {
        let check = self
            .0
            .api
            .check_source_draft(convert::source_draft_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::draft_check_to_proto(&check)))
    }

    pub(super) async fn rpc_probe_source_draft(
        &self,
        request: Request<proto::SourceDraft>,
    ) -> Result<Response<proto::DraftProbe>, Status> {
        let probe = self
            .0
            .api
            .probe_source_draft(convert::source_draft_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::draft_probe_to_proto(&probe)))
    }

    pub(super) async fn rpc_upsert_source(
        &self,
        request: Request<proto::SourceDraft>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let info = self
            .0
            .api
            .upsert_source(convert::source_draft_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_delete_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .delete_source(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_provision_credentials(
        &self,
        request: Request<proto::CredentialProvision>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let info = self
            .0
            .api
            .provision_credentials(convert::credential_provision_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_login_source(
        &self,
        request: Request<proto::SourceLoginRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let request = request.into_inner();
        let info = self
            .0
            .api
            .login_source(api::SourceLoginRequest {
                server_id: request.server_id,
                username: request.username,
                password: request.password,
            })
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_clear_credentials(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .clear_credentials(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_authenticate_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let info = self
            .0
            .api
            .authenticate_source(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_get_browser_sessions(
        &self,
        request: Request<proto::GetBrowserSessionsRequest>,
    ) -> Result<Response<proto::BrowserSessionList>, Status> {
        let sessions = self
            .0
            .api
            .browser_sessions(request.into_inner().service)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::BrowserSessionList {
            sessions: sessions
                .into_iter()
                .map(|session| proto::BrowserSession {
                    id: session.id,
                    browser: session.browser,
                    profile: session.profile,
                    account: session.account,
                })
                .collect(),
        }))
    }

    pub(super) async fn rpc_import_browser_session(
        &self,
        request: Request<proto::ImportBrowserSessionRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let request = request.into_inner();
        let info = self
            .0
            .api
            .import_browser_session(request.id, request.session)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_browse_source(
        &self,
        request: Request<proto::BrowseSourceRequest>,
    ) -> Result<Response<proto::SourceFolderList>, Status> {
        let request = request.into_inner();
        let entries = self
            .0
            .api
            .browse_source(request.id, request.path)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::SourceFolderList {
            entries: entries
                .into_iter()
                .map(|entry| proto::SourceFolderEntry {
                    path: entry.path,
                    name: entry.name,
                })
                .collect(),
        }))
    }

    pub(super) async fn rpc_validate_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceStateResponse>, Status> {
        let state = self
            .0
            .api
            .validate_source(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::SourceStateResponse {
            state: convert::source_state_to_proto(state) as i32,
        }))
    }

    pub(super) async fn rpc_get_network_status(
        &self,
        _request: Request<proto::GetNetworkStatusRequest>,
    ) -> Result<Response<proto::NetworkStatus>, Status> {
        let status = self.0.api.network_status().await.map_err(failed)?;
        Ok(Response::new(convert::network_status_to_proto(&status)))
    }

    pub(super) async fn rpc_set_offline(
        &self,
        request: Request<proto::SetOfflineRequest>,
    ) -> Result<Response<proto::NetworkStatus>, Status> {
        let status = self
            .0
            .api
            .set_offline(request.get_ref().offline)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::network_status_to_proto(&status)))
    }

    pub(super) async fn rpc_get_source_accounts(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceAccountList>, Status> {
        let accounts = self
            .0
            .api
            .accounts(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::SourceAccountList {
            accounts: accounts
                .iter()
                .map(convert::source_account_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_test_source_connection(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::ConnectionReport>, Status> {
        let checks = self
            .0
            .api
            .test_source_connection(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::ConnectionReport {
            checks: checks
                .iter()
                .map(convert::connection_check_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_switch_source_account(
        &self,
        request: Request<proto::SwitchSourceAccountRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        let request = request.into_inner();
        let info = self
            .0
            .api
            .switch_account(request.id, request.account)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::source_info_to_proto(&info)))
    }

    pub(super) async fn rpc_can_open_browser(
        &self,
        _request: Request<proto::CanOpenBrowserRequest>,
    ) -> Result<Response<proto::BrowserAccess>, Status> {
        let available = self.0.api.can_open_browser().await.map_err(failed)?;
        Ok(Response::new(proto::BrowserAccess { available }))
    }

    pub(super) async fn rpc_get_integrations(
        &self,
        _: Request<proto::GetIntegrationsRequest>,
    ) -> Result<Response<proto::IntegrationList>, Status> {
        let integrations = self.0.api.integrations().await.map_err(failed)?;
        Ok(Response::new(proto::IntegrationList {
            integrations: integrations
                .iter()
                .map(convert::integration_info_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_set_integration_settings(
        &self,
        request: Request<proto::SetIntegrationSettingsRequest>,
    ) -> Result<Response<proto::IntegrationInfo>, Status> {
        let request = request.into_inner();
        let values = request
            .values
            .iter()
            .map(convert::field_value_from_proto)
            .collect();
        let info = self
            .0
            .api
            .set_integration_settings(request.id, values)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::integration_info_to_proto(&info)))
    }

    pub(super) async fn rpc_clear_integration(
        &self,
        request: Request<proto::IntegrationId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .clear_integration(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_integration_panels(
        &self,
        _: Request<proto::GetIntegrationPanelsRequest>,
    ) -> Result<Response<proto::IntegrationPanelList>, Status> {
        let panels = self.0.api.integration_panels().await.map_err(failed)?;
        Ok(Response::new(proto::IntegrationPanelList {
            panels: panels
                .iter()
                .map(convert::integration_panel_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_act_on_integration(
        &self,
        request: Request<proto::ActOnIntegrationRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .act_on_integration(
                request.id,
                request.section,
                request.control,
                request.value,
                request.text,
            )
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_authenticate_integration(
        &self,
        request: Request<proto::IntegrationId>,
    ) -> Result<Response<proto::IntegrationInfo>, Status> {
        let info = self
            .0
            .api
            .authenticate_integration(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::integration_info_to_proto(&info)))
    }

    pub(super) async fn rpc_get_browser_profiles(
        &self,
        _: Request<proto::GetBrowserProfilesRequest>,
    ) -> Result<Response<proto::BrowserProfileList>, Status> {
        let profiles = self.0.api.browser_profiles().await.map_err(failed)?;
        Ok(Response::new(proto::BrowserProfileList {
            profiles: profiles
                .iter()
                .map(convert::browser_profile_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_connect_integration_from_browser(
        &self,
        request: Request<proto::ConnectIntegrationFromBrowserRequest>,
    ) -> Result<Response<proto::IntegrationInfo>, Status> {
        let request = request.into_inner();
        let info = self
            .0
            .api
            .connect_integration_from_browser(request.id, request.profile)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::integration_info_to_proto(&info)))
    }
}
