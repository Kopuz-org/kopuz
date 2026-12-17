use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_get_plugins(
        &self,
        _request: Request<proto::GetPluginsRequest>,
    ) -> Result<Response<proto::PluginCatalog>, Status> {
        let catalog = self.0.api.plugins().await.map_err(failed)?;
        Ok(Response::new(convert::plugin_catalog_to_proto(&catalog)))
    }

    pub(super) async fn rpc_install_plugin(
        &self,
        request: Request<proto::InstallPluginRequest>,
    ) -> Result<Response<proto::PluginInfo>, Status> {
        if over_tcp(&request) {
            return Err(not_from_here());
        }
        let request = request.into_inner();
        let info = self
            .0
            .api
            .install_plugin(request.id, request.network)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::plugin_info_to_proto(&info)))
    }

    pub(super) async fn rpc_uninstall_plugin(
        &self,
        request: Request<proto::PluginId>,
    ) -> Result<Response<proto::Unit>, Status> {
        if over_tcp(&request) {
            return Err(not_from_here());
        }
        self.0
            .api
            .uninstall_plugin(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_plugin_actions(
        &self,
        _request: Request<proto::GetPluginActionsRequest>,
    ) -> Result<Response<proto::PluginActionList>, Status> {
        let actions = self.0.api.plugin_actions().await.map_err(failed)?;
        Ok(Response::new(convert::plugin_actions_to_proto(&actions)))
    }

    pub(super) async fn rpc_run_plugin_action(
        &self,
        request: Request<proto::RunPluginActionRequest>,
    ) -> Result<Response<proto::PluginActionAnswer>, Status> {
        let (plugin, id, target, input) =
            convert::run_plugin_action_from_proto(request.into_inner());
        let message = self
            .0
            .api
            .run_plugin_action(plugin, id, target, input)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::PluginActionAnswer { message }))
    }

    pub(super) async fn rpc_get_plugin_panels(
        &self,
        _request: Request<proto::GetPluginPanelsRequest>,
    ) -> Result<Response<proto::PluginPanelList>, Status> {
        let panels = self.0.api.plugin_panels().await.map_err(failed)?;
        Ok(Response::new(convert::plugin_panels_to_proto(&panels)))
    }

    pub(super) async fn rpc_get_community_themes(
        &self,
        _request: Request<proto::GetCommunityThemesRequest>,
    ) -> Result<Response<proto::ThemeCatalog>, Status> {
        let catalog = self.0.api.community_themes().await.map_err(failed)?;
        Ok(Response::new(convert::theme_catalog_to_proto(&catalog)))
    }

    pub(super) async fn rpc_submit_community_theme(
        &self,
        request: Request<proto::ThemeSubmission>,
    ) -> Result<Response<proto::CommunityTheme>, Status> {
        let submission = convert::theme_submission_from_proto(request.get_ref());
        let theme = self
            .0
            .api
            .submit_community_theme(submission)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::community_theme_to_proto(&theme)))
    }

    pub(super) async fn rpc_render_plugin_panel(
        &self,
        request: Request<proto::RenderPluginPanelRequest>,
    ) -> Result<Response<proto::PanelBlockList>, Status> {
        let (plugin, id, target) = convert::render_plugin_panel_from_proto(request.into_inner())
            .ok_or_else(|| {
                Status::invalid_argument("a panel is drawn for an album, an artist or a track")
            })?;
        let blocks = self
            .0
            .api
            .render_plugin_panel(plugin, id, target)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::panel_blocks_to_proto(&blocks)))
    }
}
