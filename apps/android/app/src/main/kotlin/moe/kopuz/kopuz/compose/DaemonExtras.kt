package moe.kopuz.kopuz.compose

import com.google.protobuf.ByteString
import kopuz.v1.KopuzOuterClass as K

/** The rest of the contract: library depth, track actions, downloads, settings, plugins, integrations, Hub and Jam. */

suspend fun Daemon.stop() {
    stub.stop(K.StopRequest.getDefaultInstance())
}

suspend fun Daemon.setSpeed(speed: Float) {
    stub.setSpeed(K.SetSpeed.newBuilder().setSpeed(speed).build())
}

suspend fun Daemon.setVersion(version: K.TrackVersion) {
    stub.setVersion(K.SetVersion.newBuilder().setVersion(version).build())
}

suspend fun Daemon.status(): K.DaemonStatus = stub.getStatus(K.GetStatusRequest.getDefaultInstance())

suspend fun Daemon.album(id: String): K.AlbumInfo? =
    stub.getAlbum(K.AlbumRef.newBuilder().setId(id).build()).takeIf { it.hasAlbum() }?.album

suspend fun Daemon.artist(key: String): K.ArtistInfo = stub.getArtist(K.ArtistRequest.newBuilder().setKey(key).build()).info

suspend fun Daemon.artistAbout(key: String): K.ArtistAbout? =
    stub.getArtistInfo(K.ArtistRequest.newBuilder().setKey(key).build()).takeIf { it.hasAbout() }?.about

suspend fun Daemon.similarArtists(name: String): List<K.SimilarArtist> =
    stub.getSimilarArtists(K.SimilarArtistsRequest.newBuilder().setName(name).build()).artistsList

suspend fun Daemon.artistAlbums(key: String): List<K.AlbumInfo> = pages { offset, limit ->
    stub.getAlbums(
        K.AlbumsRequest.newBuilder().setQuery(K.AlbumQuery.newBuilder().setArtistKey(key)).setPage(page(offset, limit)).build(),
    ).let { it.albumsList to it.total }
}

suspend fun Daemon.genres(): List<String> = stub.getGenres(K.GetGenresRequest.getDefaultInstance()).genresList

suspend fun Daemon.genreTracks(genre: String): List<K.TrackInfo> = pages { offset, limit ->
    stub.getGenreTracks(K.GenreTracksRequest.newBuilder().setGenre(genre).setPage(page(offset, limit)).build())
        .let { it.itemsList to it.total }
}

suspend fun Daemon.folderTracks(prefix: String): List<K.TrackInfo> = pages { offset, limit ->
    stub.getFolderTracks(K.FolderRequest.newBuilder().setPrefix(prefix).setPage(page(offset, limit)).build())
        .let { it.itemsList to it.total }
}

suspend fun Daemon.sortedTracks(filter: K.TrackFilter): List<K.TrackInfo> = pages { offset, limit ->
    stub.getTracks(K.TracksRequest.newBuilder().setFilter(filter).setPage(page(offset, limit)).build())
        .let { it.itemsList to it.total }
}

suspend fun Daemon.searchIn(query: String, filter: String?, continuation: String?): K.SearchResults =
    stub.search(
        K.SearchRequest.newBuilder().setQuery(query).apply {
            filter?.let(::setFilter)
            continuation?.let(::setContinuation)
        }.build(),
    )

suspend fun Daemon.suggestions(query: String): List<K.SearchSuggestion> =
    stub.getSearchSuggestions(K.SearchSuggestionsRequest.newBuilder().setQuery(query).build()).suggestionsList

suspend fun Daemon.trackWebUrl(key: String): String? =
    stub.getTrackWebUrl(K.TrackWebUrlRequest.newBuilder().setKey(key).build()).takeIf { it.hasUrl() }?.url

suspend fun Daemon.albumWebUrl(id: String): String? =
    stub.getAlbumWebUrl(K.AlbumWebUrlRequest.newBuilder().setId(id).build()).takeIf { it.hasUrl() }?.url

suspend fun Daemon.refreshForYou(): K.ForYou = stub.refreshForYou(K.RefreshForYouRequest.getDefaultInstance())

suspend fun Daemon.refreshDiscoverRows(): K.DiscoverRows = stub.refreshDiscoverRows(K.RefreshDiscoverRowsRequest.getDefaultInstance())

