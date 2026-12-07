package moe.kopuz.kopuz.compose

import android.app.Application
import android.graphics.BitmapFactory
import android.os.SystemClock
import android.util.Log
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kopuz.v1.KopuzOuterClass.AlbumInfo
import kopuz.v1.KopuzOuterClass.ArtistInfo
import kopuz.v1.KopuzOuterClass.Event
import kopuz.v1.KopuzOuterClass.LoopMode
import kopuz.v1.KopuzOuterClass.PlaylistInfo
import kopuz.v1.KopuzOuterClass.QueueItem
import kopuz.v1.KopuzOuterClass.SearchResults
import kopuz.v1.KopuzOuterClass.Phase
import kopuz.v1.KopuzOuterClass.PlayerState
import kopuz.v1.KopuzOuterClass.TrackInfo

/** Where playback stood at a moment on this device's monotonic clock, so the playhead moves between events. */
data class Playhead(val ms: Long, val atElapsed: Long, val playing: Boolean) {
    fun now(elapsed: Long = SystemClock.elapsedRealtime()): Long =
        if (playing) ms + (elapsed - atElapsed).coerceAtLeast(0) else ms
}

data class LibraryState(
    val loading: Boolean = true,
    val error: String? = null,
    val tracks: List<TrackInfo> = emptyList(),
    val albums: List<AlbumInfo> = emptyList(),
    val artists: List<ArtistInfo> = emptyList(),
    val playlists: List<PlaylistInfo> = emptyList(),
)

class KopuzViewModel(app: Application) : AndroidViewModel(app) {
    private var daemon: Daemon? = null

    private val _library = MutableStateFlow(LibraryState())
    val library: StateFlow<LibraryState> = _library.asStateFlow()

    private val _player = MutableStateFlow<PlayerState?>(null)
    val player: StateFlow<PlayerState?> = _player.asStateFlow()

    private val _playhead = MutableStateFlow(Playhead(0, SystemClock.elapsedRealtime(), false))
    val playhead: StateFlow<Playhead> = _playhead.asStateFlow()

    private val _favorites = MutableStateFlow<Set<String>>(emptySet())
    val favorites: StateFlow<Set<String>> = _favorites.asStateFlow()

    private val _queue = MutableStateFlow<List<QueueItem>>(emptyList())
    val queue: StateFlow<List<QueueItem>> = _queue.asStateFlow()

    /** This device's monotonic clock minus the daemon's, from the last player state. */
    private var clockOffset = 0L

    private val covers = LruCache<String, ImageBitmap>(64)

    init {
        viewModelScope.launch {
            val started = runCatching {
                withContext(Dispatchers.IO) { Daemon(KopuzCore.start(getApplication())) }
            }
            started.onFailure { error ->
                Log.e(TAG, "core start failed", error)
                _library.update { it.copy(loading = false, error = error.message) }
            }
            daemon = started.getOrNull() ?: return@launch
            launch { followEvents() }
            refresh()
        }
    }

    private suspend fun refresh() {
        val daemon = daemon ?: return
        runCatching { applyPlayerState(daemon.playerState()) }
            .onFailure { Log.w(TAG, "player state", it) }
        loadLibrary(daemon)
        loadQueue(daemon)
        runCatching { _favorites.value = daemon.favorites() }
    }

    private suspend fun loadLibrary(daemon: Daemon) {
        val result = runCatching {
            LibraryState(
                loading = false,
                tracks = daemon.tracks(),
                albums = daemon.albums(),
                artists = daemon.artists(),
                playlists = daemon.playlists(),
            )
        }
        _library.update { state ->
            result.fold(
                onSuccess = { it },
                onFailure = { state.copy(loading = false, error = it.message) },
            )
        }
    }

    private suspend fun loadQueue(daemon: Daemon) {
        runCatching { _queue.value = daemon.queue() }.onFailure { Log.w(TAG, "queue", it) }
    }

