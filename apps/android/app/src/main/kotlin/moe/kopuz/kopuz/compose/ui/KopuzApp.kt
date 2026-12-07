package moe.kopuz.kopuz.compose.ui

import androidx.activity.compose.BackHandler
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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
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
import moe.kopuz.kopuz.R
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.LibraryState

private sealed interface Route {
    data object Library : Route
    data object Search : Route
    data class Album(val album: AlbumInfo) : Route
    data class Artist(val artist: ArtistInfo) : Route
    data class Playlist(val playlist: PlaylistInfo) : Route
}

@Composable
fun KopuzApp(viewModel: KopuzViewModel) {
    val library by viewModel.library.collectAsStateWithLifecycle()
    val player by viewModel.player.collectAsStateWithLifecycle()
    val playhead by viewModel.playhead.collectAsStateWithLifecycle()
    val favorites by viewModel.favorites.collectAsStateWithLifecycle()
    val queue by viewModel.queue.collectAsStateWithLifecycle()
    var expanded by rememberSaveable { mutableStateOf(false) }
    val stack = remember { mutableStateListOf<Route>(Route.Library) }
    val track = player?.takeIf { it.hasRow() }?.row
    val playing = player?.phase == Phase.PHASE_PLAYING
    val route = stack.last()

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
    )

    BackHandler(enabled = expanded || stack.size > 1) {
        if (expanded) expanded = false else stack.removeAt(stack.lastIndex)
    }

    Box(Modifier.fillMaxSize()) {
        Scaffold(
            bottomBar = {
                Column {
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
                        NavigationBarItem(
                            selected = root == Route.Library,
                            onClick = { stack.clear(); stack += Route.Library },
                            icon = { Icon(Icons.Rounded.LibraryMusic, null) },
                            label = { Text(stringResource(R.string.library)) },
                        )
                        NavigationBarItem(
                            selected = root == Route.Search,
                            onClick = { stack.clear(); stack += Route.Search },
                            icon = { Icon(Icons.Rounded.Search, null) },
                            label = { Text(stringResource(R.string.search)) },
                        )
                    }
                }
            },
        ) { padding ->
            val current = track?.key
            when (route) {
                Route.Library -> LibraryScreen(
                    library, current, favorites, viewModel::cover, actions, padding,
                    onAlbum = { stack += Route.Album(it) },
                    onArtist = { stack += Route.Artist(it) },
                    onPlaylist = { stack += Route.Playlist(it) },
                )
                Route.Search -> SearchScreen(
                    search = viewModel::search,
                    current = current,
                    favorites = favorites,
                    cover = viewModel::cover,
                    actions = actions,
                    padding = padding,
                    onAlbum = { stack += Route.Album(it) },
                )
                is Route.Album -> DetailScreen(
                    title = route.album.title,
                    subtitle = route.album.artist,
                    art = Art.Album(route.album.id),
                    load = { viewModel.albumTracks(route.album.id) },
                    current, favorites, viewModel::cover, actions, padding,
                    onShuffle = viewModel::shuffle,
                    onBack = { stack.removeAt(stack.lastIndex) },
                )
                is Route.Artist -> DetailScreen(
                    title = route.artist.name,
                    subtitle = null,
                    art = Art.Artist(route.artist.key),
                    load = { viewModel.artistTracks(route.artist.key) },
                    current, favorites, viewModel::cover, actions, padding,
                    onShuffle = viewModel::shuffle,
                    onBack = { stack.removeAt(stack.lastIndex) },
                    round = true,
                )
                is Route.Playlist -> DetailScreen(
                    title = route.playlist.name,
                    subtitle = null,
                    art = Art.Playlist(route.playlist.id),
                    load = { viewModel.playlistTracks(route.playlist) },
                    current, favorites, viewModel::cover, actions, padding,
                    onShuffle = viewModel::shuffle,
                    onBack = { stack.removeAt(stack.lastIndex) },
                )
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

private enum class LibraryTab(val label: Int) { Tracks(R.string.tracks), Albums(R.string.albums), Artists(R.string.artists), Playlists(R.string.playlists) }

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
) {
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    var tab by rememberSaveable { mutableStateOf(LibraryTab.Tracks) }
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            Column {
                LargeFlexibleTopAppBar(
                    title = { Text(stringResource(R.string.library)) },
                    subtitle = if (library.tracks.isNotEmpty()) {
                        { Text(pluralStringResource(R.plurals.track_count, library.tracks.size, library.tracks.size)) }
                    } else {
                        null
                    },
                    scrollBehavior = scroll,
                )
                PrimaryTabRow(selectedTabIndex = tab.ordinal) {
                    LibraryTab.entries.forEach {
                        Tab(selected = tab == it, onClick = { tab = it }, text = { Text(stringResource(it.label)) })
                    }
                }
            }
        },
    ) { padding ->
        when {
            library.loading -> Centered(padding) { LoadingIndicator() }
            library.error != null && library.tracks.isEmpty() -> Centered(padding) {
                Message(stringResource(R.string.library_error), library.error)
            }
            library.tracks.isEmpty() -> Centered(padding) {
                Message(stringResource(R.string.library_empty), stringResource(R.string.library_empty_hint))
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
                            supportingContent = { Text(pluralStringResource(R.plurals.track_count, artist.trackCount, artist.trackCount)) },
                            leadingContent = {
                                Cover(Art.Artist(artist.key), false, cover, CircleShape, Modifier.size(56.dp), Icons.Rounded.Person)
                            },
                        )
                    }
                }
                LibraryTab.Playlists -> LazyColumn(contentPadding = padding) {
                    items(library.playlists, key = { it.id }) { playlist ->
                        ListItem(
                            modifier = Modifier.clickable { onPlaylist(playlist) },
                            headlineContent = { Text(playlist.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            supportingContent = {
                                Text(pluralStringResource(R.plurals.track_count, playlist.trackKeysCount, playlist.trackKeysCount))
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
    load: suspend () -> List<TrackInfo>,
    current: String?,
    favorites: Set<String>,
    cover: CoverLoader,
    actions: TrackActions,
    outer: PaddingValues,
    onShuffle: (List<TrackInfo>) -> Unit,
    onBack: () -> Unit,
    round: Boolean = false,
) {
    val tracks by produceState<List<TrackInfo>?>(null, art) { value = load() }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                subtitle = subtitle?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
                navigationIcon = {
                    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, stringResource(R.string.back)) }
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
                        pluralStringResource(R.plurals.track_count, list.size, list.size),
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
                            Text(stringResource(R.string.play_all))
                        }
                        FilledTonalButton(
                            onClick = { if (list.isNotEmpty()) onShuffle(list) },
                            shapes = ButtonDefaults.shapes(),
                            enabled = list.isNotEmpty(),
                        ) {
                            Icon(Icons.Rounded.Shuffle, null, Modifier.size(ButtonDefaults.IconSize))
                            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                            Text(stringResource(R.string.shuffle))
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
            placeholder = { Text(stringResource(R.string.search_hint)) },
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
                Message(stringResource(R.string.nothing_found), null)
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
