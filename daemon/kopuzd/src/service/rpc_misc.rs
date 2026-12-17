use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_subscribe(
        &self,
        _request: Request<proto::SubscribeRequest>,
    ) -> Result<Response<<Self as Kopuz>::SubscribeStream>, Status> {
        let live = self.0.session.subscribe();
        let subscription = EventSubscription {
            greeting: Some(resync_message()),
            live,
            _client: self.0.clients.join(),
        };
        let stream = futures_util::stream::unfold(subscription, |subscription| subscription.next());
        Ok(Response::new(Box::pin(stream)))
    }

    pub(super) async fn rpc_get_jobs(
        &self,
        _request: Request<proto::GetJobsRequest>,
    ) -> Result<Response<proto::JobList>, Status> {
        let jobs = self.0.api.jobs().await.map_err(failed)?;
        Ok(Response::new(proto::JobList {
            jobs: jobs.iter().map(convert::job_status_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_get_downloads(
        &self,
        _request: Request<proto::GetDownloadsRequest>,
    ) -> Result<Response<proto::DownloadList>, Status> {
        let keys = self.0.api.downloads().await.map_err(failed)?;
        Ok(Response::new(proto::DownloadList { keys }))
    }

    pub(super) async fn rpc_get_config(
        &self,
        _request: Request<proto::GetConfigRequest>,
    ) -> Result<Response<proto::ConfigView>, Status> {
        let view = self.0.api.config().await.map_err(failed)?;
        Ok(Response::new(convert::config_view_to_proto(&view)))
    }

    pub(super) async fn rpc_start_job(
        &self,
        request: Request<proto::StartJobRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        let kind = convert::job_kind_from_proto(request.get_ref().kind);
        let job = self.0.api.start_job(kind).await.map_err(failed)?;
        Ok(Response::new(proto::JobRef { job_id: job.job_id }))
    }

    pub(super) async fn rpc_cancel_job(
        &self,
        request: Request<proto::JobId>,
    ) -> Result<Response<proto::CancelJobResponse>, Status> {
        self.0
            .api
            .cancel_job(request.get_ref().id.clone())
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::CancelJobResponse {}))
    }

    pub(super) async fn rpc_rip_audio(
        &self,
        request: Request<proto::RipAudioRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        let request = request.into_inner();
        let job = self
            .0
            .api
            .rip_audio(request.keys, request.output_dir)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::JobRef { job_id: job.job_id }))
    }

    pub(super) async fn rpc_start_downloads(
        &self,
        request: Request<proto::DownloadRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        let job = self
            .0
            .api
            .download(request.get_ref().keys.clone())
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::JobRef { job_id: job.job_id }))
    }

    pub(super) async fn rpc_download_url(
        &self,
        request: Request<proto::DownloadUrlRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        let request = request.into_inner();
        let job = self
            .0
            .api
            .download_url(request.url, request.format)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::JobRef { job_id: job.job_id }))
    }

    pub(super) async fn rpc_search_downloads(
        &self,
        request: Request<proto::SearchDownloadsRequest>,
    ) -> Result<Response<proto::DownloadCandidates>, Status> {
        let candidates = self
            .0
            .api
            .search_downloads(request.into_inner().query)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::DownloadCandidates {
            candidates: candidates
                .iter()
                .map(convert::download_candidate_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_get_download_formats(
        &self,
        _: Request<proto::GetDownloadFormatsRequest>,
    ) -> Result<Response<proto::DownloadFormats>, Status> {
        let formats = self.0.api.download_formats().await.map_err(failed)?;
        Ok(Response::new(proto::DownloadFormats {
            formats: formats
                .iter()
                .map(convert::choice_option_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_get_artwork_settings(
        &self,
        _: Request<proto::GetArtworkSettingsRequest>,
    ) -> Result<Response<proto::ArtworkSettings>, Status> {
        let fields = self.0.api.artwork_settings().await.map_err(failed)?;
        Ok(Response::new(proto::ArtworkSettings {
            fields: fields.iter().map(convert::field_spec_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_set_artwork_settings(
        &self,
        request: Request<proto::SetArtworkSettingsRequest>,
    ) -> Result<Response<proto::ArtworkSettings>, Status> {
        let values = request
            .into_inner()
            .values
            .iter()
            .map(convert::field_value_from_proto)
            .collect();
        let fields = self
            .0
            .api
            .set_artwork_settings(values)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::ArtworkSettings {
            fields: fields.iter().map(convert::field_spec_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_get_downloader_settings(
        &self,
        _: Request<proto::GetDownloaderSettingsRequest>,
    ) -> Result<Response<proto::DownloaderSettings>, Status> {
        let fields = self.0.api.downloader_settings().await.map_err(failed)?;
        Ok(Response::new(proto::DownloaderSettings {
            fields: fields.iter().map(convert::field_spec_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_set_downloader_settings(
        &self,
        request: Request<proto::SetDownloaderSettingsRequest>,
    ) -> Result<Response<proto::DownloaderSettings>, Status> {
        let values = request
            .into_inner()
            .values
            .iter()
            .map(convert::field_value_from_proto)
            .collect();
        let fields = self
            .0
            .api
            .set_downloader_settings(values)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::DownloaderSettings {
            fields: fields.iter().map(convert::field_spec_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_get_downloader_history(
        &self,
        _: Request<proto::GetDownloaderHistoryRequest>,
    ) -> Result<Response<proto::DownloadHistory>, Status> {
        let entries = self.0.api.downloader_history().await.map_err(failed)?;
        Ok(Response::new(proto::DownloadHistory {
            entries: entries
                .iter()
                .map(convert::download_history_entry_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_clear_downloader_history(
        &self,
        _: Request<proto::ClearDownloaderHistoryRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .clear_downloader_history()
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_download_statuses(
        &self,
        _: Request<proto::GetDownloadStatusesRequest>,
    ) -> Result<Response<proto::DownloadStatusList>, Status> {
        let items = self.0.api.download_statuses().await.map_err(failed)?;
        Ok(Response::new(proto::DownloadStatusList {
            items: items
                .iter()
                .map(convert::download_status_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_remove_download(
        &self,
        request: Request<proto::TrackRef>,
    ) -> Result<Response<proto::RemoveDownloadResponse>, Status> {
        self.0
            .api
            .remove_download(request.get_ref().key.clone())
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::RemoveDownloadResponse {}))
    }

    pub(super) async fn rpc_get_offline_cache_status(
        &self,
        _: Request<proto::GetOfflineCacheStatusRequest>,
    ) -> Result<Response<proto::OfflineCacheStatus>, Status> {
        let status = self.0.api.offline_cache_status().await.map_err(failed)?;
        Ok(Response::new(convert::offline_cache_status_to_proto(
            &status,
        )))
    }

    pub(super) async fn rpc_clear_offline_cache(
        &self,
        _: Request<proto::ClearOfflineCacheRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0.api.clear_offline_cache().await.map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    /// An edit this build cannot read is answered invalid in its place; the readable ones still apply.
    pub(super) async fn rpc_edit_config(
        &self,
        request: Request<proto::EditConfigRequest>,
    ) -> Result<Response<proto::EditReport>, Status> {
        let decoded: Vec<Option<config::SettingsEdit>> = request
            .get_ref()
            .edits
            .iter()
            .map(convert::config_edit_from_proto)
            .collect();
        let report = self
            .0
            .api
            .edit_config(decoded.iter().flatten().cloned().collect())
            .await
            .map_err(failed)?;
        let mut applied = report.outcomes.into_iter();
        let outcomes = decoded
            .iter()
            .map(|edit| match edit {
                Some(_) => applied.next().unwrap_or(api::EditOutcome::Invalid {
                    reason: "the daemon answered fewer edits than it was sent".into(),
                }),
                None => api::EditOutcome::Invalid {
                    reason: "an edit this daemon cannot read".into(),
                },
            })
            .collect();
        Ok(Response::new(convert::edit_report_to_proto(
            &api::EditReport {
                outcomes,
                view: report.view,
            },
        )))
    }

    pub(super) async fn rpc_get_frontend_prefs(
        &self,
        request: Request<proto::GetFrontendPrefsRequest>,
    ) -> Result<Response<proto::FrontendPrefsList>, Status> {
        let prefs = self
            .0
            .api
            .frontend_prefs(request.into_inner().frontend)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::FrontendPrefsList {
            prefs: prefs.iter().map(convert::frontend_pref_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_set_frontend_prefs(
        &self,
        request: Request<proto::SetFrontendPrefsRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        let entries = request
            .entries
            .iter()
            .map(convert::pref_entry_from_proto)
            .collect();
        self.0
            .api
            .set_frontend_prefs(request.frontend, entries)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_preview_equalizer(
        &self,
        request: Request<proto::EqualizerSettings>,
    ) -> Result<Response<proto::Unit>, Status> {
        let equalizer = convert::equalizer_from_proto(Some(request.get_ref()));
        self.0
            .api
            .preview_equalizer(equalizer)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_preview_replay_gain(
        &self,
        request: Request<proto::ReplayGainSettings>,
    ) -> Result<Response<proto::Unit>, Status> {
        let replay_gain = convert::replay_gain_from_proto(Some(request.get_ref()));
        self.0
            .api
            .preview_replay_gain(replay_gain)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }
}
