package moe.kopuz.kopuz.compose.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.TextButton
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.vector.ImageVector
import kopuz.v1.KopuzOuterClass.CatalogItem
import kopuz.v1.KopuzOuterClass.JobProgress
import kopuz.v1.KopuzOuterClass.OfflineMode
import kopuz.v1.KopuzOuterClass.PlaylistCapability
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.ListItem
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kopuz.v1.KopuzOuterClass.AlbumInfo
import kopuz.v1.KopuzOuterClass.ArtistInfo
import kopuz.v1.KopuzOuterClass.Phase
import kopuz.v1.KopuzOuterClass.PlaylistInfo
import kopuz.v1.KopuzOuterClass.SearchResults
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.LibraryState

private sealed interface Route {
    data object Home : Route
    data object Library : Route
    data object Search : Route
    data object Radio : Route
    data object Settings : Route
    data class Album(val album: AlbumInfo) : Route
    data class Artist(val artist: ArtistInfo) : Route
    data class Playlist(val id: String) : Route
    data class Catalog(val item: CatalogItem) : Route
    data class Sources(val editor: SourceEditor) : Route
}

private data class Tab(val route: Route, val label: String, val icon: ImageVector)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun KopuzApp(
    viewModel: KopuzViewModel,
    onboarded: Boolean,
    onOnboarded: () -> Unit,
    pickFolder: ((String?) -> Unit) -> Unit,
) {
    val library by viewModel.library.collectAsStateWithLifecycle()
    val player by viewModel.player.collectAsStateWithLifecycle()
    val playhead by viewModel.playhead.collectAsStateWithLifecycle()
    val favorites by viewModel.favorites.collectAsStateWithLifecycle()
    val queue by viewModel.queue.collectAsStateWithLifecycle()
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val network by viewModel.network.collectAsStateWithLifecycle()
    val jobs by viewModel.jobs.collectAsStateWithLifecycle()
    val services by viewModel.services.collectAsStateWithLifecycle()
    var expanded by rememberSaveable { mutableStateOf(false) }
    var welcome by rememberSaveable { mutableStateOf(!onboarded) }
    val stack = remember { mutableStateListOf<Route>(Route.Home) }
    var adding by remember { mutableStateOf<List<TrackInfo>?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val track = player?.takeIf { it.hasRow() }?.row
    val playing = player?.phase == Phase.PHASE_PLAYING
    val route = stack.last()

    LaunchedEffect(Unit) { viewModel.notices.collect { snackbar.showSnackbar(it) } }

    val actions = TrackActions(
        play = viewModel::play,
        playNext = viewModel::playNext,
        addToQueue = viewModel::addToQueue,
        toggleFavorite = viewModel::toggleFavorite,
        openAlbum = { t -> library.albums.firstOrNull { it.id == t.albumId }?.let { stack += Route.Album(it) } },
        openArtist = { t ->
            val key = t.creditsList.firstNotNullOfOrNull { it.key.takeIf { _ -> it.hasKey() } }
            library.artists.firstOrNull { it.key == key }?.let { stack += Route.Artist(it) }
        },
        addToPlaylist = if (capabilities.playlists != PlaylistCapability.PLAYLIST_CAPABILITY_NONE) {
            { t -> adding = listOf(t) }
        } else {
            null
        },
        startRadio = if (capabilities.trackRadio) viewModel::trackRadio else null,
        download = if (capabilities.downloads) { t -> viewModel.download(listOf(t.key)) } else null,
    )

    fun open(next: Route) {
        stack += next
    }

    fun back() {
        stack.removeAt(stack.lastIndex)
    }

    BackHandler(enabled = expanded || stack.size > 1) {
        if (expanded) expanded = false else back()
    }

    if (welcome) {
        Welcome(
            onAddSource = {
                welcome = false
                onOnboarded()
                stack.clear()
                stack += Route.Settings
                stack += Route.Sources(SourceEditor.PickService)
            },
            onContinue = {
                welcome = false
                onOnboarded()
            },
        )
        return
    }

    val tabs = listOf(
        Tab(Route.Home, t("home"), Icons.Rounded.Home),
        Tab(Route.Library, t("library"), Icons.Rounded.LibraryMusic),
        Tab(Route.Search, t("search"), Icons.Rounded.Search),
        Tab(Route.Radio, t("radio"), Icons.Rounded.Radio),
        Tab(Route.Settings, t("settings"), Icons.Rounded.Settings),
    )

    CompositionLocalProvider(LocalFolderPicker provides pickFolder) {
    Box(Modifier.fillMaxSize()) {
        Scaffold(
            snackbarHost = { SnackbarHost(snackbar) },
            bottomBar = {
                Column {
                    if (network?.offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED) {
                        Banner(t("offline_mode_on"), t("offline_mode_turn_off")) { viewModel.setOffline(false) }
                    }
                    jobs.values.firstOrNull { !it.automatic }?.let { job -> JobBar(job) }
                    if (track != null) {
                        MiniPlayer(
                            track = track,
                            playing = playing,
                            playhead = playhead,
                            cover = viewModel::cover,
                            onToggle = viewModel::toggle,
                            onNext = viewModel::next,
                            onOpen = { expanded = true },
                        )
                    }
                    NavigationBar {
                        val root = stack.first()
                        tabs.forEach { tab ->
                            NavigationBarItem(
                                selected = root == tab.route,
                                onClick = { stack.clear(); stack += tab.route },
                                icon = { Icon(tab.icon, null) },
                                label = { Text(tab.label, maxLines = 1) },
                            )
                        }
                    }
                }
            },
        ) { padding ->
            val current = track?.key
            when (route) {
                Route.Home -> HomeScreen(
                    viewModel, capabilities, library.tracks.size, padding,
                    onAlbum = { open(Route.Album(it)) },
                    onCatalog = { open(Route.Catalog(it)) },
                )
                Route.Library -> LibraryScreen(
                    library, current, favorites, viewModel::cover, actions, padding,
                    onAlbum = { open(Route.Album(it)) },
                    onArtist = { open(Route.Artist(it)) },
                    onPlaylist = { open(Route.Playlist(it.id)) },
                    onNewPlaylist = { viewModel.createPlaylist(it, emptyList()) },
                )
                Route.Search -> SearchScreen(
                    search = viewModel::search,
                    current = current,
                    favorites = favorites,
                    cover = viewModel::cover,
                    actions = actions,
                    padding = padding,
                    onAlbum = { open(Route.Album(it)) },
                )
                Route.Radio -> RadioScreen(viewModel, padding)
                Route.Settings -> SettingsScreen(viewModel, padding) { open(Route.Sources(it)) }
                is Route.Album -> DetailScreen(
                    title = route.album.title,
                    subtitle = route.album.artist,
                    art = Art.Album(route.album.id),
                    reloadKey = route.album.id,
                    load = { viewModel.albumTracks(route.album.id) },
                    current, favorites, viewModel::cover, actions, padding,
                    onShuffle = viewModel::shuffle,
                    onBack = ::back,
                )
                is Route.Artist -> DetailScreen(
                    title = route.artist.name,
                    subtitle = null,
                    art = Art.Artist(route.artist.key),
                    reloadKey = route.artist.key,
                    load = { viewModel.artistTracks(route.artist.key) },
                    current, favorites, viewModel::cover, actions, padding,
                    onShuffle = viewModel::shuffle,
                    onBack = ::back,
                    round = true,
                )
                is Route.Playlist -> {
                    val playlist = library.playlists.firstOrNull { it.id == route.id }
                    if (playlist == null) {
                        LaunchedEffect(route.id) { back() }
                    } else {
                        PlaylistScreen(playlist, viewModel, current, favorites, actions, padding, ::back)
                    }
                }
                is Route.Catalog -> CatalogScreen(
                    route.item, viewModel, current, favorites, actions, padding,
                    onCatalog = { open(Route.Catalog(it)) },
                    onBack = ::back,
                )
                is Route.Sources -> when (val editor = route.editor) {
                    SourceEditor.PickService -> ServicePicker(services, onPick = {
                        back()
                        open(Route.Sources(SourceEditor.New(it)))
                    }, onBack = ::back)
                    else -> SourceForm(viewModel, editor, onDone = ::back)
                }
            }
        }
        AnimatedVisibility(
            visible = expanded && track != null,
            enter = slideInVertically(MaterialTheme.motionScheme.defaultSpatialSpec()) { it },
            exit = slideOutVertically(MaterialTheme.motionScheme.fastSpatialSpec()) { it },
        ) {
            if (track != null) {
                NowPlaying(
                    track = track,
                    player = player,
                    playhead = playhead,
                    favorite = track.key in favorites,
                    queue = queue,
                    cover = viewModel::cover,
                    onClose = { expanded = false },
                    viewModel = viewModel,
                )
            }
        }
    }
    }

    adding?.let { tracks ->
        PlaylistPicker(
            playlists = library.playlists,
            cover = viewModel::cover,
            onDismiss = { adding = null },
            onPick = {
                viewModel.addToPlaylist(it, tracks)
                adding = null
            },
            onNew = {
                viewModel.createPlaylist(it, tracks)
                adding = null
            },
        )
    }
}

@Composable
private fun Banner(text: String, action: String, onAction: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.tertiaryContainer) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = onAction) { Text(action) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun JobBar(job: JobProgress) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            val name = t(KopuzViewModel.jobKey(job.kind))
            val count = if (job.hasTotal() && job.total > 0) " ${job.current}/${job.total}" else ""
            Text(name + count, style = MaterialTheme.typography.labelMedium)
            if (job.hasTotal() && job.total > 0) {
                LinearWavyProgressIndicator(progress = { job.current.toFloat() / job.total }, modifier = Modifier.fillMaxWidth())
            } else {
                LinearWavyProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/** First run: what Kopuz is, and where its music comes from. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Welcome(onAddSource: () -> Unit, onContinue: () -> Unit) {
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars).padding(32.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(
                Icons.Rounded.LibraryMusic, null,
                Modifier.size(96.dp),
                tint = MaterialTheme.colorScheme.primary,
            )
            Spacer(Modifier.height(24.dp))
            Text(t("welcome_title"), style = MaterialTheme.typography.displaySmall)
            Spacer(Modifier.height(12.dp))
            Text(
                t("onboarding_welcome_blurb"),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(32.dp))
            Button(onClick = onContinue, shapes = ButtonDefaults.shapes(), modifier = Modifier.fillMaxWidth()) {
                Text(t("source_on_this_device"))
            }
            Spacer(Modifier.height(8.dp))
            FilledTonalButton(onClick = onAddSource, shapes = ButtonDefaults.shapes(), modifier = Modifier.fillMaxWidth()) {
                Text(t("add_source"))
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PlaylistScreen(
    playlist: PlaylistInfo,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    onBack: () -> Unit,
) {
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val removable = capabilities.playlists != PlaylistCapability.PLAYLIST_CAPABILITY_NONE
    DetailScreen(
        title = playlist.name,
        subtitle = null,
        art = Art.Playlist(playlist.id),
        reloadKey = playlist.trackKeysList,
        load = { viewModel.playlistTracks(playlist) },
        current, favorites, viewModel::cover,
        if (removable) actions.copy(removeAt = { viewModel.removeFromPlaylist(playlist, it) }) else actions,
        padding,
        onShuffle = viewModel::shuffle,
        onBack = onBack,
        menu = { close ->
            DropdownMenuItem(text = { Text(t("rename_playlist")) }, onClick = { close(); renaming = true })
            DropdownMenuItem(text = { Text(t("delete_playlist")) }, onClick = { close(); deleting = true })
        },
    )
    if (renaming) {
        NameDialog(t("rename_playlist"), playlist.name, t("save"), { renaming = false }) {
            viewModel.renamePlaylist(playlist, it)
            renaming = false
        }
    }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text(t("delete_playlist")) },
            text = { Text(playlist.name) },
            confirmButton = {
                TextButton(onClick = {
                    deleting = false
                    viewModel.deletePlaylist(playlist)
                    onBack()
                }) { Text(t("delete")) }
            },
            dismissButton = { TextButton(onClick = { deleting = false }) { Text(t("cancel")) } },
        )
    }
}

private enum class LibraryTab(val label: String) { Tracks("tracks"), Albums("albums"), Artists("artists"), Playlists("playlists") }

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun LibraryScreen(
    library: LibraryState,
    current: String?,
    favorites: Set<String>,
    cover: CoverLoader,
    actions: TrackActions,
    outer: PaddingValues,
    onAlbum: (AlbumInfo) -> Unit,
    onArtist: (ArtistInfo) -> Unit,
    onPlaylist: (PlaylistInfo) -> Unit,
    onNewPlaylist: (String) -> Unit,
) {
    var naming by remember { mutableStateOf(false) }
    if (naming) {
        NameDialog(t("add_playlist"), "", t("create"), { naming = false }) {
            onNewPlaylist(it)
            naming = false
        }
    }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    var tab by rememberSaveable { mutableStateOf(LibraryTab.Tracks) }
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            Column {
                LargeFlexibleTopAppBar(
                    title = { Text(t("library")) },
                    subtitle = if (library.tracks.isNotEmpty()) {
                        { Text(t("track_count", "count" to library.tracks.size)) }
                    } else {
                        null
                    },
                    scrollBehavior = scroll,
                )
                PrimaryTabRow(selectedTabIndex = tab.ordinal) {
                    LibraryTab.entries.forEach {
                        Tab(selected = tab == it, onClick = { tab = it }, text = { Text(t(it.label)) })
                    }
                }
            }
        },
    ) { padding ->
        when {
            library.loading -> Centered(padding) { LoadingIndicator() }
            library.error != null && library.tracks.isEmpty() -> Centered(padding) {
                Message(t("error_server_not_configured"), library.error)
            }
            library.tracks.isEmpty() -> Centered(padding) {
                Message(t("no_tracks_in_library"), t("no_music_folders"))
            }
            else -> when (tab) {
                LibraryTab.Tracks -> LazyColumn(contentPadding = padding) {
                    itemsIndexed(library.tracks, key = { _, t -> t.key }) { index, t ->
                        TrackRow(library.tracks, index, t.key == current, t.key in favorites, cover, actions)
                    }
                }
                LibraryTab.Albums -> LazyVerticalGrid(
                    columns = GridCells.Adaptive(160.dp),
                    contentPadding = PaddingValues(
                        start = 16.dp, end = 16.dp,
                        top = padding.calculateTopPadding() + 8.dp,
                        bottom = padding.calculateBottomPadding() + 16.dp,
                    ),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    items(library.albums, key = { it.id }) { album ->
                        Column(Modifier.clickable { onAlbum(album) }) {
                            Cover(
                                Art.Album(album.id), hq = false, cover = cover,
                                shape = MaterialTheme.shapes.large,
                                modifier = Modifier.fillMaxWidth().aspectRatio(1f),
                            )
                            Spacer(Modifier.height(8.dp))
                            Text(album.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                album.artist, style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1, overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
                LibraryTab.Artists -> LazyColumn(contentPadding = padding) {
                    items(library.artists, key = { it.key }) { artist ->
                        ListItem(
                            modifier = Modifier.clickable { onArtist(artist) },
                            headlineContent = { Text(artist.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            supportingContent = { Text(t("track_count", "count" to artist.trackCount)) },
                            leadingContent = {
                                Cover(Art.Artist(artist.key), false, cover, CircleShape, Modifier.size(56.dp), Icons.Rounded.Person)
                            },
                        )
                    }
                }
                LibraryTab.Playlists -> LazyColumn(contentPadding = padding) {
                    item(key = "new") {
                        ListItem(
                            modifier = Modifier.clickable { naming = true },
                            headlineContent = { Text(t("add_playlist")) },
                            leadingContent = {
                                Box(Modifier.size(56.dp), contentAlignment = Alignment.Center) { Icon(Icons.Rounded.Add, null) }
                            },
                        )
                    }
                    items(library.playlists, key = { it.id }) { playlist ->
                        ListItem(
                            modifier = Modifier.clickable { onPlaylist(playlist) },
                            headlineContent = { Text(playlist.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            supportingContent = {
                                Text(t("track_count", "count" to playlist.trackKeysCount))
                            },
                            leadingContent = {
                                Cover(
                                    Art.Playlist(playlist.id), false, cover, MaterialTheme.shapes.medium,
                                    Modifier.size(56.dp), Icons.AutoMirrored.Rounded.QueueMusic,
                                )
                            },
                        )
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun DetailScreen(
    title: String,
    subtitle: String?,
    art: Art,
    reloadKey: Any,
    load: suspend () -> List<TrackInfo>,
    current: String?,
    favorites: Set<String>,
    cover: CoverLoader,
    actions: TrackActions,
    outer: PaddingValues,
    onShuffle: (List<TrackInfo>) -> Unit,
    onBack: () -> Unit,
    round: Boolean = false,
    menu: (@Composable (close: () -> Unit) -> Unit)? = null,
) {
    val tracks by produceState<List<TrackInfo>?>(null, art, reloadKey) { value = load() }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                subtitle = subtitle?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
                navigationIcon = {
                    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) }
                },
                actions = {
                    if (menu != null) {
                        var open by remember { mutableStateOf(false) }
                        Box {
                            IconButton(onClick = { open = true }) { Icon(Icons.Rounded.MoreVert, t("more_actions_for", "name" to title)) }
                            DropdownMenu(expanded = open, onDismissRequest = { open = false }) { menu { open = false } }
                        }
                    }
                },
                scrollBehavior = scroll,
            )
        },
    ) { padding ->
        val list = tracks
        if (list == null) {
            Centered(padding) { LoadingIndicator() }
            return@Scaffold
        }
        LazyColumn(contentPadding = padding) {
            item(key = "header") {
                Column(
                    Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Cover(
                        art, hq = true, cover = cover,
                        shape = if (round) CircleShape else RoundedCornerShape(28.dp),
                        modifier = Modifier.fillMaxWidth(0.62f).aspectRatio(1f),
                        placeholder = if (round) Icons.Rounded.Person else Icons.Rounded.LibraryMusic,
                    )
                    Spacer(Modifier.height(16.dp))
                    Text(
                        t("track_count", "count" to list.size),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(16.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Button(
                            onClick = { if (list.isNotEmpty()) actions.play(list, 0) },
                            shapes = ButtonDefaults.shapes(),
                            enabled = list.isNotEmpty(),
                        ) {
                            Icon(Icons.Rounded.PlayArrow, null, Modifier.size(ButtonDefaults.IconSize))
                            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                            Text(t("play"))
                        }
                        FilledTonalButton(
                            onClick = { if (list.isNotEmpty()) onShuffle(list) },
                            shapes = ButtonDefaults.shapes(),
                            enabled = list.isNotEmpty(),
                        ) {
                            Icon(Icons.Rounded.Shuffle, null, Modifier.size(ButtonDefaults.IconSize))
                            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                            Text(t("shuffle"))
                        }
                    }
                }
            }
            itemsIndexed(list, key = { i, t -> "$i:${t.key}" }) { index, t ->
                TrackRow(list, index, t.key == current, t.key in favorites, cover, actions)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SearchScreen(
    search: suspend (String) -> SearchResults?,
    current: String?,
    favorites: Set<String>,
    cover: CoverLoader,
    actions: TrackActions,
    padding: PaddingValues,
    onAlbum: (AlbumInfo) -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    var results by remember { mutableStateOf<SearchResults?>(null) }
    LaunchedEffect(query) {
        if (query.isBlank()) {
            results = null
            return@LaunchedEffect
        }
        delay(250)
        results = search(query)
    }
    Column(Modifier.fillMaxSize().padding(bottom = padding.calculateBottomPadding())) {
        SearchBarDefaults.InputField(
            query = query,
            onQueryChange = { query = it },
            onSearch = { },
            expanded = false,
            onExpandedChange = { },
            placeholder = { Text(t("search_placeholder")) },
            leadingIcon = { Icon(Icons.Rounded.Search, null) },
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = padding.calculateTopPadding())
                .padding(horizontal = 16.dp, vertical = 12.dp),
        )
        val found = results
        when {
            query.isBlank() -> Unit
            found == null -> Centered(PaddingValues()) { LoadingIndicator() }
            found.tracksCount == 0 && found.albumsCount == 0 -> Centered(PaddingValues()) {
                Message(t("no_tracks_found"), null)
            }
            else -> LazyColumn {
                items(found.albumsList, key = { "album:${it.id}" }) { album ->
                    ListItem(
                        modifier = Modifier.clickable { onAlbum(album) },
                        headlineContent = { Text(album.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        supportingContent = { Text(album.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        leadingContent = {
                            Cover(Art.Album(album.id), false, cover, MaterialTheme.shapes.medium, Modifier.size(56.dp), Icons.Rounded.LibraryMusic)
                        },
                    )
                }
                itemsIndexed(found.tracksList, key = { i, t -> "track:$i:${t.key}" }) { index, t ->
                    TrackRow(found.tracksList, index, t.key == current, t.key in favorites, cover, actions)
                }
            }
        }
    }
}
