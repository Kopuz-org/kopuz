use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_play(
        &self,
        _request: Request<proto::PlayRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Play).await
    }

    pub(super) async fn rpc_pause(
        &self,
        _request: Request<proto::PauseRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Pause).await
    }

    pub(super) async fn rpc_toggle(
        &self,
        _request: Request<proto::ToggleRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Toggle).await
    }

    pub(super) async fn rpc_next(
        &self,
        _request: Request<proto::NextRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Next).await
    }

    pub(super) async fn rpc_previous(
        &self,
        _request: Request<proto::PreviousRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Previous).await
    }

    pub(super) async fn rpc_stop(
        &self,
        _request: Request<proto::StopRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Stop).await
    }

    pub(super) async fn rpc_seek(
        &self,
        request: Request<proto::Seek>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::Seek {
            position_ms: request.get_ref().position_ms,
        })
        .await
    }

    pub(super) async fn rpc_set_volume(
        &self,
        request: Request<proto::SetVolume>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::SetVolume {
            volume: request.get_ref().volume,
        })
        .await
    }

    pub(super) async fn rpc_set_speed(
        &self,
        request: Request<proto::SetSpeed>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::SetSpeed {
            speed: request.get_ref().speed,
        })
        .await
    }

    pub(super) async fn rpc_set_muted(
        &self,
        request: Request<proto::SetMuted>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::SetMuted {
            muted: request.get_ref().muted,
        })
        .await
    }

    pub(super) async fn rpc_set_mode(
        &self,
        request: Request<proto::SetMode>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.player_mutation(api::PlayerCommand::SetMode {
            shuffle: request.get_ref().shuffle,
            loop_mode: request.get_ref().r#loop.map(convert::loop_from_proto),
        })
        .await
    }

    pub(super) async fn rpc_set_version(
        &self,
        request: Request<proto::SetVersion>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        let version = convert::track_version_from_proto(request.get_ref().version)
            .ok_or_else(|| Status::invalid_argument("pass the song or the video version"))?;
        self.player_mutation(api::PlayerCommand::SetVersion { version })
            .await
    }

    pub(super) async fn rpc_get_status(
        &self,
        _request: Request<proto::GetStatusRequest>,
    ) -> Result<Response<proto::DaemonStatus>, Status> {
        Ok(Response::new(proto::DaemonStatus {
            version: env!("CARGO_PKG_VERSION").to_string(),
            uptime_secs: self.0.started.elapsed().as_secs(),
            proto_revision: proto::WIRE_REVISION,
        }))
    }

    pub(super) async fn rpc_get_update_status(
        &self,
        _request: Request<proto::GetUpdateStatusRequest>,
    ) -> Result<Response<proto::UpdateStatus>, Status> {
        let status = self.updater().ok_or_else(no_updater)?.status();
        Ok(Response::new(convert::update_status_to_proto(&status)))
    }

    pub(super) async fn rpc_check_for_update(
        &self,
        _request: Request<proto::CheckForUpdateRequest>,
    ) -> Result<Response<proto::UpdateStatus>, Status> {
        let status = self
            .updater()
            .ok_or_else(no_updater)?
            .check()
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::update_status_to_proto(&status)))
    }

    pub(super) async fn rpc_install_update(
        &self,
        request: Request<proto::InstallUpdateRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.updater()
            .ok_or_else(no_updater)?
            .install(request.get_ref().app_pid)
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_player_state(
        &self,
        _request: Request<proto::GetPlayerStateRequest>,
    ) -> Result<Response<proto::PlayerState>, Status> {
        let state = self.0.api.player_state().await.map_err(failed)?;
        Ok(Response::new(convert::player_state_to_proto(&state)))
    }

    pub(super) async fn rpc_get_queue(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::QueueWindow>, Status> {
        let page = convert::page_from_proto(Some(request.get_ref()));
        let window = self.0.api.queue_window(page).await.map_err(failed)?;
        Ok(Response::new(convert::queue_window_to_proto(&window)))
    }

    pub(super) async fn rpc_get_queue_snapshot(
        &self,
        _: Request<proto::GetQueueSnapshotRequest>,
    ) -> Result<Response<proto::QueueSnapshot>, Status> {
        let snapshot = self.0.api.queue_snapshot().await.map_err(failed)?;
        Ok(Response::new(convert::queue_snapshot_to_proto(&snapshot)))
    }

    pub(super) async fn rpc_set_queue(
        &self,
        request: Request<proto::SetQueueRequest>,
    ) -> Result<Response<proto::SetQueueResult>, Status> {
        let request = convert::set_queue_from_proto(request.get_ref())
            .ok_or_else(|| Status::invalid_argument("missing queue context"))?;
        let ack = self.0.api.set_queue(request).await.map_err(failed)?;
        Ok(Response::new(proto::SetQueueResult {
            rev: ack.rev,
            basis: convert::mix_basis_to_proto(ack.basis) as i32,
        }))
    }

    pub(super) async fn rpc_edit_queue(
        &self,
        request: Request<proto::QueueEditRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        let edit = convert::queue_edit_from_proto(request.get_ref())
            .ok_or_else(|| Status::invalid_argument("missing queue edit op"))?;
        let ack = self.0.api.queue_edit(edit).await.map_err(failed)?;
        Ok(Response::new(proto::MutationResult { rev: ack.rev }))
    }

    pub(super) async fn rpc_get_external_devices(
        &self,
        request: Request<proto::ExternalDevicesRequest>,
    ) -> Result<Response<proto::ExternalDeviceList>, Status> {
        let devices = self
            .0
            .api
            .external_devices(request.into_inner().source_id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::ExternalDeviceList {
            devices: devices
                .iter()
                .map(convert::external_device_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_get_output_devices(
        &self,
        _request: Request<proto::GetOutputDevicesRequest>,
    ) -> Result<Response<proto::OutputDeviceList>, Status> {
        let devices = self.0.api.output_devices().await.map_err(failed)?;
        Ok(Response::new(proto::OutputDeviceList {
            devices: devices
                .iter()
                .map(convert::output_device_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_open_listen_link(
        &self,
        request: Request<proto::OpenListenLinkRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .open_listen_link(request.into_inner().link)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_select_external_device(
        &self,
        request: Request<proto::SelectExternalDeviceRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .select_external_device(request.source_id, request.device_id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }
}
