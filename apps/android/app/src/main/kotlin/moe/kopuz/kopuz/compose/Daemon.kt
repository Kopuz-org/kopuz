package moe.kopuz.kopuz.compose

import android.net.LocalSocketAddress
import com.google.protobuf.ByteString
import io.grpc.ManagedChannel
import io.grpc.StatusException
import io.grpc.android.UdsChannelBuilder
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.fold
import kotlinx.coroutines.flow.map
import kopuz.v1.KopuzGrpcKt
import kopuz.v1.KopuzOuterClass.AddPlaylistTracksRequest
import kopuz.v1.KopuzOuterClass.ArtworkTarget
import kopuz.v1.KopuzOuterClass.CatalogDetail
import kopuz.v1.KopuzOuterClass.CatalogDetailRequest
import kopuz.v1.KopuzOuterClass.CatalogItemKind
import kopuz.v1.KopuzOuterClass.CatalogPage
import kopuz.v1.KopuzOuterClass.CatalogRequest
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.ConfigView
import kopuz.v1.KopuzOuterClass.CreatePlaylistRequest
import kopuz.v1.KopuzOuterClass.DiscoverRows
import kopuz.v1.KopuzOuterClass.DownloadRequest
import kopuz.v1.KopuzOuterClass.DraftCheck
import kopuz.v1.KopuzOuterClass.EditConfigRequest
import kopuz.v1.KopuzOuterClass.EditReport
import kopuz.v1.KopuzOuterClass.ForYou
import kopuz.v1.KopuzOuterClass.GetConfigRequest
import kopuz.v1.KopuzOuterClass.GetDiscoverRowsRequest
import kopuz.v1.KopuzOuterClass.GetForYouRequest
import kopuz.v1.KopuzOuterClass.GetNetworkStatusRequest
import kopuz.v1.KopuzOuterClass.GetRadioStationsRequest
import kopuz.v1.KopuzOuterClass.GetServicesRequest
import kopuz.v1.KopuzOuterClass.GetSourcesRequest
import kopuz.v1.KopuzOuterClass.Lyrics
import kopuz.v1.KopuzOuterClass.NetworkStatus
import kopuz.v1.KopuzOuterClass.PinRadioStationRequest
import kopuz.v1.KopuzOuterClass.PlaylistId
import kopuz.v1.KopuzOuterClass.RadioStationInfo
import kopuz.v1.KopuzOuterClass.RemovePlaylistTrackRequest
import kopuz.v1.KopuzOuterClass.RenamePlaylistRequest
import kopuz.v1.KopuzOuterClass.SearchRadioRequest
import kopuz.v1.KopuzOuterClass.ServiceInfo
import kopuz.v1.KopuzOuterClass.SetOfflineRequest
import kopuz.v1.KopuzOuterClass.SourceDraft
import kopuz.v1.KopuzOuterClass.SourceId
import kopuz.v1.KopuzOuterClass.SourceInfo
import kopuz.v1.KopuzOuterClass.SourceLoginRequest
import kopuz.v1.KopuzOuterClass.TrackRef
import kopuz.v1.KopuzOuterClass.AlbumInfo
import kopuz.v1.KopuzOuterClass.AlbumQuery
import kopuz.v1.KopuzOuterClass.AlbumTracksRequest
import kopuz.v1.KopuzOuterClass.AlbumsRequest
import kopuz.v1.KopuzOuterClass.ArtistInfo
import kopuz.v1.KopuzOuterClass.ArtistQuery
import kopuz.v1.KopuzOuterClass.ArtistTracksRequest
import kopuz.v1.KopuzOuterClass.ArtistsRequest
import kopuz.v1.KopuzOuterClass.ArtworkRequest
import kopuz.v1.KopuzOuterClass.FavoriteRequest
import kopuz.v1.KopuzOuterClass.GetFavoritesRequest
import kopuz.v1.KopuzOuterClass.GetPlaylistsRequest
import kopuz.v1.KopuzOuterClass.LoopMode
import kopuz.v1.KopuzOuterClass.PlaylistInfo
import kopuz.v1.KopuzOuterClass.QueueEditRequest
import kopuz.v1.KopuzOuterClass.QueueItem
import kopuz.v1.KopuzOuterClass.SearchRequest
import kopuz.v1.KopuzOuterClass.SearchResults
import kopuz.v1.KopuzOuterClass.SetMode
import kopuz.v1.KopuzOuterClass.TrackInfo
import kopuz.v1.KopuzOuterClass.TracksByKeysRequest
import kopuz.v1.KopuzOuterClass.Event
import kopuz.v1.KopuzOuterClass.GetPlayerStateRequest
import kopuz.v1.KopuzOuterClass.JobKind
import kopuz.v1.KopuzOuterClass.NextRequest
import kopuz.v1.KopuzOuterClass.Page
import kopuz.v1.KopuzOuterClass.PlayRequest
import kopuz.v1.KopuzOuterClass.PlayerState
import kopuz.v1.KopuzOuterClass.PreviousRequest
import kopuz.v1.KopuzOuterClass.QueueContext
import kopuz.v1.KopuzOuterClass.QueueMode
import kopuz.v1.KopuzOuterClass.Seek
import kopuz.v1.KopuzOuterClass.SetQueueRequest
import kopuz.v1.KopuzOuterClass.StartJobRequest
import kopuz.v1.KopuzOuterClass.SubscribeRequest
import kopuz.v1.KopuzOuterClass.ToggleRequest
import kopuz.v1.KopuzOuterClass.TrackFilter
import kopuz.v1.KopuzOuterClass.TrackSort
import kopuz.v1.KopuzOuterClass.TracksRequest

