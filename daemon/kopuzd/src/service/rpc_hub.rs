use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_get_hub_status(
        &self,
        _: Request<proto::GetHubStatusRequest>,
    ) -> Result<Response<proto::HubStatus>, Status> {
        let status = self.0.api.hub_status().await.map_err(failed)?;
        Ok(Response::new(convert::hub_status_to_proto(&status)))
    }

    pub(super) async fn rpc_hub_register(
        &self,
        request: Request<proto::HubRegisterRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        let request = request.into_inner();
        let result = self
            .0
            .api
            .hub_register(request.email, request.password, request.display_name)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_auth_result_to_proto(&result)))
    }

    pub(super) async fn rpc_hub_login(
        &self,
        request: Request<proto::HubLoginRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        let request = request.into_inner();
        let result = self
            .0
            .api
            .hub_login(request.email, request.password)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_auth_result_to_proto(&result)))
    }

    pub(super) async fn rpc_hub_oauth_login(
        &self,
        request: Request<proto::HubOauthLoginRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        let provider = convert::hub_oauth_provider_from_proto(request.into_inner().provider)
            .ok_or_else(|| failed(ApiError::invalid_input("unknown OAuth provider")))?;
        let result = self.0.api.hub_oauth_login(provider).await.map_err(failed)?;
        Ok(Response::new(convert::hub_auth_result_to_proto(&result)))
    }

    pub(super) async fn rpc_hub_begin_oauth(
        &self,
        request: Request<proto::HubBeginOauthRequest>,
    ) -> Result<Response<proto::HubOauthStart>, Status> {
        let request = request.into_inner();
        let provider = convert::hub_oauth_provider_from_proto(request.provider)
            .ok_or_else(|| failed(ApiError::invalid_input("unknown OAuth provider")))?;
        let start = self
            .0
            .api
            .hub_begin_oauth(provider, request.redirect_uri, request.code_challenge)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_oauth_start_to_proto(&start)))
    }

    pub(super) async fn rpc_hub_complete_oauth(
        &self,
        request: Request<proto::HubCompleteOauthRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        let request = convert::hub_oauth_complete_from_proto(&request.into_inner())
            .ok_or_else(|| failed(ApiError::invalid_input("unknown OAuth provider")))?;
        let result = self
            .0
            .api
            .hub_complete_oauth(request)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_auth_result_to_proto(&result)))
    }

    pub(super) async fn rpc_hub_begin_passkey_registration(
        &self,
        request: Request<proto::HubBeginPasskeyRegistrationRequest>,
    ) -> Result<Response<proto::HubPasskeyChallenge>, Status> {
        let challenge = self
            .0
            .api
            .hub_begin_passkey_registration(request.into_inner().passkey_name)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_passkey_challenge_to_proto(
            &challenge,
        )))
    }

    pub(super) async fn rpc_hub_finish_passkey_registration(
        &self,
        request: Request<proto::HubFinishPasskeyRegistrationRequest>,
    ) -> Result<Response<proto::HubPasskeyInfo>, Status> {
        let request = request.into_inner();
        let info = self
            .0
            .api
            .hub_finish_passkey_registration(
                request.challenge_id,
                request.passkey_name,
                request.credential_json,
            )
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_passkey_info_to_proto(&info)))
    }

    pub(super) async fn rpc_hub_begin_passkey_login(
        &self,
        request: Request<proto::HubBeginPasskeyLoginRequest>,
    ) -> Result<Response<proto::HubPasskeyChallenge>, Status> {
        let challenge = self
            .0
            .api
            .hub_begin_passkey_login(request.into_inner().email)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_passkey_challenge_to_proto(
            &challenge,
        )))
    }

    pub(super) async fn rpc_hub_finish_passkey_login(
        &self,
        request: Request<proto::HubFinishPasskeyLoginRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        let request = request.into_inner();
        let result = self
            .0
            .api
            .hub_finish_passkey_login(request.challenge_id, request.credential_json)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_auth_result_to_proto(&result)))
    }

    pub(super) async fn rpc_hub_list_passkeys(
        &self,
        _: Request<proto::HubListPasskeysRequest>,
    ) -> Result<Response<proto::HubPasskeyList>, Status> {
        let passkeys = self.0.api.hub_list_passkeys().await.map_err(failed)?;
        Ok(Response::new(proto::HubPasskeyList {
            passkeys: passkeys
                .iter()
                .map(convert::hub_passkey_info_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_hub_delete_passkey(
        &self,
        request: Request<proto::HubDeletePasskeyRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .hub_delete_passkey(request.into_inner().passkey_id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_hub_logout(
        &self,
        _: Request<proto::HubLogoutRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0.api.hub_logout().await.map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_hub_list_devices(
        &self,
        _: Request<proto::HubListDevicesRequest>,
    ) -> Result<Response<proto::HubDeviceList>, Status> {
        let devices = self.0.api.hub_list_devices().await.map_err(failed)?;
        Ok(Response::new(proto::HubDeviceList {
            devices: devices
                .iter()
                .map(convert::hub_device_info_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_hub_revoke_device(
        &self,
        request: Request<proto::HubRevokeDeviceRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .hub_revoke_device(request.into_inner().device_id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_jam_status(
        &self,
        _request: Request<proto::GetJamStatusRequest>,
    ) -> Result<Response<proto::JamStatus>, Status> {
        let status = self.0.api.jam_status().await.map_err(failed)?;
        Ok(Response::new(convert::jam_status_to_proto(&status)))
    }

    pub(super) async fn rpc_jam_create(
        &self,
        request: Request<proto::JamCreateRequest>,
    ) -> Result<Response<proto::JamRoomState>, Status> {
        let req = request.into_inner();
        let policy = convert::jam_policy_from_proto(req.policy);
        let room = self
            .0
            .api
            .jam_create(req.name, policy, req.seed_current_queue)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::jam_room_to_proto(&room)))
    }

    pub(super) async fn rpc_jam_join(
        &self,
        request: Request<proto::JamJoinRequest>,
    ) -> Result<Response<proto::JamRoomState>, Status> {
        let room = self
            .0
            .api
            .jam_join(request.into_inner().invite_code)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::jam_room_to_proto(&room)))
    }

    pub(super) async fn rpc_jam_leave(
        &self,
        _request: Request<proto::JamLeaveRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0.api.jam_leave().await.map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_jam_set_playback(
        &self,
        request: Request<proto::JamSetPlaybackRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let req = request.into_inner();
        self.0
            .api
            .jam_set_playback(req.current_index, req.playing, req.position_ms)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_jam_enqueue(
        &self,
        request: Request<proto::JamEnqueueRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let req = request.into_inner();
        self.0
            .api
            .jam_enqueue(req.track_keys, req.play_next)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_jam_remove_track(
        &self,
        request: Request<proto::JamRemoveTrackRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .jam_remove_track(request.into_inner().entry_id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_hub_sync_status(
        &self,
        _request: Request<proto::GetHubSyncStatusRequest>,
    ) -> Result<Response<proto::HubSyncStatus>, Status> {
        let status = self.0.api.hub_sync_status().await.map_err(failed)?;
        Ok(Response::new(convert::hub_sync_status_to_proto(&status)))
    }

    pub(super) async fn rpc_hub_sync_now(
        &self,
        _request: Request<proto::HubSyncNowRequest>,
    ) -> Result<Response<proto::HubSyncStatus>, Status> {
        let status = self.0.api.hub_sync_now().await.map_err(failed)?;
        Ok(Response::new(convert::hub_sync_status_to_proto(&status)))
    }

    pub(super) async fn rpc_get_hub_account_key_status(
        &self,
        _request: Request<proto::GetHubAccountKeyStatusRequest>,
    ) -> Result<Response<proto::HubAccountKeyStatus>, Status> {
        let status = self.0.api.hub_account_key_status().await.map_err(failed)?;
        Ok(Response::new(convert::hub_account_key_status_to_proto(
            &status,
        )))
    }

    pub(super) async fn rpc_create_hub_account_key(
        &self,
        _request: Request<proto::CreateHubAccountKeyRequest>,
    ) -> Result<Response<proto::HubAccountKeyStatus>, Status> {
        let status = self.0.api.hub_create_account_key().await.map_err(failed)?;
        Ok(Response::new(convert::hub_account_key_status_to_proto(
            &status,
        )))
    }

    pub(super) async fn rpc_import_hub_account_key(
        &self,
        request: Request<proto::ImportHubAccountKeyRequest>,
    ) -> Result<Response<proto::HubAccountKeyStatus>, Status> {
        let code = request.into_inner().recovery_code;
        let status = self
            .0
            .api
            .hub_import_account_key(code)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::hub_account_key_status_to_proto(
            &status,
        )))
    }

    pub(super) async fn rpc_export_hub_account_key(
        &self,
        _request: Request<proto::ExportHubAccountKeyRequest>,
    ) -> Result<Response<proto::HubRecoveryCode>, Status> {
        let recovery_code = self.0.api.hub_export_account_key().await.map_err(failed)?;
        Ok(Response::new(proto::HubRecoveryCode { recovery_code }))
    }
}