suspend fun Daemon.catalogPage(kind: K.CatalogItemKind, id: String, continuation: String?): K.CatalogDetail =
    stub.getCatalogDetail(
        K.CatalogDetailRequest.newBuilder().setKind(kind).setId(id).apply { continuation?.let(::setContinuation) }.build(),
    )

suspend fun Daemon.listeningStats(days: Int?): K.ListeningStats =
    stub.getListeningStats(K.ListeningStatsRequest.newBuilder().apply { days?.let(::setDays) }.build())

suspend fun Daemon.listeningRecap(
    period: K.RecapPeriod,
    allSources: Boolean,
    source: String? = null,
): K.ListeningRecap =
    stub.getListeningRecap(
        K.ListeningRecapRequest.newBuilder()
            .setPeriod(period)
            .setAllSources(allSources)
            .apply { source?.let(::setSource) }
            .build(),
    )

suspend fun Daemon.listeningLog(
    allSources: Boolean,
    limit: Int = 50,
    offset: Int = 0,
    source: String? = null,
): K.ListeningLog =
    stub.getListeningLog(
        K.ListeningLogRequest.newBuilder()
            .setAllSources(allSources)
            .setLimit(limit)
            .setOffset(offset)
            .apply { source?.let(::setSource) }
            .build(),
    )

suspend fun Daemon.stats(): K.Stats = stub.getStats(K.GetStatsRequest.getDefaultInstance())

suspend fun Daemon.rate(ref: String, rating: K.Rating) {
    stub.rate(K.RateRequest.newBuilder().setItemRef(ref).setRating(rating).build())
}

suspend fun Daemon.setStars(key: String, stars: Int) {
    stub.setStarRating(K.StarRatingRequest.newBuilder().setKey(key).setStars(stars).build())
}

suspend fun Daemon.dontRecommend(key: String) {
    stub.dontRecommend(K.DontRecommendRequest.newBuilder().setKey(key).build())
}

suspend fun Daemon.removeFromHistory(token: String) {
    stub.removeFromHistory(K.RemoveFromHistoryRequest.newBuilder().setToken(token).build())
}

suspend fun Daemon.follow(ref: String, follow: Boolean) {
    stub.follow(K.FollowRequest.newBuilder().setArtistRef(ref).setFollow(follow).build())
}

suspend fun Daemon.save(ref: String, saved: Boolean) {
    stub.save(K.SaveRequest.newBuilder().setItemRef(ref).setSaved(saved).build())
}

suspend fun Daemon.updateMetadata(patch: K.TrackMetadataPatch): K.TrackInfo = stub.updateTrackMetadata(patch)

suspend fun Daemon.deleteTracks(keys: List<String>, fromDisk: Boolean) {
    stub.deleteTracks(K.DeleteTracksRequest.newBuilder().addAllKeys(keys).setFromDisk(fromDisk).build())
}

suspend fun Daemon.deleteAlbum(id: String, fromDisk: Boolean) {
    stub.deleteAlbum(K.DeleteAlbumRequest.newBuilder().setId(id).setFromDisk(fromDisk).build())
}

suspend fun Daemon.uploadArtwork(target: K.ArtworkTarget, contentType: String, bytes: ByteArray) {
    stub.uploadArtwork(
        K.ArtworkUpload.newBuilder().setTarget(target).setContentType(contentType).setBytes(ByteString.copyFrom(bytes)).build(),
    )
}

suspend fun Daemon.removeArtwork(target: K.ArtworkTarget) {
    stub.removeArtwork(target)
}

suspend fun Daemon.refreshArtistArtwork(keys: List<String>) {
    stub.refreshArtistArtwork(K.RefreshArtistArtworkRequest.newBuilder().addAllKeys(keys).build())
}

suspend fun Daemon.playlistCatalog(): K.PlaylistCatalog = stub.getPlaylists(K.GetPlaylistsRequest.getDefaultInstance())

suspend fun Daemon.reorderPlaylist(id: String, from: Int, to: Int) {
    stub.reorderPlaylist(K.ReorderPlaylistRequest.newBuilder().setId(id).setFrom(from).setTo(to).build())
}

suspend fun Daemon.refreshPlaylist(id: String) {
    stub.refreshPlaylist(K.PlaylistId.newBuilder().setId(id).build())
}