/** The daemon's gRPC API over its Unix socket, the same contract every Kopuz frontend speaks. */
class Daemon(socketPath: String) {
    private val channel: ManagedChannel =
        UdsChannelBuilder.forPath(socketPath, LocalSocketAddress.Namespace.FILESYSTEM).build()
    internal val stub = KopuzGrpcKt.KopuzCoroutineStub(channel)

    suspend fun tracks(): List<TrackInfo> = pages { offset, limit ->
        stub.getTracks(
            TracksRequest.newBuilder()
                .setFilter(TrackFilter.newBuilder().setSort(TrackSort.TRACK_SORT_TITLE))
                .setPage(page(offset, limit))
                .build(),
        ).let { it.itemsList to it.total.toInt() }
    }

    suspend fun playerState(): PlayerState =
        stub.getPlayerState(GetPlayerStateRequest.getDefaultInstance())

    fun events(): Flow<Event> =
        stub.subscribe(SubscribeRequest.getDefaultInstance()).map { it.event }

    suspend fun albums(): List<AlbumInfo> = pages { offset, limit ->
        stub.getAlbums(
            AlbumsRequest.newBuilder().setQuery(AlbumQuery.getDefaultInstance())
                .setPage(page(offset, limit)).build(),
        ).let { it.albumsList to it.total }
    }

    suspend fun albumTracks(id: String): List<TrackInfo> = pages { offset, limit ->
        stub.getAlbumTracks(AlbumTracksRequest.newBuilder().setId(id).setPage(page(offset, limit)).build())
            .let { it.itemsList to it.total }
    }

    suspend fun artists(): List<ArtistInfo> = pages { offset, limit ->
        stub.getArtists(
            ArtistsRequest.newBuilder().setQuery(ArtistQuery.getDefaultInstance())
                .setPage(page(offset, limit)).build(),
        ).let { it.artistsList to it.total }
    }

    suspend fun artistTracks(key: String): List<TrackInfo> = pages { offset, limit ->
        stub.getArtistTracks(ArtistTracksRequest.newBuilder().setKey(key).setPage(page(offset, limit)).build())
            .let { it.itemsList to it.total }
    }

    suspend fun playlists(): List<PlaylistInfo> =
        stub.getPlaylists(GetPlaylistsRequest.getDefaultInstance()).playlistsList

    suspend fun tracksByKeys(keys: List<String>): List<TrackInfo> =
        stub.getTracksByKeys(TracksByKeysRequest.newBuilder().addAllKeys(keys).build()).itemsList

    suspend fun search(query: String): SearchResults =
        stub.search(SearchRequest.newBuilder().setQuery(query).build())

    suspend fun queue(): List<QueueItem> = pages { offset, limit ->
        stub.getQueue(page(offset, limit).build()).let { it.itemsList to it.total }
    }

    suspend fun queueSize(): Int = stub.getQueue(page(0, 1).build()).total

    suspend fun favorites(): Set<String> =
        stub.getFavorites(GetFavoritesRequest.getDefaultInstance()).refsList.toSet()

    suspend fun setFavorite(key: String, favorite: Boolean) {
        stub.setFavorite(FavoriteRequest.newBuilder().setKey(key).setFavorite(favorite).build())
    }

    suspend fun setShuffle(shuffle: Boolean) {
        stub.setMode(SetMode.newBuilder().setShuffle(shuffle).build())
    }

    suspend fun setLoop(loop: LoopMode) {
        stub.setMode(SetMode.newBuilder().setLoop(loop).build())
    }

    suspend fun jump(index: Int) {
        stub.editQueue(QueueEditRequest.newBuilder().setJump(QueueEditRequest.Jump.newBuilder().setIndex(index)).build())
    }

    suspend fun moveQueue(from: Int, to: Int) {
        val move = QueueEditRequest.Move.newBuilder().setFrom(from).setTo(to)
        stub.editQueue(QueueEditRequest.newBuilder().setMove(move).build())
    }