    /** The daemon's event stream, resubscribed after a drop; every reconnect starts from a fresh read. */
    private suspend fun followEvents() {
        val daemon = daemon ?: return
        while (true) {
            try {
                daemon.events().collect(::onEvent)
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (error: Exception) {
                Log.w(TAG, "event stream dropped", error)
            }
            delay(RETRY_MS)
            refresh()
        }
    }

    private suspend fun onEvent(event: Event) {
        when (event.kindCase) {
            Event.KindCase.PLAYER_STATE -> applyPlayerState(event.playerState)
            Event.KindCase.POSITION -> event.position.let { position ->
                _playhead.value = Playhead(
                    ms = position.positionMs,
                    atElapsed = position.atMs + clockOffset,
                    playing = position.playing,
                )
            }
            Event.KindCase.LIBRARY_INVALIDATED -> daemon?.let {
                loadLibrary(it)
                runCatching { _favorites.value = it.favorites() }
            }
            Event.KindCase.QUEUE_CHANGED -> daemon?.let { loadQueue(it) }
            Event.KindCase.RESYNC -> refresh()
            else -> Unit
        }
    }

    private fun applyPlayerState(state: PlayerState) {
        clockOffset = SystemClock.elapsedRealtime() - state.nowMs
        _player.value = state
        if (state.hasPosition()) {
            _playhead.value = Playhead(
                ms = state.position.ms,
                atElapsed = state.position.atMs + clockOffset,
                playing = state.position.playing && state.phase == Phase.PHASE_PLAYING,
            )
        }
    }

    private fun command(block: suspend Daemon.() -> Unit) {
        val daemon = daemon ?: return
        viewModelScope.launch {
            runCatching { daemon.block() }.onFailure { Log.w(TAG, "command failed", it) }
        }
    }

    fun play(tracks: List<TrackInfo>, index: Int) = command { play(tracks.map { it.key }, index) }
    fun shuffle(tracks: List<TrackInfo>) = command { play(tracks.map { it.key }, 0, shuffle = true) }
    fun jump(index: Int) = command { jump(index) }
    fun removeFromQueue(index: Int) = command { removeFromQueue(index) }

    fun playNext(track: TrackInfo) = command {
        val current = _player.value?.queue?.takeIf { it.hasIndex() }?.index ?: -1
        insert(current + 1, listOf(track.key))
    }

    fun addToQueue(track: TrackInfo) = command { insert(_queue.value.size, listOf(track.key)) }

    fun toggleFavorite(key: String) {
        val favorite = key !in _favorites.value
        _favorites.update { if (favorite) it + key else it - key }
        command { setFavorite(key, favorite) }
    }

    fun toggleShuffle() = command { setShuffle(!(_player.value?.queue?.shuffle ?: false)) }

    fun cycleLoop() = command {
        val next = when (_player.value?.queue?.loop) {
            LoopMode.LOOP_MODE_QUEUE -> LoopMode.LOOP_MODE_TRACK
            LoopMode.LOOP_MODE_TRACK -> LoopMode.LOOP_MODE_NONE
            else -> LoopMode.LOOP_MODE_QUEUE
        }
        setLoop(next)
    }

    suspend fun albumTracks(id: String): List<TrackInfo> = read { albumTracks(id) }
    suspend fun artistTracks(key: String): List<TrackInfo> = read { artistTracks(key) }
    suspend fun playlistTracks(playlist: PlaylistInfo): List<TrackInfo> = read { tracksByKeys(playlist.trackKeysList) }
    suspend fun search(query: String): SearchResults? =
        daemon?.let { daemon -> runCatching { daemon.search(query) }.onFailure { Log.w(TAG, "search", it) }.getOrNull() }

    private suspend fun read(block: suspend Daemon.() -> List<TrackInfo>): List<TrackInfo> {
        val daemon = daemon ?: return emptyList()
        return runCatching { daemon.block() }.onFailure { Log.w(TAG, "read failed", it) }.getOrDefault(emptyList())
    }
    fun rescan() = command { scan() }
    fun toggle() = command { toggle() }
    fun next() = command { next() }
    fun previous() = command { previous() }

    fun seek(positionMs: Long) {
        _playhead.update { it.copy(ms = positionMs, atElapsed = SystemClock.elapsedRealtime()) }
        command { seek(positionMs) }
    }

    /** A cover, decoded once and kept while it is in use. */
    suspend fun cover(art: Art, hq: Boolean): ImageBitmap? {
        val id = "${art.id}:$hq"
        covers.get(id)?.let { return it }
        val daemon = daemon ?: return null
        val bitmap = withContext(Dispatchers.IO) {
            daemon.artwork(art, hq)?.let { bytes ->
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            }
        } ?: return null
        covers.put(id, bitmap)
        return bitmap
    }

    override fun onCleared() {
        daemon?.close()
    }

    private companion object {
        const val TAG = "kopuz-ui"
        const val RETRY_MS = 1_000L
    }
}
