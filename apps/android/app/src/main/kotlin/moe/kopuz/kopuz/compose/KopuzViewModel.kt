package moe.kopuz.kopuz.compose

import android.app.Application
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.SystemClock
import android.provider.OpenableColumns
import android.util.Log
import android.util.LruCache
import java.io.File
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kopuz.v1.KopuzOuterClass.AlbumInfo
import kopuz.v1.KopuzOuterClass.CatalogDetail
import kopuz.v1.KopuzOuterClass.CatalogItemKind
import kopuz.v1.KopuzOuterClass.CatalogPage
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.ConfigView
import kopuz.v1.KopuzOuterClass.DiscoverRows
import kopuz.v1.KopuzOuterClass.DraftCheck
import kopuz.v1.KopuzOuterClass.ForYou
import kopuz.v1.KopuzOuterClass.JobProgress
import kopuz.v1.KopuzOuterClass.Table
import kopuz.v1.KopuzOuterClass.Lyrics
import kopuz.v1.KopuzOuterClass.NetworkStatus
import kopuz.v1.KopuzOuterClass.NoticeLevel
import kopuz.v1.KopuzOuterClass.QueueContext
import kopuz.v1.KopuzOuterClass.RadioStationInfo
import kopuz.v1.KopuzOuterClass.ServiceInfo
import kopuz.v1.KopuzOuterClass.SourceCapabilities
import kopuz.v1.KopuzOuterClass.SourceDraft
import kopuz.v1.KopuzOuterClass.SourceInfo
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
data class Playhead(val ms: Long, val atElapsed: Long, val playing: Boolean, val speed: Float = 1f) {
    fun now(elapsed: Long = SystemClock.elapsedRealtime()): Long =
        if (playing) ms + ((elapsed - atElapsed).coerceAtLeast(0) * speed).toLong() else ms
}

data class LibraryState(
    val loading: Boolean = true,
    val error: String? = null,
    val tracks: List<TrackInfo> = emptyList(),
    val albums: List<AlbumInfo> = emptyList(),
    val artists: List<ArtistInfo> = emptyList(),
    val playlists: List<PlaylistInfo> = emptyList(),
    val folders: List<kopuz.v1.KopuzOuterClass.PlaylistFolderInfo> = emptyList(),
)

class KopuzViewModel(app: Application) : AndroidViewModel(app) {
    val sponsorBlock = PhoneOption(app, "skip_sponsors")
    val hideGenerated = PhoneOption(app, "hide_generated")
    val clipRevision = androidx.compose.runtime.mutableIntStateOf(0)
    val motionArtwork = PhoneOption(app, "motion_artwork")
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

    private val _config = MutableStateFlow<ConfigView?>(null)
    val config: StateFlow<ConfigView?> = _config.asStateFlow()

    private val _sources = MutableStateFlow<List<SourceInfo>>(emptyList())
    val sources: StateFlow<List<SourceInfo>> = _sources.asStateFlow()

    private val _services = MutableStateFlow<List<ServiceInfo>>(emptyList())
    val services: StateFlow<List<ServiceInfo>> = _services.asStateFlow()

    private val _network = MutableStateFlow<NetworkStatus?>(null)
    val network: StateFlow<NetworkStatus?> = _network.asStateFlow()

    private val _jobs = MutableStateFlow<Map<String, JobProgress>>(emptyMap())
    val jobs: StateFlow<Map<String, JobProgress>> = _jobs.asStateFlow()

    /** What the active source can do; every page and action is gated on it. */
    val capabilities: StateFlow<SourceCapabilities> = _sources
        .map { list -> list.firstOrNull { it.active }?.capabilities ?: SourceCapabilities.getDefaultInstance() }
        .stateIn(viewModelScope, SharingStarted.Eagerly, SourceCapabilities.getDefaultInstance())

    /** Text handed in from outside the app, waiting for Search to take it. */
    val pendingSearch = MutableStateFlow<String?>(null)

    private val _notices = Channel<String>(Channel.BUFFERED)
    /** One line each for the snackbar: daemon notices, finished jobs, failed commands. */
    val notices: Flow<String> = _notices.receiveAsFlow()

    /** This device's monotonic clock minus the daemon's, from the last player state. */
    private var clockOffset = 0L