suspend fun Daemon.editPlaylist(id: String, name: String, description: String?, privacy: K.PlaylistPrivacy?) {
    stub.renamePlaylist(
        K.RenamePlaylistRequest.newBuilder().setId(id).setName(name).apply {
            description?.let(::setDescription)
            privacy?.let(::setPrivacy)
        }.build(),
    )
}

suspend fun Daemon.importM3u(name: String, m3u: String): K.PlaylistImport =
    stub.importPlaylist(K.ImportPlaylistRequest.newBuilder().setName(name).setM3U(m3u).build())

suspend fun Daemon.importLink(link: String): K.PlaylistImport =
    stub.importExternalPlaylist(K.ImportExternalPlaylistRequest.newBuilder().setLink(link).build())

suspend fun Daemon.importCsv(name: String, text: String): K.PlaylistImport = stub.importExternalPlaylist(
    K.ImportExternalPlaylistRequest.newBuilder().setCsv(K.CsvPlaylist.newBuilder().setName(name).setText(text)).build(),
)

suspend fun Daemon.createFolder(name: String): String =
    stub.createPlaylistFolder(K.CreatePlaylistFolderRequest.newBuilder().setName(name).build()).id

suspend fun Daemon.renameFolder(id: String, name: String) {
    stub.renamePlaylistFolder(K.RenamePlaylistFolderRequest.newBuilder().setId(id).setName(name).build())
}

suspend fun Daemon.deleteFolder(id: String) {
    stub.deletePlaylistFolder(K.PlaylistFolderId.newBuilder().setId(id).build())
}

suspend fun Daemon.movePlaylist(playlist: String, folder: String?) {
    stub.movePlaylist(K.MovePlaylistRequest.newBuilder().setPlaylistId(playlist).apply { folder?.let(::setFolderId) }.build())
}

suspend fun Daemon.externalDevices(source: String): List<K.ExternalDevice> =
    stub.getExternalDevices(K.ExternalDevicesRequest.newBuilder().setSourceId(source).build()).devicesList

suspend fun Daemon.selectDevice(source: String, device: String?) {
    stub.selectExternalDevice(K.SelectExternalDeviceRequest.newBuilder().setSourceId(source).apply { device?.let(::setDeviceId) }.build())
}

suspend fun Daemon.jobList(): List<K.JobStatus> = stub.getJobs(K.GetJobsRequest.getDefaultInstance()).jobsList

suspend fun Daemon.cancelJob(id: String) {
    stub.cancelJob(K.JobId.newBuilder().setId(id).build())
}

suspend fun Daemon.downloadedKeys(): List<String> = stub.getDownloads(K.GetDownloadsRequest.getDefaultInstance()).keysList

suspend fun Daemon.downloadStatuses(): List<K.DownloadItemStatus> =
    stub.getDownloadStatuses(K.GetDownloadStatusesRequest.getDefaultInstance()).itemsList

suspend fun Daemon.removeDownload(key: String) {
    stub.removeDownload(K.TrackRef.newBuilder().setKey(key).build())
}

suspend fun Daemon.searchDownloads(query: String): List<K.DownloadCandidate> =
    stub.searchDownloads(K.SearchDownloadsRequest.newBuilder().setQuery(query).build()).candidatesList

suspend fun Daemon.downloadFormats(): List<K.ChoiceOption> = stub.getDownloadFormats(K.GetDownloadFormatsRequest.getDefaultInstance()).formatsList

suspend fun Daemon.downloadUrl(url: String, format: String): String =
    stub.downloadUrl(K.DownloadUrlRequest.newBuilder().setUrl(url).setFormat(format).build()).jobId

suspend fun Daemon.downloaderSettings(): List<K.FieldSpec> =
    stub.getDownloaderSettings(K.GetDownloaderSettingsRequest.getDefaultInstance()).fieldsList

suspend fun Daemon.setDownloaderSettings(values: List<K.FieldValue>): List<K.FieldSpec> =
    stub.setDownloaderSettings(K.SetDownloaderSettingsRequest.newBuilder().addAllValues(values).build()).fieldsList

suspend fun Daemon.downloaderHistory(): List<K.DownloadHistoryEntry> =
    stub.getDownloaderHistory(K.GetDownloaderHistoryRequest.getDefaultInstance()).entriesList

suspend fun Daemon.clearDownloaderHistory() {
    stub.clearDownloaderHistory(K.ClearDownloaderHistoryRequest.getDefaultInstance())
}

