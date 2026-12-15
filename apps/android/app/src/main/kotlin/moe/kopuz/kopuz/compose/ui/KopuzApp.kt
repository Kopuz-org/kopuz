@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material.icons.rounded.Menu
import androidx.compose.material.icons.automirrored.rounded.MenuOpen
import androidx.compose.material3.IconButtonDefaults
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.togetherWith
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.AnimatedContent
import androidx.activity.BackEventCompat
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.WideNavigationRail
import androidx.compose.material3.WideNavigationRailItem
import androidx.compose.material3.WideNavigationRailValue
import androidx.compose.material3.rememberWideNavigationRailState
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.material.icons.rounded.History
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass.SearchSuggestion
import kopuz.v1.KopuzOuterClass.CatalogItemKind
import kopuz.v1.KopuzOuterClass.ArtistPresentation
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.searchIn
import moe.kopuz.kopuz.compose.openListenLink
import moe.kopuz.kopuz.compose.suggestions
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Sell
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.vector.ImageVector
import kopuz.v1.KopuzOuterClass.CatalogItem
import kopuz.v1.KopuzOuterClass.JobProgress
import kopuz.v1.KopuzOuterClass.OfflineMode
import kopuz.v1.KopuzOuterClass.PlaylistCapability
import kopuz.v1.KopuzOuterClass.QueueContext
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.clickable
import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.LazyListScope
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
import androidx.compose.material.icons.rounded.Check
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.unit.IntOffset
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideInHorizontally
import moe.kopuz.kopuz.compose.genres
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.ListItem
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.material3.ShortNavigationBarDefaults
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalToggleButton
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.Scaffold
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
import moe.kopuz.kopuz.compose.filtered
import moe.kopuz.kopuz.compose.LibraryState
import moe.kopuz.kopuz.compose.PlaylistWidget
import moe.kopuz.kopuz.compose.identifySong
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.ui.platform.LocalContext

private sealed interface Route {
    data object Home : Route
    data object Library : Route
    data object Search : Route
    data object Radio : Route
    data object Settings : Route
    data class Album(val id: String) : Route
    data class Artist(val key: String) : Route
    data object Genres : Route
    data class Genre(val name: String) : Route
    data object Folders : Route
    data class Folder(val path: String, val name: String) : Route
    data object Favorites : Route
    data object Activity : Route
    data object Podcasts : Route
    data object Downloads : Route
    data object DownloaderSettings : Route
    data class SettingsSub(val page: SettingsPage) : Route
    data class Playlist(val id: String) : Route
    data class Catalog(val item: CatalogItem) : Route
    data class Sources(val editor: SourceEditor) : Route
}

// AnimatedContent keeps both destinations composed. Each must retain its own saved scroll state.
private data class Page(val route: Route, val depth: Int) {
    val stateKey = pageKey(depth, route)
}