    /** Sized in bytes, an eighth of the heap: a count lets a page of full-size covers exhaust memory. */
    private val covers = object : LruCache<String, ImageBitmap>((Runtime.getRuntime().maxMemory() / 8).toInt()) {
        override fun sizeOf(key: String, value: ImageBitmap): Int = value.width * value.height * 4
    }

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
            launch { followSponsors() }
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
        loadConfig(daemon)
        loadSources(daemon)
        runCatching { _network.value = daemon.network() }
    }

    private suspend fun loadConfig(daemon: Daemon) {
        runCatching { daemon.config() }
            .onSuccess { view ->
                if (view.config.language != _config.value?.config?.language) I18n.load(getApplication(), view.config.language)
                _config.value = view
            }
            .onFailure { Log.w(TAG, "config", it) }
    }

    private suspend fun loadSources(daemon: Daemon) {
        runCatching {
            _sources.value = daemon.sources()
            _services.value = daemon.services()
        }.onFailure { Log.w(TAG, "sources", it) }
    }

    private suspend fun loadLibrary(daemon: Daemon) = withContext(Dispatchers.Default) {
        val result = catching {
            LibraryState(
                loading = false,
                tracks = daemon.tracks(),
                albums = daemon.albums(),
                artists = daemon.artists(),
                playlists = daemon.playlists(),
                folders = daemon.playlistCatalog().foldersList,
            )
        }
        _library.update { state ->
            result.fold(
                onSuccess = { it },
                onFailure = { state.copy(loading = false, error = it.message) },
            )
        }
    }

    private suspend fun loadQueue(daemon: Daemon) = withContext(Dispatchers.Default) {
        catching { daemon.queue() }
            .onSuccess { _queue.value = it }
            .onFailure { Log.w(TAG, "queue", it) }
        Unit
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
                    speed = _player.value?.speed?.takeIf { it > 0f } ?: 1f,
                )
            }
            Event.KindCase.LIBRARY_INVALIDATED -> daemon?.let {
                when (event.libraryInvalidated.table) {
                    Table.TABLE_SERVERS, Table.TABLE_PLUGINS -> loadSources(it)
                    else -> {
                        loadLibrary(it)
                        runCatching { _favorites.value = it.favorites() }
                    }
                }
            }
            Event.KindCase.QUEUE_CHANGED -> daemon?.let { loadQueue(it) }
            Event.KindCase.RESYNC -> refresh()
            Event.KindCase.CONFIG_CHANGED -> daemon?.let { loadConfig(it) }
            Event.KindCase.SOURCE_STATUS -> daemon?.let { loadSources(it) }
            Event.KindCase.NETWORK_STATUS -> _network.value = event.networkStatus
            Event.KindCase.NOTICE -> event.notice.let { notice ->
                if (notice.level != NoticeLevel.NOTICE_LEVEL_INFO || notice.hasMessage()) {
                    _notices.trySend(if (notice.hasMessage()) notice.message else I18n.t(notice.code))
                }
            }
            Event.KindCase.JOB_PROGRESS -> event.jobProgress.let { job -> _jobs.update { it + (job.id to job) } }
            Event.KindCase.JOB_FINISHED -> event.jobFinished.let { job ->
                _jobs.update { it - job.id }
                if (!job.automatic) {
                    val name = I18n.t(jobKey(job.kind))
                    _notices.trySend(I18n.t(if (job.ok) "job_finished" else "job_failed", "job" to name))
                }
            }
            else -> Unit
        }
    }

    private fun applyPlayerState(state: PlayerState) {
        clockOffset = SystemClock.elapsedRealtime() - state.nowMs
        _player.value = state
        val speed = state.speed.takeIf { it > 0f } ?: 1f
        if (state.hasPosition()) {
            _playhead.value = Playhead(
                ms = state.position.ms,
                atElapsed = state.position.atMs + clockOffset,
                playing = state.position.playing && state.phase == Phase.PHASE_PLAYING,
                speed = speed,
            )
        }
    }

    fun command(onFailure: ((Throwable) -> Unit)? = null, block: suspend Daemon.() -> Unit) {
        val daemon = daemon ?: run {
            onFailure?.invoke(IllegalStateException("core not started"))
            return
        }
        viewModelScope.launch {
            catching { daemon.block() }.onFailure {
                failed(it)
                onFailure?.invoke(it)
            }
        }
    }

    fun failed(error: Throwable) {
        Log.w(TAG, "command failed", error)
        val status = (error as? io.grpc.StatusException)?.status?.description ?: error.message
        status?.let { _notices.trySend(it) }
    }

    /** A read that yields null, after logging, when the daemon is not up or refuses. */
    suspend fun <T> fetch(block: suspend Daemon.() -> T): T? {
        val daemon = daemon ?: return null
        return catching { daemon.block() }.onFailure { Log.w(TAG, "read failed", it) }.getOrNull()
    }

    /** A call whose failure is the caller's to show, as a form does with a sign-in error. */
    suspend fun <T> attempt(block: suspend Daemon.() -> T): Result<T> {
        val daemon = daemon ?: return Result.failure(IllegalStateException("core not started"))
        return catching { daemon.block() }.recoverCatching {
            throw IllegalStateException((it as? io.grpc.StatusException)?.status?.description ?: it.message, it)
        }
    }

    suspend fun forYou(): ForYou? = fetch { forYou() }
    suspend fun recentTracks(): List<TrackInfo> = fetch { recentTracks(HOME_ROW) }.orEmpty()
    suspend fun recentlyAdded(): List<AlbumInfo> = fetch { recentlyAdded(HOME_ROW) }.orEmpty()
    suspend fun discoverRows(): DiscoverRows? = fetch { discoverRows() }
    suspend fun catalog(continuation: String? = null): CatalogPage? = fetch { catalog(continuation) }
    suspend fun catalogDetail(kind: CatalogItemKind, id: String): CatalogDetail? = fetch { catalogDetail(kind, id) }
    suspend fun radioStations(): List<RadioStationInfo> = fetch { radioStations() }.orEmpty()
    suspend fun searchRadio(query: String): List<RadioStationInfo> = fetch { searchRadio(query) }.orEmpty()
    suspend fun lyrics(key: String): Lyrics? = fetch { lyrics(key) }

    fun playStation(station: RadioStationInfo) {
        val stream = station.streamsList.firstOrNull() ?: return
        playContext(QueueContext.newBuilder().setRadio(QueueContext.Radio.newBuilder().setStationId(station.id).setStreamId(stream.id)).build())
    }

    suspend fun pinStation(station: RadioStationInfo, pinned: Boolean) {
        attempt { pinStation(station.id, pinned) }.onFailure(::failed)
    }
    fun playContext(context: QueueContext, shuffle: Boolean = false) = command { playContext(context, shuffle) }

    fun trackRadio(track: TrackInfo) =
        playContext(QueueContext.newBuilder().setTrackRadio(QueueContext.Key.newBuilder().setKey(track.key)).build())

    fun editConfig(vararg edits: ConfigEdit) = command {
        _config.value = editConfig(edits.toList()).view
    }

    fun setOffline(offline: Boolean) = command { _network.value = setOffline(offline) }
    fun download(keys: List<String>) = command { download(keys) }

    fun selectSource(source: SourceInfo) = command {
        selectSource(source.id)
        loadSources(this)
    }

    fun deleteSource(source: SourceInfo) = command {
        deleteSource(source.id)
        loadSources(this)
    }

    fun signOut(source: SourceInfo) = command {
        clearCredentials(source.id)
        loadSources(this)
    }

    suspend fun checkDraft(draft: SourceDraft): Result<DraftCheck> = attempt { checkDraft(draft) }

    suspend fun saveSource(draft: SourceDraft, activate: Boolean): Result<SourceInfo> = attempt {
        val saved = upsertSource(draft)
        if (activate) selectSource(saved.id)
        loadSources(this)
        saved
    }

    suspend fun login(source: SourceInfo, username: String, password: String): Result<SourceInfo> = attempt {
        login(source.id, username, password).also { loadSources(this) }
    }

    suspend fun authenticate(source: SourceInfo): Result<SourceInfo> = attempt {
        authenticate(source.id).also { loadSources(this) }
    }

    fun createPlaylist(name: String, tracks: List<TrackInfo>) = command {
        createPlaylist(name, tracks.map { it.key })
        reloadPlaylists(this)
    }

    fun renamePlaylist(playlist: PlaylistInfo, name: String) = command {
        renamePlaylist(playlist.id, name)
        reloadPlaylists(this)
    }

    fun deletePlaylist(playlist: PlaylistInfo) = command {
        deletePlaylist(playlist.id)
        reloadPlaylists(this)
    }

    fun addToPlaylist(playlist: PlaylistInfo, tracks: List<TrackInfo>) = command {
        addToPlaylist(playlist.id, tracks.map { it.key })
        reloadPlaylists(this)
    }

    fun removeFromPlaylist(playlist: PlaylistInfo, index: Int) = command {
        removeFromPlaylist(playlist.id, index)
        reloadPlaylists(this)
    }

    /** Runs a playlist change, then rereads the playlists and folders. */
    fun playlistCommand(block: suspend Daemon.() -> Unit) = command {
        block()
        reloadPlaylists(this)
    }

    suspend fun reloadPlaylists(daemon: Daemon) {
        val catalog = daemon.playlistCatalog()
        _library.update { it.copy(playlists = catalog.playlistsList, folders = catalog.foldersList) }
    }

    private var actionCache: List<kopuz.v1.KopuzOuterClass.PluginAction>? = null
    private var panelCache: List<kopuz.v1.KopuzOuterClass.PluginPanel>? = null

    /** The installed plugins' actions, read once and again after a plugin changes. */
    suspend fun pluginActions(): List<kopuz.v1.KopuzOuterClass.PluginAction> =
        actionCache ?: fetch { pluginActions() }?.also { actionCache = it }.orEmpty()

    suspend fun pluginPanels(): List<kopuz.v1.KopuzOuterClass.PluginPanel> =
        panelCache ?: fetch { pluginPanels() }?.also { panelCache = it }.orEmpty()

    fun forgetPlugins() {
        actionCache = null
        panelCache = null
    }

    fun runPluginAction(request: kopuz.v1.KopuzOuterClass.RunPluginActionRequest) = command {
        runPluginAction(request)?.let(::notify)
    }

    /** Posts one line to the snackbar. */
    fun notify(message: String) {
        _notices.trySend(message)
    }

    fun play(tracks: List<TrackInfo>, index: Int) = command { play(tracks.map { it.key }, index) }
    fun shuffle(tracks: List<TrackInfo>) = command { play(tracks.map { it.key }, 0, shuffle = true) }
    fun jump(index: Int) = command { jump(index) }
    fun moveQueue(from: Int, to: Int) = command { moveQueue(from, to) }
    fun removeFromQueue(index: Int) = command { removeFromQueue(index) }

    fun playNext(track: TrackInfo) = command {
        val current = _player.value?.queue?.takeIf { it.hasIndex() }?.index ?: -1
        insert(current + 1, listOf(track.key))
    }

    fun addToQueue(track: TrackInfo) = addToQueue(listOf(track))

    fun addToQueue(tracks: List<TrackInfo>) = command {
        if (tracks.isEmpty()) return@command
        insert(queueSize(), tracks.map { it.key })
    }

    fun toggleFavorite(key: String) {
        val favorite = key !in _favorites.value
        _favorites.update { if (favorite) it + key else it - key }
        // After a failure take the daemon's set, but only once no write is in flight:
        // undoing one tap, or reading while another lands, goes wrong when taps overlap.
        command(onFailure = {
            favoritesStale = true
            settleFavorites()
        }) {
            favoriteWrites++
            favoriteEpoch++
            try {
                setFavorite(key, favorite)
            } finally {
                favoriteWrites--
                settleFavorites()
            }
        }
    }

    // Main thread only, as viewModelScope is.
    private var favoriteWrites = 0
    private var favoritesStale = false
    private var favoriteEpoch = 0

    private fun settleFavorites() {
        if (favoriteWrites > 0 || !favoritesStale) return
        val epoch = favoriteEpoch
        viewModelScope.launch {
            val fresh = fetch { favorites() } ?: return@launch
            // A write that started since may have landed after this read; its own settle reads again.
            if (favoriteWrites == 0 && favoriteEpoch == epoch) {
                _favorites.value = fresh
                favoritesStale = false
            }
        }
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
        daemon?.let { daemon -> catching { daemon.search(query) }.onFailure { Log.w(TAG, "search", it) }.getOrNull() }

    private suspend fun read(block: suspend Daemon.() -> List<TrackInfo>): List<TrackInfo> {
        val daemon = daemon ?: return emptyList()
        return catching { daemon.block() }.onFailure { Log.w(TAG, "read failed", it) }.getOrDefault(emptyList())
    }

    /** Like [runCatching], but a cancelled caller stays cancelled instead of reading as a failed call. */
    private inline fun <T> catching(block: () -> T): Result<T> = try {
        Result.success(block())
    } catch (cancelled: kotlinx.coroutines.CancellationException) {
        throw cancelled
    } catch (error: Throwable) {
        Result.failure(error)
    }
    fun rescan() = command { scan() }
    fun toggle() = command { toggle() }

    private val _sleep = MutableStateFlow<Sleep?>(null)
    val sleep: StateFlow<Sleep?> = _sleep.asStateFlow()
    private var sleeping: kotlinx.coroutines.Job? = null

    /** Arm the sleep timer for `minutes`, to the end of the playing track, or, with neither, turn it off. */
    fun setSleep(minutes: Int?, endOfTrack: Boolean = false) {
        sleeping?.cancel()
        sleeping = null
        val playing = _player.value?.takeIf { it.hasRow() }?.row?.key
        _sleep.value = when {
            endOfTrack -> Sleep.EndOfTrack(playing)
            minutes != null -> Sleep.At(SystemClock.elapsedRealtime() + minutes * 60_000L)
            else -> null
        }
        sleeping = when (val armed = _sleep.value) {
            is Sleep.At -> viewModelScope.launch {
                delay(armed.deadline - SystemClock.elapsedRealtime())
                fallAsleep()
            }
            is Sleep.EndOfTrack -> viewModelScope.launch {
                _player.map { it?.takeIf { state -> state.hasRow() }?.row?.key }.distinctUntilChanged().collect { now ->
                    val track = (_sleep.value as? Sleep.EndOfTrack)?.track
                    when {
                        track == null -> _sleep.value = Sleep.EndOfTrack(now)
                        now != track -> fallAsleep()
                    }
                }
            }
            null -> null
        }
    }

    private fun fallAsleep() {
        _sleep.value = null
        val job = sleeping
        sleeping = null
        if (_player.value?.phase == Phase.PHASE_PLAYING) command { toggle() }
        job?.cancel()
    }
    fun next() = command { next() }
    fun previous() = command { previous() }

    fun seek(positionMs: Long) {
        _playhead.update { it.copy(ms = positionMs, atElapsed = SystemClock.elapsedRealtime()) }
        command { seek(positionMs) }
    }

    fun cachedCover(art: Art, hq: Boolean): ImageBitmap? =
        covers.get("${art.id}:$hq") ?: if (hq) covers.get("${art.id}:false") else null

    /** Drops cached covers for [art] after its image changed. */
    fun invalidateCover(art: Art) {
        covers.remove("${art.id}:true")
        covers.remove("${art.id}:false")
    }

    fun fetchTrackWebUrl(track: TrackInfo, onResult: (String?) -> Unit) {
        viewModelScope.launch { onResult(fetch { trackWebUrl(track.key) }) }
    }

    private val _historyImport = MutableStateFlow<HistoryImportState?>(null)
    val historyImport: StateFlow<HistoryImportState?> = _historyImport.asStateFlow()

    private val _historyImportVersion = MutableStateFlow(0)
    val historyImportVersion: StateFlow<Int> = _historyImportVersion.asStateFlow()

    fun dismissHistoryImport() {
        if (_historyImport.value !is HistoryImportState.Importing) {
            _historyImport.value = null
        }
    }

    /**
     * Copy picked SAF export files into temporary cache files and import them via the daemon
     * inside [viewModelScope] so rotation or navigation cannot cancel a large history import.
     */
    fun importHistoryFiles(uris: List<Uri>) {
        if (uris.isEmpty() || _historyImport.value is HistoryImportState.Importing) return
        val app = getApplication<Application>()
        viewModelScope.launch {
            _historyImport.value = HistoryImportState.Importing
            var importedTotal = 0L
            try {
                for (uri in uris) {
                    importedTotal += copyAndImportHistoryFile(app, uri)
                }
                _historyImport.value = HistoryImportState.Imported(importedTotal)
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (err: Exception) {
                _historyImport.value = HistoryImportState.Failed(err.message)
            } finally {
                if (importedTotal > 0L) {
                    _historyImportVersion.update { it + 1 }
                }
            }
        }
    }

    private suspend fun copyAndImportHistoryFile(app: Application, uri: Uri): Long =
        withContext(Dispatchers.IO) {
            val resolver = app.contentResolver
            val (displayName, reportedSize) = runCatching {
                resolver.query(
                    uri,
                    arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val name = cursor.getString(0)
                        val size = if (cursor.isNull(1)) -1L else cursor.getLong(1)
                        name to size
                    } else {
                        null to -1L
                    }
                } ?: (null to -1L)
            }.getOrDefault(null to -1L)
            if (reportedSize > MAX_HISTORY_IMPORT_BYTES) {
                throw IllegalStateException("History file exceeds 512 MB limit")
            }
            if (reportedSize > 0L && app.cacheDir.usableSpace < reportedSize + 8L * 1024L * 1024L) {
                throw IllegalStateException("Not enough free storage to import this history file")
            }
            val mime = runCatching { resolver.getType(uri) }.getOrNull().orEmpty()
            val isCsv = displayName?.endsWith(".csv", ignoreCase = true) == true ||
                mime.contains("csv", ignoreCase = true) ||
                uri.toString().contains(".csv", ignoreCase = true)
            val tmp = File.createTempFile("kopust-import-", if (isCsv) ".csv" else ".json", app.cacheDir)
            try {
                val stream = resolver.openInputStream(uri)
                    ?: throw IllegalStateException("Could not open history file")
                stream.use { input ->
                    tmp.outputStream().use { output ->
                        val buf = ByteArray(32 * 1024)
                        var written = 0L
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            written += n
                            if (written > MAX_HISTORY_IMPORT_BYTES) {
                                throw IllegalStateException("History file exceeds 512 MB limit")
                            }
                            output.write(buf, 0, n)
                        }
                    }
                }
                attempt { importListeningHistory(tmp.absolutePath) }.getOrThrow()
            } finally {
                tmp.delete()
            }
        }

    /** A cover, decoded once and kept while it is in use. */
    suspend fun cover(art: Art, hq: Boolean): ImageBitmap? {
        val id = "${art.id}:$hq"
        covers.get(id)?.let { return it }
        val daemon = daemon ?: return null
        val bitmap = withContext(Dispatchers.IO) {
            daemon.artwork(art, hq)?.let { bytes ->
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.apply { prepareToDraw() }?.asImageBitmap()
            }
        } ?: return null
        covers.put(id, bitmap)
        return bitmap
    }

    override fun onCleared() {
        daemon?.close()
    }

    companion object {
        private const val TAG = "kopuz-ui"
        private const val RETRY_MS = 1_000L
        private const val HOME_ROW = 20
        private const val MAX_HISTORY_IMPORT_BYTES = 512L * 1024L * 1024L

        fun jobKey(kind: kopuz.v1.KopuzOuterClass.JobKind): String = when (kind) {
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_SCAN -> "job_scan"
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_LIBRARY_SYNC -> "job_library_sync"
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_FAVORITES_SYNC -> "job_favorites_sync"
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_PLAYLIST_SYNC -> "job_playlist_sync"
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_DOWNLOAD -> "job_download"
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_URL_DOWNLOAD -> "job_url_download"
            kopuz.v1.KopuzOuterClass.JobKind.JOB_KIND_AUDIO_RIP -> "job_audio_rip"
            else -> "job"
        }
    }
}

/** An armed sleep timer: a deadline on the elapsed-realtime clock, or the track whose end pauses playback. */
sealed interface Sleep {
    data class At(val deadline: Long) : Sleep
    data class EndOfTrack(val track: String?) : Sleep
}

sealed interface HistoryImportState {
    data object Importing : HistoryImportState
    data class Imported(val count: Long) : HistoryImportState
    data class Failed(val message: String?) : HistoryImportState
}