suspend fun Daemon.offlineCache(): K.OfflineCacheStatus = stub.getOfflineCacheStatus(K.GetOfflineCacheStatusRequest.getDefaultInstance())

suspend fun Daemon.clearOfflineCache() {
    stub.clearOfflineCache(K.ClearOfflineCacheRequest.getDefaultInstance())
}

suspend fun Daemon.previewEqualizer(settings: K.EqualizerSettings) {
    stub.previewEqualizer(settings)
}

suspend fun Daemon.previewReplayGain(settings: K.ReplayGainSettings) {
    stub.previewReplayGain(settings)
}

suspend fun Daemon.artworkSettings(): List<K.FieldSpec> = stub.getArtworkSettings(K.GetArtworkSettingsRequest.getDefaultInstance()).fieldsList

suspend fun Daemon.setArtworkSettings(values: List<K.FieldValue>): List<K.FieldSpec> =
    stub.setArtworkSettings(K.SetArtworkSettingsRequest.newBuilder().addAllValues(values).build()).fieldsList

suspend fun Daemon.validateRegistry(url: String): Int =
    stub.validateRadioRegistry(K.ValidateRadioRegistryRequest.newBuilder().setUrl(url).build()).stations

suspend fun Daemon.communityThemes(): K.ThemeCatalog = stub.getCommunityThemes(K.GetCommunityThemesRequest.getDefaultInstance())

suspend fun Daemon.setSourceSettings(id: String, values: List<K.FieldValue>): K.SourceInfo =
    stub.setSourceSettings(K.SetSourceSettingsRequest.newBuilder().setId(id).addAllValues(values).build())

suspend fun Daemon.probeDraft(draft: K.SourceDraft): K.DraftProbe = stub.probeSourceDraft(draft)

suspend fun Daemon.testConnection(id: String): List<K.ConnectionCheck> =
    stub.testSourceConnection(K.SourceId.newBuilder().setId(id).build()).checksList

suspend fun Daemon.validateSource(id: String): K.SourceState = stub.validateSource(K.SourceId.newBuilder().setId(id).build()).state

suspend fun Daemon.storageQuota(id: String): K.StorageQuota = stub.getStorageQuota(K.SourceId.newBuilder().setId(id).build())

suspend fun Daemon.accounts(id: String): List<K.SourceAccount> = stub.getSourceAccounts(K.SourceId.newBuilder().setId(id).build()).accountsList

suspend fun Daemon.switchAccount(id: String, account: String?): K.SourceInfo =
    stub.switchSourceAccount(K.SwitchSourceAccountRequest.newBuilder().setId(id).apply { account?.let(::setAccount) }.build())

suspend fun Daemon.plugins(): K.PluginCatalog = stub.getPlugins(K.GetPluginsRequest.getDefaultInstance())

suspend fun Daemon.installPlugin(id: String, network: List<String>): K.PluginInfo =
    stub.installPlugin(K.InstallPluginRequest.newBuilder().setId(id).addAllNetwork(network).build())

suspend fun Daemon.uninstallPlugin(id: String) {
    stub.uninstallPlugin(K.PluginId.newBuilder().setId(id).build())
}

suspend fun Daemon.pluginActions(): List<K.PluginAction> = stub.getPluginActions(K.GetPluginActionsRequest.getDefaultInstance()).actionsList

suspend fun Daemon.runPluginAction(request: K.RunPluginActionRequest): String? =
    stub.runPluginAction(request).takeIf { it.hasMessage() }?.message

suspend fun Daemon.pluginPanels(): List<K.PluginPanel> = stub.getPluginPanels(K.GetPluginPanelsRequest.getDefaultInstance()).panelsList

suspend fun Daemon.renderPanel(request: K.RenderPluginPanelRequest): List<K.PanelBlock> = stub.renderPluginPanel(request).blocksList

suspend fun Daemon.integrations(): List<K.IntegrationInfo> = stub.getIntegrations(K.GetIntegrationsRequest.getDefaultInstance()).integrationsList

suspend fun Daemon.setIntegrationSettings(id: String, values: List<K.FieldValue>): K.IntegrationInfo =
    stub.setIntegrationSettings(K.SetIntegrationSettingsRequest.newBuilder().setId(id).addAllValues(values).build())