    suspend fun removeFromQueue(index: Int) {
        stub.editQueue(QueueEditRequest.newBuilder().setRemove(QueueEditRequest.Remove.newBuilder().setIndex(index)).build())
    }

    suspend fun insert(index: Int, keys: List<String>) {
        stub.editQueue(
            QueueEditRequest.newBuilder()
                .setInsert(QueueEditRequest.Insert.newBuilder().setIndex(index).addAllKeys(keys))
                .build(),
        )
    }

    suspend fun forYou(): ForYou = stub.getForYou(GetForYouRequest.getDefaultInstance())

    suspend fun recentTracks(limit: Int): List<TrackInfo> = stub.getRecentTracks(page(0, limit).build()).itemsList

    suspend fun recentlyAdded(limit: Int): List<AlbumInfo> =
        stub.getRecentlyAddedAlbums(page(0, limit).build()).albumsList

    suspend fun discoverRows(): DiscoverRows = stub.getDiscoverRows(GetDiscoverRowsRequest.getDefaultInstance())

    suspend fun catalog(continuation: String?): CatalogPage =
        stub.getCatalog(CatalogRequest.newBuilder().apply { continuation?.let(::setContinuation) }.build())

    suspend fun catalogDetail(kind: CatalogItemKind, id: String): CatalogDetail =
        stub.getCatalogDetail(CatalogDetailRequest.newBuilder().setKind(kind).setId(id).build())

    suspend fun radioStations(): List<RadioStationInfo> =
        stub.getRadioStations(GetRadioStationsRequest.getDefaultInstance()).stationsList

    suspend fun searchRadio(query: String): List<RadioStationInfo> =
        stub.searchRadio(SearchRadioRequest.newBuilder().setQuery(query).setLimit(RADIO_LIMIT).build()).stationsList

    suspend fun pinStation(id: String, pinned: Boolean) {
        stub.pinRadioStation(PinRadioStationRequest.newBuilder().setId(id).setPinned(pinned).build())
    }

    /** Replace the queue with whatever [context] names and start it. */
    suspend fun playContext(context: QueueContext, shuffle: Boolean = false) {
        stub.setQueue(
            SetQueueRequest.newBuilder()
                .setMode(QueueMode.QUEUE_MODE_REPLACE)
                .setContext(context)
                .setShuffle(shuffle)
                .build(),
        )
        stub.play(PlayRequest.getDefaultInstance())
    }

    suspend fun lyrics(key: String): Lyrics = stub.getLyrics(TrackRef.newBuilder().setKey(key).build())

    suspend fun sources(): List<SourceInfo> = stub.getSources(GetSourcesRequest.getDefaultInstance()).sourcesList

    suspend fun services(): List<ServiceInfo> = stub.getServices(GetServicesRequest.getDefaultInstance()).servicesList

    suspend fun selectSource(id: String): SourceInfo = stub.selectSource(sourceId(id))

    suspend fun deleteSource(id: String) {
        stub.deleteSource(sourceId(id))
    }

    suspend fun checkDraft(draft: SourceDraft): DraftCheck = stub.checkSourceDraft(draft)

    suspend fun upsertSource(draft: SourceDraft): SourceInfo = stub.upsertSource(draft)

    suspend fun login(id: String, username: String, password: String): SourceInfo = stub.loginSource(
        SourceLoginRequest.newBuilder().setServerId(id).setUsername(username).setPassword(password).build(),
    )

    suspend fun authenticate(id: String): SourceInfo = stub.authenticateSource(sourceId(id))

    suspend fun clearCredentials(id: String) {
        stub.clearCredentials(sourceId(id))
    }

    private fun sourceId(id: String) = SourceId.newBuilder().setId(id).build()

    suspend fun config(): ConfigView = stub.getConfig(GetConfigRequest.getDefaultInstance())

    suspend fun editConfig(edits: List<ConfigEdit>): EditReport =
        stub.editConfig(EditConfigRequest.newBuilder().addAllEdits(edits).build())

    suspend fun network(): NetworkStatus = stub.getNetworkStatus(GetNetworkStatusRequest.getDefaultInstance())

    suspend fun setOffline(offline: Boolean): NetworkStatus =
        stub.setOffline(SetOfflineRequest.newBuilder().setOffline(offline).build())

    suspend fun download(keys: List<String>) {
        stub.startDownloads(DownloadRequest.newBuilder().addAllKeys(keys).build())
    }

    suspend fun createPlaylist(name: String, keys: List<String>): String =
        stub.createPlaylist(CreatePlaylistRequest.newBuilder().setName(name).addAllKeys(keys).build()).id

