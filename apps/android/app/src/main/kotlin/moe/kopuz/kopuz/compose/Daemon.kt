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
    private val stub = KopuzGrpcKt.KopuzCoroutineStub(channel)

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

    private fun page(offset: Int, limit: Int) = Page.newBuilder().setOffset(offset).setLimit(limit)

    /** Every page of a paged read, until a short page or the reported total. */
    private suspend fun <T> pages(read: suspend (Int, Int) -> Pair<List<T>, Int>): List<T> {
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
            is Art.Playlist -> request.setPlaylist(art.id)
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
}