suspend fun Daemon.clearIntegration(id: String) {
    stub.clearIntegration(K.IntegrationId.newBuilder().setId(id).build())
}

suspend fun Daemon.authenticateIntegration(id: String): K.IntegrationInfo =
    stub.authenticateIntegration(K.IntegrationId.newBuilder().setId(id).build())

suspend fun Daemon.integrationPanels(): List<K.IntegrationPanel> =
    stub.getIntegrationPanels(K.GetIntegrationPanelsRequest.getDefaultInstance()).panelsList

suspend fun Daemon.actOnIntegration(id: String, section: String, control: String, value: Float, text: String) {
    stub.actOnIntegration(
        K.ActOnIntegrationRequest.newBuilder().setId(id).setSection(section).setControl(control).setValue(value).setText(text).build(),
    )
}

suspend fun Daemon.hubStatus(): K.HubStatus = stub.getHubStatus(K.GetHubStatusRequest.getDefaultInstance())

suspend fun Daemon.hubLogin(email: String, password: String): K.HubAuthResult =
    stub.hubLogin(K.HubLoginRequest.newBuilder().setEmail(email).setPassword(password).build())

suspend fun Daemon.hubRegister(email: String, password: String, name: String): K.HubAuthResult =
    stub.hubRegister(K.HubRegisterRequest.newBuilder().setEmail(email).setPassword(password).setDisplayName(name).build())

suspend fun Daemon.hubLogout() {
    stub.hubLogout(K.HubLogoutRequest.getDefaultInstance())
}

suspend fun Daemon.hubDevices(): List<K.HubDeviceInfo> = stub.hubListDevices(K.HubListDevicesRequest.getDefaultInstance()).devicesList

suspend fun Daemon.hubRevoke(device: String) {
    stub.hubRevokeDevice(K.HubRevokeDeviceRequest.newBuilder().setDeviceId(device).build())
}

suspend fun Daemon.hubSyncStatus(): K.HubSyncStatus = stub.getHubSyncStatus(K.GetHubSyncStatusRequest.getDefaultInstance())

suspend fun Daemon.hubSyncNow(): K.HubSyncStatus = stub.hubSyncNow(K.HubSyncNowRequest.getDefaultInstance())

suspend fun Daemon.hubAccountKeyStatus(): K.HubAccountKeyStatus =
    stub.getHubAccountKeyStatus(K.GetHubAccountKeyStatusRequest.getDefaultInstance())

suspend fun Daemon.hubCreateAccountKey(): K.HubAccountKeyStatus =
    stub.createHubAccountKey(K.CreateHubAccountKeyRequest.getDefaultInstance())

suspend fun Daemon.hubImportAccountKey(code: String): K.HubAccountKeyStatus =
    stub.importHubAccountKey(K.ImportHubAccountKeyRequest.newBuilder().setRecoveryCode(code).build())

suspend fun Daemon.hubExportAccountKey(): String =
    stub.exportHubAccountKey(K.ExportHubAccountKeyRequest.getDefaultInstance()).recoveryCode

suspend fun Daemon.jamStatus(): K.JamStatus = stub.getJamStatus(K.GetJamStatusRequest.getDefaultInstance())

suspend fun Daemon.jamCreate(name: String, policy: K.JamControlPolicy, seed: Boolean): K.JamRoomState =
    stub.jamCreate(K.JamCreateRequest.newBuilder().setName(name).setPolicy(policy).setSeedCurrentQueue(seed).build())

suspend fun Daemon.jamJoin(code: String): K.JamRoomState = stub.jamJoin(K.JamJoinRequest.newBuilder().setInviteCode(code).build())

suspend fun Daemon.jamLeave() {
    stub.jamLeave(K.JamLeaveRequest.getDefaultInstance())
}

suspend fun Daemon.jamEnqueue(keys: List<String>, next: Boolean) {
    stub.jamEnqueue(K.JamEnqueueRequest.newBuilder().addAllTrackKeys(keys).setPlayNext(next).build())
}

suspend fun Daemon.openListenLink(link: String) {
    stub.openListenLink(K.OpenListenLinkRequest.newBuilder().setLink(link).build())
}

suspend fun Daemon.importListeningHistory(path: String): Long =
    stub.importListeningHistory(K.ImportListeningHistoryRequest.newBuilder().setPath(path).build()).imported