    suspend fun renamePlaylist(id: String, name: String) {
        stub.renamePlaylist(RenamePlaylistRequest.newBuilder().setId(id).setName(name).build())
    }

    suspend fun deletePlaylist(id: String) {
        stub.deletePlaylist(PlaylistId.newBuilder().setId(id).build())
    }

    suspend fun addToPlaylist(id: String, keys: List<String>) {
        stub.addPlaylistTracks(AddPlaylistTracksRequest.newBuilder().setId(id).addAllKeys(keys).build())
    }

    suspend fun removeFromPlaylist(id: String, index: Int) {
        stub.removePlaylistTrack(RemovePlaylistTrackRequest.newBuilder().setId(id).setIndex(index).build())
    }

    internal fun page(offset: Int, limit: Int) = Page.newBuilder().setOffset(offset).setLimit(limit)

    /** Every page of a paged read, until a short page or the reported total. */
    internal suspend fun <T> pages(read: suspend (Int, Int) -> Pair<List<T>, Int>): List<T> {
        val items = mutableListOf<T>()
        do {
            val (page, total) = read(items.size, PAGE)
            items += page
        } while (page.size == PAGE && items.size < total)
        return items
    }

    /** Replace the queue with [keys] and play from [index], the way a tapped row plays. */
    suspend fun play(keys: List<String>, index: Int, shuffle: Boolean = false) {
        stub.setQueue(
            SetQueueRequest.newBuilder()
                .setMode(QueueMode.QUEUE_MODE_REPLACE)
                .setContext(
                    QueueContext.newBuilder()
                        .setTracks(QueueContext.TrackKeys.newBuilder().addAllKeys(keys)),
                )
                .setStartIndex(index)
                .setShuffle(shuffle)
                .build(),
        )
        stub.play(PlayRequest.getDefaultInstance())
    }

    /** Rescan the music folders, as after a fresh grant of access to them. */
    suspend fun scan() {
        stub.startJob(StartJobRequest.newBuilder().setKind(JobKind.JOB_KIND_SCAN).build())
    }

    suspend fun toggle() {
        stub.toggle(ToggleRequest.getDefaultInstance())
    }

    suspend fun next() {
        stub.next(NextRequest.getDefaultInstance())
    }

    suspend fun previous() {
        stub.previous(PreviousRequest.getDefaultInstance())
    }

    suspend fun seek(positionMs: Long) {
        stub.seek(Seek.newBuilder().setPositionMs(positionMs).build())
    }

    /** An entity's cover bytes, or null when it has none. */
    suspend fun artwork(art: Art, hq: Boolean): ByteArray? = try {
        val request = ArtworkRequest.newBuilder().setHq(hq)
        when (art) {
            is Art.Track -> request.setTrack(art.key)
            is Art.Album -> request.setAlbum(art.id)
            is Art.Artist -> request.setArtistKey(art.key)
            is Art.Playlist -> request.setPlaylist(art.playlistId)
            is Art.Target -> when (art.target.entityCase) {
                ArtworkTarget.EntityCase.TRACK -> request.setTrack(art.target.track)
                ArtworkTarget.EntityCase.ALBUM -> request.setAlbum(art.target.album)
                ArtworkTarget.EntityCase.PLAYLIST -> request.setPlaylist(art.target.playlist)
                ArtworkTarget.EntityCase.CATALOG -> request.setCatalog(art.target.catalog)
                ArtworkTarget.EntityCase.STATION -> request.setStation(art.target.station)
                ArtworkTarget.EntityCase.ARTIST_KEY -> request.setArtistKey(art.target.artistKey)
                ArtworkTarget.EntityCase.ACCOUNT -> request.setAccount(art.target.account)
                else -> return null
            }
        }
        stub.getArtwork(request.build())
            .fold(ByteString.EMPTY) { bytes, chunk -> bytes.concat(chunk.data) }
            .takeUnless { it.isEmpty }
            ?.toByteArray()
    } catch (_: StatusException) {
        null
    }

    fun close() {
        channel.shutdownNow()
    }

    private companion object {
        const val PAGE = 500
        const val RADIO_LIMIT = 50
    }
}

/** What a cover belongs to. */
sealed interface Art {
    val id: String

    data class Track(val key: String) : Art {
        override val id get() = "track:$key"
    }

    data class Album(override val id: String) : Art

    data class Artist(val key: String) : Art {
        override val id get() = "artist:$key"
    }

    data class Playlist(val playlistId: String) : Art {
        override val id get() = "playlist:$playlistId"
    }

    /** Whatever an `ArtworkRef` points at: a catalog tile, a station, an account. */
    data class Target(val target: ArtworkTarget) : Art {
        override val id get() = "target:${target.entityCase}:${target.toByteString().toStringUtf8()}"
    }
}