private data class Tab(val route: Route, val label: String, val icon: ImageVector)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun KopuzApp(
    viewModel: KopuzViewModel,
    onboarded: Boolean,
    onOnboarded: () -> Unit,
    pickFolder: ((String?) -> Unit) -> Unit,
    shortcut: String? = null,
    onShortcut: () -> Unit = {},
) {
    val library by viewModel.library.collectAsStateWithLifecycle()
    val player by viewModel.player.collectAsStateWithLifecycle()
    val playhead = viewModel.playhead
    val favorites by viewModel.favorites.collectAsStateWithLifecycle()
    val queue by viewModel.queue.collectAsStateWithLifecycle()
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val network by viewModel.network.collectAsStateWithLifecycle()
    val jobs by viewModel.jobs.collectAsStateWithLifecycle()
    val services by viewModel.services.collectAsStateWithLifecycle()
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    var expanded by rememberSaveable { mutableStateOf(false) }
    var welcome by rememberSaveable { mutableStateOf(!onboarded) }
    val stack = remember { mutableStateListOf<Route>(Route.Home) }
    var adding by remember { mutableStateOf<List<TrackInfo>?>(null) }
    var trackDialog by remember { mutableStateOf<TrackDialog?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val track = player?.takeIf { it.hasRow() }?.row
    val playing = player?.phase == Phase.PHASE_PLAYING
    val destination = Page(stack.last(), stack.lastIndex)

    LaunchedEffect(Unit) { viewModel.notices.collect { snackbar.showSnackbar(it) } }
    val context = LocalContext.current
    var choosing by rememberSaveable { mutableStateOf<Int?>(null) }
    choosing?.let { id ->
        PlaylistPicker(library.playlists, viewModel::cover, { choosing = null }, {
            PlaylistWidget.bind(context, id, it)
            choosing = null
        }, null)
    }
    LaunchedEffect(shortcut, library.loading, library.tracks.isNotEmpty()) {
        when (shortcut) {
            null -> return@LaunchedEffect
            "identify" -> identifySong(context)
            "search" -> { expanded = false; stack.clear(); stack += Route.Search }
            "library" -> { expanded = false; stack.clear(); stack += Route.Library }
            "shuffle" -> {
                if (library.tracks.isEmpty()) return@LaunchedEffect
                viewModel.shuffle(library.tracks)
                expanded = true
            }
            else -> if (shortcut.startsWith("voice:")) {
                if (library.loading) return@LaunchedEffect
                if (!moe.kopuz.kopuz.KopuzBrowserService.playSearch(shortcut.removePrefix("voice:"))) {
                    moe.kopuz.kopuz.MediaSessionHelper.showNotReady()
                }
            } else if (shortcut.startsWith("playlist:") || shortcut.startsWith("choose:")) {
                if (library.loading) return@LaunchedEffect
                val id = shortcut.substringAfter(':').toIntOrNull()
                if (id != null && PlaylistWidget.active(context, id)) {
                    val target = PlaylistWidget.target(context, id)
                    val item = library.playlists.find { it.id == target }
                    if (item == null || shortcut.startsWith("choose:")) {
                        if (library.playlists.isEmpty()) viewModel.notify(t("no_playlists_yet"))
                        else choosing = id
                    } else {
                        viewModel.playContext(QueueContext.newBuilder().setPlaylist(QueueContext.Id.newBuilder().setId(item.id)).build())
                    }
                }
            } else if (shortcut.startsWith("shared:")) {
                val text = shortcut.removePrefix("shared:")
                val link = Regex("https?://\\S+").find(text)?.value ?: text
                val opened = viewModel.attempt { openListenLink(link) }.isSuccess
                if (!opened) {
                    viewModel.pendingSearch.value = text
                    expanded = false
                    stack.clear()
                    stack += Route.Search
                }
            }
        }
        onShortcut()
    }

    val actions = TrackActions(
        play = viewModel::play,
        playNext = viewModel::playNext,
        addToQueue = viewModel::addToQueue,
        toggleFavorite = viewModel::toggleFavorite,
        openAlbum = { t -> if (t.albumId.isNotBlank()) stack += Route.Album(t.albumId) },
        openArtist = { t ->
            t.creditsList.firstNotNullOfOrNull { it.key.takeIf { _ -> it.hasKey() } }?.let { stack += Route.Artist(it) }
        },
        saveSelection = if (capabilities.playlists != PlaylistCapability.PLAYLIST_CAPABILITY_NONE) {
            { tracks -> adding = tracks }
        } else null,
        addToPlaylist = if (capabilities.playlists != PlaylistCapability.PLAYLIST_CAPABILITY_NONE) {
            { t -> adding = listOf(t) }
        } else {
            null
        },
        startRadio = if (capabilities.trackRadio) viewModel::trackRadio else null,
        download = if (capabilities.downloads) { t -> viewModel.download(listOf(t.key)) } else null,
        more = { t, close -> TrackMenuExtras(viewModel, capabilities, t, close) { trackDialog = it } },
    )

    fun open(next: Route) {
        stack += next
    }

    val pages = rememberSaveableStateHolder()

    fun back() {
        if (stack.size > 1) pages.removeState(pageKey(stack.lastIndex, stack.removeAt(stack.lastIndex)))
    }

    val nav = Navigate(
        album = { open(Route.Album(it)) },
        artist = { open(Route.Artist(it)) },
        genre = { open(Route.Genre(it)) },
        folder = { path, name -> open(Route.Folder(path, name)) },
        back = ::back,
    )

    val haptics = rememberHaptics()
    var backProgress by remember { mutableFloatStateOf(0f) }
    PredictiveBackHandler(enabled = expanded) { events ->
        try {
            events.collect { backProgress = it.progress }
            expanded = false
        } finally {
            backProgress = 0f
        }
    }
    var pageBack by remember { mutableFloatStateOf(0f) }
    var gestureBack by remember { mutableStateOf(false) }
    var pageEdge by remember { mutableIntStateOf(BackEventCompat.EDGE_LEFT) }
    PredictiveBackHandler(enabled = !expanded && stack.size > 1) { events ->
        try {
            events.collect { event ->
                pageEdge = event.swipeEdge
                pageBack = event.progress
            }
            gestureBack = true
            back()
        } finally {
            pageBack = 0f
        }
    }

    if (welcome) {
        CompositionLocalProvider(LocalFolderPicker provides pickFolder) {
            SetupFlow(viewModel) {
                welcome = false
                stack.clear()
                stack += Route.Home
                onOnboarded()
            }
        }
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
    val reduceMotion = LocalReduceMotion.current
    val wide = LocalConfiguration.current.screenWidthDp >= 600
    fun selectRoute(target: Route) {
        if (stack.first() != target) haptics.tick()
        stack.forEachIndexed { depth, page -> pages.removeState(pageKey(depth, page)) }
        stack.clear()
        stack += target
    }
    fun select(tab: Tab) = selectRoute(tab.route)

    val pageContent: @Composable (PaddingValues) -> Unit = { padding ->
        val current = track?.key
        val enter = MaterialTheme.motionScheme.defaultEffectsSpec<Float>()
        val exit = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
        val slide = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
        val predictive = remember(destination) { gestureBack }
        SideEffect { gestureBack = false }
        AnimatedContent(
            targetState = destination,
            transitionSpec = {
                val direction = targetState.depth.compareTo(initialState.depth)
                when {
                    reduceMotion -> EnterTransition.None togetherWith ExitTransition.None
                    predictive -> fadeIn(enter) togetherWith ExitTransition.None
                    initialState.route == Route.Settings && direction > 0 ->
                        slideInHorizontally(slide) { it / 12 } togetherWith ExitTransition.None
                    direction > 0 -> (slideInHorizontally(slide) { it / 6 } + fadeIn(enter)) togetherWith
                        (slideOutHorizontally(slide) { -it / 6 } + fadeOut(exit))
                    direction < 0 -> (slideInHorizontally(slide) { -it / 6 } + fadeIn(enter)) togetherWith
                        (slideOutHorizontally(slide) { it / 6 } + fadeOut(exit))
                    else -> fadeIn(enter) togetherWith fadeOut(exit)
                }
            },
            modifier = Modifier.graphicsLayer {
                val progress = pageBack
                val scale = 1f - progress * 0.1f
                scaleX = scale
                scaleY = scale
                val toward = if (pageEdge == BackEventCompat.EDGE_LEFT) 1f else -1f
                translationX = toward * progress * size.width * 0.05f
                shape = RoundedCornerShape((progress * 32).dp)
                clip = progress > 0f
            },
            label = "page",
        ) { page ->
            pages.SaveableStateProvider(page.stateKey) {
                when (val route = page.route) {
                    Route.Home -> HomeScreen(
                        viewModel, capabilities, library, padding,
                        onAlbum = { open(Route.Album(it.id)) },
                        onCatalog = { open(Route.Catalog(it)) },
                    )
                    Route.Library -> LibraryScreen(
                        library, current, favorites, viewModel::cover, actions, padding,
                        onAlbum = { open(Route.Album(it.id)) },
                        onArtist = { open(Route.Artist(it.key)) },
                        onPlaylist = { open(Route.Playlist(it.id)) },
                        onBrowse = ::open,
                        downloads = capabilities.downloads,
                        viewModel = viewModel,
                    )
                    Route.Search -> SearchScreen(
                        viewModel = viewModel,
                        current = current,
                        favorites = favorites,
                        actions = actions,
                        padding = padding,
                        onAlbum = { open(Route.Album(it.id)) },
                        onCatalog = { open(Route.Catalog(it)) },
                        onGenre = { open(Route.Genre(it)) },
                    )
                    Route.Radio -> RadioScreen(viewModel, padding)
                    Route.Settings -> SettingsScreen(viewModel, padding, onRunSetup = { welcome = true }) { open(Route.SettingsSub(it)) }
                    is Route.SettingsSub -> SettingsPageScreen(
                        route.page, viewModel, padding, ::back,
                        onPage = { open(Route.SettingsSub(it)) },
                        onDownloads = { open(Route.Downloads) },
                    ) { open(Route.Sources(it)) }
                    is Route.Album -> AlbumScreen(route.id, viewModel, current, favorites, actions, padding, nav) { adding = it }
                    is Route.Artist -> if (capabilities.artists == ArtistPresentation.ARTIST_PRESENTATION_REMOTE) {
                        CatalogScreen(
                            CatalogItem.newBuilder().setKind(CatalogItemKind.CATALOG_ITEM_ARTIST).setId(route.key).build(),
                            viewModel, current, favorites, actions, padding,
                            onCatalog = { open(Route.Catalog(it)) },
                            onBack = ::back,
                        )
                    } else {
                        ArtistScreen(route.key, viewModel, current, favorites, actions, padding, nav)
                    }
                    Route.Genres -> GenresScreen(viewModel, padding, nav)
                    is Route.Genre -> GenreScreen(route.name, viewModel, current, favorites, actions, padding, nav)
                    Route.Folders -> FoldersScreen(viewModel, padding, nav)
                    is Route.Folder -> FolderScreen(route.path, route.name, viewModel, current, favorites, actions, padding, nav)
                    Route.Favorites -> FavoritesScreen(viewModel, current, favorites, actions, padding, nav)
                    Route.Activity -> ActivityScreen(viewModel, padding, nav)
                    Route.Podcasts -> Podcasts(viewModel, padding, actions, current, favorites, ::back) { open(Route.Catalog(it)) }
                    Route.Downloads -> DownloadsScreen(viewModel, current, favorites, actions, padding, nav) { open(Route.DownloaderSettings) }
                    Route.DownloaderSettings -> DownloaderSettingsScreen(viewModel, padding, ::back)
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
                        }, onBack = ::back, outer = padding)
                        is SourceEditor.Tools -> SourceToolsScreen(editor.source, viewModel, padding, ::back)
                        else -> SourceForm(viewModel, editor, onDone = ::back, outer = padding)
                    }
                }
            }
        }
    }

    Box(Modifier.fillMaxSize()) {
        if (wide) {
            val activeRoute = stack.last()
            val rootRoute = stack.first()
            val desktopDestinations = buildList {
                add(DesktopNavDestination("home", t("home"), Icons.Rounded.Home, rootRoute == Route.Home && activeRoute !is Route.Playlist) { selectRoute(Route.Home) })
                add(DesktopNavDestination("search", t("search"), Icons.Rounded.Search, rootRoute == Route.Search) { selectRoute(Route.Search) })
                add(DesktopNavDestination("library", t("library"), Icons.Rounded.LibraryMusic, rootRoute == Route.Library && activeRoute !is Route.Playlist && activeRoute != Route.Activity && activeRoute != Route.Favorites) { selectRoute(Route.Library) })
                add(DesktopNavDestination("radio", t("radio"), Icons.Rounded.Radio, rootRoute == Route.Radio) { selectRoute(Route.Radio) })
                add(DesktopNavDestination("activity", t("activity"), Icons.Rounded.BarChart, activeRoute == Route.Activity) { selectRoute(Route.Activity) })
                add(DesktopNavDestination("favorites", t("favorites"), Icons.Rounded.Favorite, activeRoute == Route.Favorites) { selectRoute(Route.Favorites) })
                if (capabilities.downloads) {
                    add(DesktopNavDestination("downloads", t("downloads"), Icons.Rounded.Download, activeRoute == Route.Downloads) { selectRoute(Route.Downloads) })
                }
            }
            CompositionLocalProvider(LocalDesktopTablet provides true) {
                TabletDesktopShell(
                    viewModel = viewModel,
                    destinations = desktopDestinations,
                    playlists = library.playlists,
                    activePlaylistId = (activeRoute as? Route.Playlist)?.id,
                    settingsSelected = rootRoute == Route.Settings || activeRoute is Route.SettingsSub,
                    canGoBack = stack.size > 1,
                    onBack = ::back,
                    onOpenPlaylist = { playlist ->
                        if ((stack.last() as? Route.Playlist)?.id != playlist.id) {
                            open(Route.Playlist(playlist.id))
                        }
                    },
                    onOpenSettings = { selectRoute(Route.Settings) },
                    onSearchQuery = { query ->
                        viewModel.pendingSearch.value = query
                        if (stack.last() != Route.Search && query.isNotBlank()) {
                            selectRoute(Route.Search)
                        }
                    },
                    sources = sources,
                    capabilities = capabilities,
                    track = track,
                    player = player,
                    playhead = playhead,
                    favorite = track != null && track.key in favorites,
                    queue = queue,
                    actions = actions,
                    offlineMode = network?.offlineMode,
                    activeJob = jobs.values.firstOrNull { !it.automatic },
                    snackbar = snackbar,
                    onOpenNowPlaying = { if (track != null) expanded = true },
                ) {
                    pageContent(PaddingValues(0.dp))
                }
            }
        } else {
            val kopuz = kopuzLook()
            val entries = tabs.map { tab -> NavEntry(tab.label, tab.icon, stack.first() == tab.route) { select(tab) } }
            Scaffold(
                modifier = Modifier.fillMaxSize(),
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
                                favorite = track.key in favorites,
                                onFavorite = { viewModel.toggleFavorite(track.key) },
                                onToggle = viewModel::toggle,
                                onNext = viewModel::next,
                                onOpen = { expanded = true },
                                onPrevious = viewModel::previous,
                            )
                        }
                        if (kopuz) {
                            KopuzTabBar(entries)
                        } else ShortNavigationBar(
                            containerColor = if (track != null) MaterialTheme.colorScheme.background else ShortNavigationBarDefaults.containerColor,
                        ) {
                            val root = stack.first()
                            tabs.forEach { tab ->
                                ShortNavigationBarItem(
                                    selected = root == tab.route,
                                    onClick = { select(tab) },
                                    icon = { Icon(tab.icon, null) },
                                    label = { Text(tab.label, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                                )
                            }
                        }
                    }
                },
            ) { padding ->
                pageContent(padding)
            }
        }
        AnimatedVisibility(
            visible = expanded && track != null,
            enter = if (reduceMotion) EnterTransition.None else slideInVertically(MaterialTheme.motionScheme.defaultSpatialSpec()) { it },
            exit = if (reduceMotion) ExitTransition.None else slideOutVertically(MaterialTheme.motionScheme.fastSpatialSpec()) { it },
        ) {
            if (track != null) {
                Box(
                    Modifier.graphicsLayer {
                        val scale = 1f - backProgress * 0.1f
                        scaleX = scale
                        scaleY = scale
                        shape = RoundedCornerShape((backProgress * 48).dp)
                        clip = backProgress > 0f
                    },
                ) {
                NowPlaying(
                    track = track,
                    player = player,
                    playhead = playhead,
                    favorite = track.key in favorites,
                    queue = queue,
                    cover = viewModel::cover,
                    onClose = { expanded = false },
                    viewModel = viewModel,
                    actions = actions,
                    playingFrom = player?.queue?.takeIf { it.hasContext() }?.context?.let { context ->
                        when (context.kindCase) {
                            QueueContext.KindCase.ALBUM -> track.album.ifBlank { null }
                            QueueContext.KindCase.GENRE -> context.genre.name
                            QueueContext.KindCase.PLAYLIST -> library.playlists.firstOrNull { it.id == context.playlist.id }?.name
                            QueueContext.KindCase.ARTIST_KEY -> library.artists.firstOrNull { it.key == context.artistKey }?.name ?: track.artist
                            QueueContext.KindCase.TRACK_RADIO, QueueContext.KindCase.ALBUM_RADIO, QueueContext.KindCase.ARTIST_RADIO,
                            QueueContext.KindCase.PLAYLIST_RADIO, QueueContext.KindCase.MIX_RADIO -> t("radio")
                            else -> null
                        }
                    },
                    onPlayingFrom = player?.queue?.takeIf { it.hasContext() }?.context?.let { context ->
                        val target = when (context.kindCase) {
                            QueueContext.KindCase.ALBUM -> Route.Album(context.album.id)
                            QueueContext.KindCase.GENRE -> Route.Genre(context.genre.name)
                            QueueContext.KindCase.PLAYLIST -> Route.Playlist(context.playlist.id)
                            QueueContext.KindCase.ARTIST_KEY -> Route.Artist(context.artistKey)
                            else -> null
                        }
                        target?.let { { expanded = false; open(it) } }
                    },
                )
                }
            }
        }
    }
    }

    TrackDialogHost(viewModel, trackDialog) { trackDialog = null }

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
internal fun Banner(text: String, action: String, onAction: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.tertiaryContainer, contentColor = MaterialTheme.colorScheme.onTertiaryContainer) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            TextButton(
                onClick = onAction,
                colors = androidx.compose.material3.ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onTertiaryContainer),
            ) { Text(action) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun JobBar(job: JobProgress) {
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

/** How the Tracks tab lists the library; `Library` keeps the order the daemon gave. */
private enum class TrackOrder(val label: String) {
    Library("sort_none"),
    Title("sort_field_title"),
    Artist("sort_field_artist"),
    Album("sort_field_album"),
    Duration("sort_field_duration"),
    ;

    fun apply(tracks: List<TrackInfo>, descending: Boolean): List<TrackInfo> {
        val comparator: Comparator<TrackInfo> = when (this) {
            Library -> return if (descending) tracks.asReversed() else tracks
            Title -> compareBy(String.CASE_INSENSITIVE_ORDER) { it.title }
            Artist -> compareBy<TrackInfo, String>(String.CASE_INSENSITIVE_ORDER) { it.artist }
                .thenBy(String.CASE_INSENSITIVE_ORDER) { it.album }
                .thenBy { it.discNumber }.thenBy { it.trackNumber }
            Album -> compareBy<TrackInfo, String>(String.CASE_INSENSITIVE_ORDER) { it.album }
                .thenBy { it.discNumber }.thenBy { it.trackNumber }
            Duration -> compareBy { it.durationMs }
        }
        return tracks.sortedWith(if (descending) comparator.reversed() else comparator)
    }
}

private enum class LibraryTab(val label: String) { Tracks("tracks"), Albums("albums"), Artists("artists"), Playlists("playlists") }

@Composable
private fun LibrarySections(tab: LibraryTab, onSelect: (LibraryTab) -> Unit) {
    if (kopuzLook()) {
        PrimaryTabRow(selectedTabIndex = tab.ordinal) {
            LibraryTab.entries.forEach { section ->
                Tab(selected = tab == section, onClick = { onSelect(section) }, text = { Text(t(section.label)) })
            }
        }
        return
    }
    val haptics = rememberHaptics()
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
    ) {
        LibraryTab.entries.forEach { section ->
            val active = tab == section
            FilledTonalToggleButton(
                checked = active,
                onCheckedChange = { if (!active) { haptics.tick(); onSelect(section) } },
                shapes = when (section) {
                    LibraryTab.Tracks -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                    LibraryTab.Playlists -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
                contentPadding = PaddingValues(horizontal = 4.dp),
                modifier = Modifier.weight(1f).semantics { role = Role.Tab; selected = active },
            ) {
                Text(t(section.label), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@Composable
private fun LibraryPlayback(onPlay: () -> Unit, onShuffle: () -> Unit, modifier: Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
        Button(
            onClick = onPlay,
            modifier = Modifier.weight(1f).heightIn(min = 48.dp),
            shapes = ButtonDefaults.shapes(
                shape = ButtonGroupDefaults.connectedLeadingButtonShape,
                pressedShape = ButtonGroupDefaults.connectedLeadingButtonPressShape,
            ),
        ) {
            Icon(Icons.Rounded.PlayArrow, null, Modifier.size(ButtonDefaults.IconSize))
            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
            Text(t("play"), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        FilledTonalButton(
            onClick = onShuffle,
            modifier = Modifier.weight(1f).heightIn(min = 48.dp),
            shapes = ButtonDefaults.shapes(
                shape = ButtonGroupDefaults.connectedTrailingButtonShape,
                pressedShape = ButtonGroupDefaults.connectedTrailingButtonPressShape,
            ),
        ) {
            Icon(Icons.Rounded.Shuffle, null, Modifier.size(ButtonDefaults.IconSize))
            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
            Text(t("shuffle"), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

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
    onBrowse: (Route) -> Unit,
    downloads: Boolean,
    viewModel: KopuzViewModel,
) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    var openFolders by rememberSaveable { mutableStateOf(setOf<String>()) }
    var folderMenu by remember { mutableStateOf<kopuz.v1.KopuzOuterClass.PlaylistFolderInfo?>(null) }
    folderMenu?.let { folder -> FolderDialog(folder, viewModel) { folderMenu = null } }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val classic = kopuzLook()
    val desktop = LocalDesktopTablet.current
    var tab by rememberSaveable { mutableStateOf(LibraryTab.Tracks) }
    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        contentWindowInsets = pageInsets(outer),
        containerColor = if (desktop) androidx.compose.ui.graphics.Color.Transparent else MaterialTheme.colorScheme.background,
        topBar = {
            Column {
                PageBar(
                    title = {
                        if (classic) Text(t("library"))
                        else Text(t("library"), fontWeight = androidx.compose.ui.text.font.FontWeight.Bold)
                    },
                    subtitle = if (library.tracks.isNotEmpty()) {
                        { Text(t("track_count", "count" to library.tracks.size)) }
                    } else {
                        null
                    },
                    actions = {
                        if (classic) {
                            IconButton(onClick = { onBrowse(Route.Favorites) }) { Icon(Icons.Rounded.Favorite, t("favorites")) }
                        } else {
                            FilledTonalIconButton(shapes = IconButtonDefaults.shapes(), onClick = { onBrowse(Route.Favorites) }) {
                                Icon(Icons.Rounded.Favorite, t("favorites"))
                            }
                        }
                        Box {
                            var more by remember { mutableStateOf(false) }
                            IconButton(shapes = IconButtonDefaults.shapes(), onClick = { more = true }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
                            DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                                listOfNotNull(
                                    if (capabilities.podcastPages().isNotEmpty()) {
                                        Triple(Route.Podcasts, "catalog_page_podcasts", Icons.Rounded.Radio)
                                    } else null,
                                    Triple(Route.Genres, "genres", Icons.Rounded.Sell),
                                    Triple(Route.Folders, "folders", Icons.Rounded.Folder),
                                    Triple(Route.Activity, "activity", Icons.Rounded.BarChart),
                                    if (downloads) Triple(Route.Downloads, "downloads", Icons.Rounded.Download) else null,
                                ).forEach { (target, label, icon) ->
                                    DropdownMenuItem(
                                        text = { Text(t(label)) },
                                        leadingIcon = { Icon(icon, null) },
                                        onClick = {
                                            more = false
                                            onBrowse(target)
                                        },
                                    )
                                }
                            }
                        }
                    },
                    scrollBehavior = scroll,
                )
                LibrarySections(tab) { tab = it }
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
                LibraryTab.Tracks -> {
                    var order by rememberSaveable { mutableStateOf(TrackOrder.Library) }
                    var descending by rememberSaveable { mutableStateOf(false) }
                    val sorted = remember(library.tracks, order, descending) { order.apply(library.tracks, descending) }
                    LazyColumn(contentPadding = padding) {
                        item(key = "tools", contentType = "tools") {
                            Row(
                                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                if (classic) {
                                    FilledTonalButton(onClick = { viewModel.shuffle(sorted) }) {
                                        Icon(Icons.Rounded.Shuffle, null, Modifier.size(ButtonDefaults.IconSize))
                                        Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                        Text(t("shuffle"))
                                    }
                                    Spacer(Modifier.weight(1f))
                                } else {
                                    LibraryPlayback(
                                        onPlay = { viewModel.play(sorted, 0) },
                                        onShuffle = { viewModel.shuffle(sorted) },
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                                Box {
                                    var sorting by remember { mutableStateOf(false) }
                                    if (classic) {
                                        TextButton(onClick = { sorting = true }) {
                                            Icon(Icons.AutoMirrored.Rounded.Sort, null, Modifier.size(ButtonDefaults.IconSize))
                                            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                            Text(t(if (order == TrackOrder.Library) "sort_by" else order.label))
                                        }
                                    } else {
                                        FilledTonalIconButton(
                                            onClick = { sorting = true }, shapes = IconButtonDefaults.shapes(),
                                            modifier = Modifier.size(48.dp),
                                        ) {
                                            Icon(Icons.AutoMirrored.Rounded.Sort, t("sort_by") + " · " + t(order.label))
                                        }
                                    }
                                    DropdownMenu(expanded = sorting, onDismissRequest = { sorting = false }) {
                                        TrackOrder.entries.forEach { option ->
                                            DropdownMenuItem(
                                                text = { Text(t(option.label)) },
                                                leadingIcon = { if (option == order) Icon(Icons.Rounded.Check, null) },
                                                onClick = {
                                                    sorting = false
                                                    if (option == order) descending = !descending else { order = option; descending = false }
                                                },
                                            )
                                        }
                                        if (order != TrackOrder.Library) {
                                            HorizontalDivider()
                                            DropdownMenuItem(
                                                text = { Text(t(if (descending) "sort_ascending" else "sort_descending")) },
                                                onClick = { sorting = false; descending = !descending },
                                            )
                                        }
                                    }
                                }
                            }
                        }
                        itemsIndexed(sorted, key = { _, t -> t.key }, contentType = { _, _ -> "track" }) { index, t ->
                            TrackRow(sorted, index, t.key == current, t.key in favorites, cover, actions)
                        }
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
                        val tile = if (classic) Modifier else Modifier.clip(MaterialTheme.shapes.extraLarge)
                            .background(MaterialTheme.colorScheme.surfaceContainer)
                        Column(tile.clickable { onAlbum(album) }.then(if (classic) Modifier else Modifier.padding(8.dp))) {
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
                LibraryTab.Artists -> LazyColumn(
                    contentPadding = padding,
                    modifier = if (classic) Modifier else Modifier.padding(horizontal = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(if (classic) 0.dp else ListItemDefaults.SegmentedGap),
                ) {
                    itemsIndexed(library.artists, key = { _, artist -> artist.key }) { index, artist ->
                        GroupItem(
                            shapes = ListItemDefaults.segmentedShapes(index, library.artists.size),
                            onClick = { onArtist(artist) },
                            supportingContent = { Text(t("track_count", "count" to artist.trackCount)) },
                            leadingContent = {
                                Cover(Art.Artist(artist.key), false, cover, CircleShape, Modifier.size(56.dp), Icons.Rounded.Person)
                            },
                        ) { Text(artist.name, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    }
                }
                LibraryTab.Playlists -> LazyColumn(contentPadding = padding) {
                    playlistRows(
                        library, cover, openFolders,
                        onToggleFolder = { id -> openFolders = if (id in openFolders) openFolders - id else openFolders + id },
                        onPlaylist = onPlaylist,
                        onFolderMenu = { folderMenu = it },
                        header = { PlaylistTools(viewModel) },
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun DetailScreen(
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
    info: String? = null,
    onSubtitle: (() -> Unit)? = null,
    header: @Composable () -> Unit = {},
    below: LazyListScope.() -> Unit = {},
) {
    val tracks by produceState<List<TrackInfo>?>(null, art, reloadKey) { value = load() }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val desktop = LocalDesktopTablet.current
    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        contentWindowInsets = pageInsets(outer),
        containerColor = if (desktop) androidx.compose.ui.graphics.Color.Transparent else MaterialTheme.colorScheme.background,
        topBar = {
            if (!desktop) {
                PageBar(
                    title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    subtitle = subtitle?.let {
                        {
                            Text(
                                it, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                modifier = if (onSubtitle != null) Modifier.clickable(onClick = onSubtitle) else Modifier,
                            )
                        }
                    },
                    navigationIcon = {
                        IconButton(shapes = IconButtonDefaults.shapes(), onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) }
                    },
                    actions = {
                        if (menu != null) {
                            var open by remember { mutableStateOf(false) }
                            Box {
                                IconButton(shapes = IconButtonDefaults.shapes(), onClick = { open = true }) { Icon(Icons.Rounded.MoreVert, t("more_actions_for", "name" to title)) }
                                DropdownMenu(expanded = open, onDismissRequest = { open = false }) { menu { open = false } }
                            }
                        }
                    },
                    scrollBehavior = scroll,
                )
            }
        },
    ) { padding ->
        val list = tracks
        if (list == null) {
            Centered(padding) { LoadingIndicator() }
            return@Scaffold
        }
        LazyColumn(contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp)) {
            item(key = "header") {
                val summary = listOfNotNull(info, t("track_count", "count" to list.size), runtime(list)).joinToString(" · ")
                if (desktop) {
                    val kicker = when (art) {
                        is Art.Album -> t("album")
                        is Art.Playlist -> t("playlists")
                        is Art.Artist -> t("artist")
                        else -> null
                    }
                    QtDesktopHero(
                        art = art,
                        title = title,
                        kicker = kicker,
                        subtitle = subtitle,
                        detail = summary,
                        round = round,
                        cover = cover,
                        onSubtitle = onSubtitle,
                    ) {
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
                        if (menu != null) {
                            var open by remember { mutableStateOf(false) }
                            Box {
                                FilledTonalIconButton(shapes = IconButtonDefaults.shapes(), onClick = { open = true }) {
                                    Icon(Icons.Rounded.MoreVert, t("more_actions_for", "name" to title))
                                }
                                DropdownMenu(expanded = open, onDismissRequest = { open = false }) { menu { open = false } }
                            }
                        }
                    }
                } else {
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Cover(
                            art, hq = true, cover = cover,
                            shape = if (round) CircleShape else MaterialTheme.shapes.extraLarge,
                            modifier = Modifier.fillMaxWidth(0.62f).aspectRatio(1f),
                            placeholder = if (round) Icons.Rounded.Person else Icons.Rounded.LibraryMusic,
                        )
                        Spacer(Modifier.height(16.dp))
                        Text(
                            summary,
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
            }
            item(key = "extra") { header() }
            itemsIndexed(list, key = { i, t -> "$i:${t.key}" }) { index, t ->
                TrackRow(list, index, t.key == current, t.key in favorites, cover, actions)
            }
            below()
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SearchScreen(
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    onAlbum: (AlbumInfo) -> Unit,
    onCatalog: (CatalogItem) -> Unit,
    onGenre: (String) -> Unit,
) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    var query by rememberSaveable { mutableStateOf("") }
    val genres by produceState(emptyList<String>()) { value = viewModel.fetch { genres() }.orEmpty() }
    val history by produceState(emptyList<SearchSuggestion>(), query.isBlank()) {
        if (query.isBlank()) value = viewModel.fetch { suggestions("") }.orEmpty().filter { it.fromHistory }
    }
    val pending by viewModel.pendingSearch.collectAsStateWithLifecycle()
    LaunchedEffect(pending) {
        pending?.let {
            query = it
            viewModel.pendingSearch.value = null
        }
    }
    var filter by rememberSaveable { mutableStateOf<String?>(null) }
    var results by remember { mutableStateOf<SearchResults?>(null) }
    var suggestions by remember { mutableStateOf<List<SearchSuggestion>>(emptyList()) }
    var loadingMore by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(query, filter) {
        if (query.isBlank()) {
            results = null
            suggestions = emptyList()
            return@LaunchedEffect
        }
        delay(250)
        results = null
        launch { suggestions = viewModel.fetch { suggestions(query) }.orEmpty() }
        results = viewModel.fetch { searchIn(query, filter, null) }
    }
    fun more() {
        val found = results ?: return
        if (!found.hasContinuation() || loadingMore) return
        loadingMore = true
        scope.launch {
            viewModel.fetch { searchIn(query, filter, found.continuation) }?.let { next ->
                results = found.toBuilder()
                    .addAllTracks(next.tracksList).addAllAlbums(next.albumsList).addAllShelves(next.shelvesList)
                    .apply { if (next.hasContinuation()) setContinuation(next.continuation) else clearContinuation() }
                    .build()
            }
            loadingMore = false
        }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(top = padding.calculateTopPadding()).padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SearchField(query, { query = it }, t("search_placeholder"), Modifier.weight(1f))
            val context = LocalContext.current
            FilledTonalIconButton(shapes = IconButtonDefaults.shapes(), onClick = { identifySong(context) }) {
                Icon(Icons.Rounded.GraphicEq, t("identify_song"))
            }
        }
        val filters = capabilities.searchFiltersList
        if (filters.isNotEmpty()) {
            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (filters.none { it.id == "all" }) {
                    item(key = "filter-all") { FilterChip(selected = filter == null, onClick = { filter = null }, label = { Text(t("search_filter_all")) }) }
                }
                items(filters, key = { "filter:" + it.id }) { option ->
                    val chosen = filter == option.id || (filter == null && option.id == "all")
                    FilterChip(selected = chosen, onClick = { filter = option.id.takeIf { it != "all" } }, label = { Text(I18n.text(option.label)) })
                }
            }
        }
        val hideGenerated by viewModel.hideGenerated.enabled.collectAsStateWithLifecycle()
        val found = remember(results, hideGenerated) { if (hideGenerated) results?.filtered() else results }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = padding.calculateBottomPadding())) {
            if (query.isNotBlank() && suggestions.isNotEmpty()) {
                item(key = "suggestions") {
                    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(suggestions.take(8), key = { "s:" + it.text }) { suggestion ->
                            AssistChip(
                                onClick = {
                                    if (suggestion.hasItem()) onCatalog(suggestion.item) else query = suggestion.text
                                },
                                label = { Text(suggestion.text) },
                                leadingIcon = if (suggestion.fromHistory) {
                                    { Icon(Icons.Rounded.History, null, Modifier.size(AssistChipDefaults.IconSize)) }
                                } else {
                                    null
                                },
                            )
                        }
                    }
                }
            }
            when {
                query.isBlank() -> {
                    if (history.isNotEmpty()) {
                        item(key = "history") {
                            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                items(history.take(12), key = { "h:" + it.text }) { past ->
                                    AssistChip(
                                        onClick = { if (past.hasItem()) onCatalog(past.item) else query = past.text },
                                        label = { Text(past.text) },
                                        leadingIcon = { Icon(Icons.Rounded.History, null, Modifier.size(AssistChipDefaults.IconSize)) },
                                    )
                                }
                            }
                        }
                    }
                    if (genres.isEmpty()) {
                        item(key = "prompt") { Centered(PaddingValues(48.dp)) { Message(t("search_prompt"), null) } }
                    } else {
                        item(key = "browse") {
                            Text(
                                t("browse_genres"),
                                style = MaterialTheme.typography.titleMediumEmphasized,
                                modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp),
                            )
                        }
                        items(genres.chunked(2), key = { "g:" + it.first() }) { pair ->
                            Row(
                                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                pair.forEach { genre -> GenreTile(genre, Modifier.weight(1f)) { onGenre(genre) } }
                                if (pair.size == 1) Spacer(Modifier.weight(1f))
                            }
                        }
                    }
                }
                found == null -> item(key = "loading") { Centered(PaddingValues(32.dp)) { LoadingIndicator() } }
                found.tracksCount == 0 && found.albumsCount == 0 && found.shelvesCount == 0 -> item(key = "none") {
                    Centered(PaddingValues(32.dp)) { Message(t("no_tracks_found"), null) }
                }
                else -> {
                    if (found.hasCorrection()) {
                        item(key = "correction") {
                            ListItem(
                                modifier = Modifier.clickable { query = found.correction },
                                headlineContent = { Text(t("search_showing_results_for", "query" to found.correction)) },
                            )
                        }
                    }
                    found.shelvesList.forEachIndexed { index, shelf ->
                        catalogShelf("shelf$index", shelf.title, shelf.itemsList, viewModel, onCatalog)
                    }
                    items(found.albumsList, key = { "album:${it.id}" }) { album ->
                        ListItem(
                            modifier = Modifier.clickable { onAlbum(album) },
                            headlineContent = { Text(album.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            supportingContent = { Text(album.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            leadingContent = rowImage {
                                Cover(Art.Album(album.id), false, viewModel::cover, MaterialTheme.shapes.medium, Modifier.size(56.dp), Icons.Rounded.LibraryMusic)
                            },
                        )
                    }
                    itemsIndexed(found.tracksList, key = { i, t -> "track:$i:${t.key}" }) { index, t ->
                        TrackRow(found.tracksList, index, t.key == current, t.key in favorites, viewModel::cover, actions)
                    }
                    if (found.hasContinuation()) {
                        item(key = "more") {
                            LaunchedEffect(found.continuation) { more() }
                            Centered(PaddingValues(16.dp)) { LoadingIndicator() }
                        }
                    }
                }
            }
        }
    }
}

/** A genre to browse, tinted by its name so the grid keeps its colors between visits. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun GenreTile(genre: String, modifier: Modifier, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val (container, content) = when (Math.floorMod(genre.hashCode(), 3)) {
        0 -> scheme.primaryContainer to scheme.onPrimaryContainer
        1 -> scheme.secondaryContainer to scheme.onSecondaryContainer
        else -> scheme.tertiaryContainer to scheme.onTertiaryContainer
    }
    Surface(
        onClick = onClick,
        modifier = modifier.height(88.dp),
        shape = MaterialTheme.shapes.large,
        color = container,
        contentColor = content,
    ) {
        Box(Modifier.padding(16.dp), contentAlignment = Alignment.BottomStart) {
            Text(genre, style = MaterialTheme.typography.titleMediumEmphasized, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** The total length of a list, or `null` when none of its tracks says how long it is. */
private fun runtime(tracks: List<TrackInfo>): String? {
    val minutes = tracks.sumOf { if (it.hasDurationMs()) it.durationMs else 0L } / 60_000
    return when {
        minutes <= 0 -> null
        minutes < 60 -> t("duration_minutes", "minutes" to minutes)
        else -> t("duration_hours_minutes", "hours" to minutes / 60, "minutes" to minutes % 60)
    }
}

/** Per stack slot, by hash: a route's text can hold a source's credentials, and keys reach the saved-state bundle. */
private fun pageKey(depth: Int, route: Route): String = "$depth:${route::class.simpleName}:${route.hashCode()}"
