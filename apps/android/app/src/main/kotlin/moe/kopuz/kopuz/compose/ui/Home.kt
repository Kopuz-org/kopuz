@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ListItemDefaults
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.flow.drop
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.foundation.layout.Box
import kotlinx.coroutines.launch
import kotlinx.coroutines.async
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import moe.kopuz.kopuz.compose.filtered
import moe.kopuz.kopuz.compose.markedGenerated
import moe.kopuz.kopuz.compose.LibraryState
import androidx.compose.material.icons.rounded.MoreVert
import kopuz.v1.KopuzOuterClass.CatalogActions
import kopuz.v1.KopuzOuterClass.Rating
import moe.kopuz.kopuz.compose.catalogPage
import moe.kopuz.kopuz.compose.follow
import moe.kopuz.kopuz.compose.rate
import moe.kopuz.kopuz.compose.save
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.refreshDiscoverRows
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass.AlbumInfo
import kopuz.v1.KopuzOuterClass.ArtworkRef
import kopuz.v1.KopuzOuterClass.ArtworkTarget
import kopuz.v1.KopuzOuterClass.CatalogDetail
import kopuz.v1.KopuzOuterClass.CatalogItem
import kopuz.v1.KopuzOuterClass.CatalogItemKind
import kopuz.v1.KopuzOuterClass.CatalogShelf
import kopuz.v1.KopuzOuterClass.DiscoverRows
import kopuz.v1.KopuzOuterClass.SourceCapabilities
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel

/** Local shelves can appear while the streaming catalog is still loading. */
private data class HomeData(
    val history: List<CatalogItem>,
    val recent: List<TrackInfo>,
    val added: List<AlbumInfo>,
    val discover: DiscoverRows?,
    val shelves: List<CatalogShelf>,
    val continuation: String?,
)

fun ArtworkRef.art(): Art = Art.Target(target)

fun CatalogItem.art(): Art = when {
    hasArtwork() -> artwork.art()
    hasTrack() -> Art.Track(track.key)
    else -> Art.Target(ArtworkTarget.newBuilder().setCatalog(id).build())
}

private suspend fun loadHistory(viewModel: KopuzViewModel, id: String): List<CatalogItem> {
    val result = mutableListOf<CatalogItem>()
    var page = viewModel.catalogDetail(CatalogItemKind.CATALOG_ITEM_PAGE, id) ?: return result
    for (index in 0..5) {
        page.tracksList.mapTo(result) { track ->
            CatalogItem.newBuilder().setKind(CatalogItemKind.CATALOG_ITEM_TRACK)
                .setId(track.key).setTitle(track.title).setTrack(track).build()
        }
        page.shelvesList.forEach { result.addAll(it.itemsList) }
        if (!page.hasContinuation() || index == 5) break
        val cursor = page.continuation
        page = viewModel.fetch { catalogPage(CatalogItemKind.CATALOG_ITEM_PAGE, id, cursor) } ?: break
    }
    return result
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun HomeScreen(
    viewModel: KopuzViewModel,
    capabilities: SourceCapabilities,
    library: LibraryState,
    outer: PaddingValues,
    onAlbum: (AlbumInfo) -> Unit,
    onCatalog: (CatalogItem) -> Unit,
) {
    var reload by rememberSaveable { mutableIntStateOf(0) }
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val source = sources.firstOrNull { it.active }
    var data by remember(source?.id) { mutableStateOf<HomeData?>(null) }
    var loadingMore by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var refreshing by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()
    LaunchedEffect(reload, library.loading, library.tracks.size, source?.id, capabilities) {
        if (library.loading) return@LaunchedEffect
        val catalog = async { if (capabilities.discover) viewModel.catalog() else null }
        val history = async {
            val page = capabilities.pagesList.firstOrNull { it.label.value == "catalog_page_history" }
            if (page == null) emptyList() else loadHistory(viewModel, page.id)
        }
        val discover = async { viewModel.discoverRows() }
        val recent = async { viewModel.recentTracks() }
        val local = HomeData(
            history = emptyList(),
            added = viewModel.recentlyAdded(),
            recent = recent.await(),
            discover = null,
            shelves = emptyList(),
            continuation = null,
        )
        if (data == null && (local.recent.isNotEmpty() || local.added.isNotEmpty())) data = local
        val page = catalog.await()
        data = local.copy(
            history = history.await(),
            discover = discover.await(),
            shelves = page?.shelvesList.orEmpty(),
            continuation = page?.takeIf { it.hasContinuation() }?.continuation,
        )
        refreshing = false
    }
    fun more() {
        val home = data ?: return
        val cursor = home.continuation ?: return
        if (loadingMore) return
        loadingMore = true
        scope.launch {
            val page = viewModel.catalog(cursor)
            data = home.copy(
                shelves = home.shelves + page?.shelvesList.orEmpty(),
                continuation = page?.takeIf { it.hasContinuation() }?.continuation,
            )
            loadingMore = false
        }
    }
    fun refresh(block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Any) {
        scope.launch {
            viewModel.attempt(block).onFailure(viewModel::failed)
            reload++
        }
    }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val desktop = LocalDesktopTablet.current
    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        contentWindowInsets = pageInsets(outer),
        containerColor = if (desktop) Color.Transparent else MaterialTheme.colorScheme.background,
        topBar = {
            PageBar(
                title = {
                    if (kopuzLook()) Text(t("home"))
                    else Text(t("home"), fontWeight = androidx.compose.ui.text.font.FontWeight.Bold)
                },
                subtitle = source?.name?.takeIf { it.isNotBlank() }?.let { name ->
                    { Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                },
                actions = {
                    Box {
                        IconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(text = { Text(t("refresh")) }, onClick = {
                                menu = false
                                reload++
                            })
                            DropdownMenuItem(text = { Text(t("refresh_discover")) }, onClick = {
                                menu = false
                                refresh { refreshDiscoverRows() }
                            })
                        }
                    }
                },
                scrollBehavior = scroll,
            )
        },
    ) { padding ->
        val hideGenerated by viewModel.hideGenerated.enabled.collectAsStateWithLifecycle()
        val home = remember(data, hideGenerated) {
            val raw = data
            if (!hideGenerated || raw == null) raw else raw.copy(
                history = raw.history.filterNot { markedGenerated(it.title) },
                added = raw.added.filterNot { markedGenerated(it.title) },
                recent = raw.recent.filterNot { markedGenerated(it.title) },
                shelves = raw.shelves.map { it.filtered() }.filter { it.itemsCount > 0 },
                discover = raw.discover?.let { rows ->
                    rows.toBuilder().clearMixes().addAllMixes(rows.mixesList.filterNot { markedGenerated(it.title) })
                        .clearNeverPlayed().addAllNeverPlayed(rows.neverPlayedList.filterNot { markedGenerated(it.title) })
                        .clearForgottenFavorites().addAllForgottenFavorites(rows.forgottenFavoritesList.filterNot { markedGenerated(it.title) })
                        .build()
                },
            )
        }
        if (home == null || library.loading) {
            Centered(padding) { LoadingIndicator() }
            return@Scaffold
        }
        val empty = home.recent.isEmpty() && home.added.isEmpty() && home.shelves.isEmpty() && home.history.isEmpty()
        if (empty && capabilities.pagesCount == 0) {
            if (library.tracks.isEmpty()) {
                Centered(padding) { Message(t("add_music_to_get_started"), null) }
            } else {
                LazyColumn(contentPadding = padding) {
                    trackShelf("tracks", t("tracks"), library.tracks, viewModel)
                    albumShelf("albums", t("albums"), library.albums, viewModel, onAlbum)
                }
            }
            return@Scaffold
        }
        val dial = remember(home.history, home.added, home.shelves.firstOrNull()) { speedDial(home) }
        val classic = kopuzLook()
        val columns = if (classic || LocalConfiguration.current.screenWidthDp >= 720) 3 else 2
        val recent = remember(dial, columns, home.recent) {
            val visible = dial.take(columns * 3).mapNotNull { (it as? Dial.Catalog)?.item?.takeIf { item -> item.hasTrack() }?.track?.key }.toSet()
            home.recent.filter { it.key !in visible }
        }
        val refresh = androidx.compose.material3.pulltorefresh.rememberPullToRefreshState()
        PullToRefreshBox(
            isRefreshing = refreshing,
            state = refresh,
            indicator = {
                androidx.compose.material3.pulltorefresh.PullToRefreshDefaults.LoadingIndicator(
                    state = refresh,
                    isRefreshing = refreshing,
                    modifier = Modifier.align(Alignment.TopCenter),
                )
            },
            onRefresh = {
                haptics.threshold()
                refreshing = true
                reload++
            },
            modifier = Modifier.padding(top = padding.calculateTopPadding()),
        ) {
            LazyColumn(
                contentPadding = PaddingValues(bottom = padding.calculateBottomPadding() + 16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val pages = capabilities.pagesList
                if (pages.isNotEmpty()) {
                    item(key = "pages") {
                        LazyRow(contentPadding = shelfPadding, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            items(pages, key = { it.id }) { page ->
                                AssistChip(
                                    onClick = {
                                        onCatalog(
                                            CatalogItem.newBuilder().setKind(CatalogItemKind.CATALOG_ITEM_PAGE)
                                                .setId(page.id).setTitle(I18n.text(page.label)).build(),
                                        )
                                    },
                                    label = { Text(I18n.text(page.label)) },
                                )
                            }
                        }
                    }
                }
                if (dial.size >= 3) item(key = "speed_dial") {
                    if (!classic) ShelfTitle(t("jump_back_in"))
                    SpeedDial(dial, columns, viewModel, onAlbum, onCatalog)
                }
                trackShelf("recent", t("recently_played"), if (dial.size < 3) home.recent else recent, viewModel)
                albumShelf("added", t("recently_added"), home.added, viewModel, onAlbum)
                home.discover?.let { rows ->
                    catalogShelf("mixes", t("for_you"), rows.mixesList, viewModel, onCatalog)
                    albumShelf("never", t("discover_never_played"), rows.neverPlayedList, viewModel, onAlbum)
                    trackShelf("forgotten", t("discover_forgotten_favorites"), rows.forgottenFavoritesList, viewModel)
                }
                home.shelves.forEachIndexed { index, shelf ->
                    catalogShelf("shelf$index", shelf.title, shelf.itemsList, viewModel, onCatalog)
                }
                if (home.continuation != null) {
                    item(key = "more") {
                        LaunchedEffect(home.continuation) { more() }
                        Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) { LoadingIndicator() }
                    }
                }
            }
        }
    }
}

@Composable
private fun ShelfTitle(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.titleLargeEmphasized,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp),
    )
}

@Composable
private fun Tile(
    art: Art,
    title: String,
    subtitle: String?,
    viewModel: KopuzViewModel,
    round: Boolean = false,
    placeholder: ImageVector = Icons.Rounded.LibraryMusic,
    onClick: () -> Unit,
) {
    val classic = kopuzLook()
    val tile = if (classic) Modifier.width(150.dp) else Modifier.width(166.dp)
        .clip(MaterialTheme.shapes.extraLarge).background(MaterialTheme.colorScheme.surfaceContainer)
    Column(tile.clickable(onClick = onClick).then(if (classic) Modifier else Modifier.padding(8.dp))) {
        Cover(
            art, hq = false, cover = viewModel::cover,
            shape = if (round) CircleShape else MaterialTheme.shapes.large,
            modifier = Modifier.fillMaxWidth().aspectRatio(1f),
            placeholder = placeholder,
        )
        Spacer(Modifier.height(8.dp))
        Text(title, style = MaterialTheme.typography.titleSmall, maxLines = if (classic) 2 else 1, overflow = TextOverflow.Ellipsis)
        if (!subtitle.isNullOrBlank()) {
            Text(
                subtitle, style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** One speed dial square: the source's synced listening history, then what its home leads with, then what was added last. */
private sealed interface Dial {
    val key: String

    data class Catalog(val item: CatalogItem, val shelf: List<CatalogItem>) : Dial {
        override val key get() = "c:" + item.kind + item.id
    }
    data class Album(val album: AlbumInfo) : Dial {
        override val key get() = "a:" + album.id
    }
}

private fun speedDial(home: HomeData): List<Dial> {
    val history = home.history.distinctBy { it.track.key.ifBlank { it.id } }
    val picks = buildList<Dial> {
        history.forEach { add(Dial.Catalog(it, history)) }
        home.shelves.firstOrNull()?.itemsList?.let { shelf -> shelf.forEach { add(Dial.Catalog(it, shelf)) } }
        home.added.forEach { add(Dial.Album(it)) }
    }
    return picks.distinctBy { it.key }
}

@Composable
private fun SpeedDial(dial: List<Dial>, columns: Int, viewModel: KopuzViewModel, onAlbum: (AlbumInfo) -> Unit, onCatalog: (CatalogItem) -> Unit) {
    val pages = remember(dial, columns) { dial.chunked(columns * 3) }
    val classic = kopuzLook()
    val pager = rememberPagerState { pages.size }
    val haptics = rememberHaptics()
    LaunchedEffect(pager) { snapshotFlow { pager.settledPage }.drop(1).collect { haptics.tick() } }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        HorizontalPager(
            state = pager,
            contentPadding = PaddingValues(horizontal = 16.dp),
            pageSpacing = 12.dp,
            verticalAlignment = Alignment.Top,
        ) { index ->
            val page = pages[index]
            Column(verticalArrangement = Arrangement.spacedBy(if (classic) 8.dp else ListItemDefaults.SegmentedGap)) {
                page.chunked(columns).forEachIndexed { rowIndex, row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        row.forEachIndexed { col, entry ->
                            val rows = (page.lastIndex - col) / columns + 1
                            DialTile(entry, rowIndex, rows, viewModel, onAlbum, onCatalog, Modifier.weight(1f))
                        }
                        repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
        if (pages.size > 1) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                val count = minOf(pages.size, 7)
                val first = (pager.currentPage - count / 2).coerceIn(0, pages.size - count)
                repeat(count) { index ->
                    val selected = pager.currentPage == first + index
                    val width by androidx.compose.animation.core.animateDpAsState(
                        if (selected) 18.dp else 6.dp,
                        MaterialTheme.motionScheme.fastSpatialSpec(),
                        label = "dot",
                    )
                    val color by androidx.compose.animation.animateColorAsState(
                        if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
                        MaterialTheme.motionScheme.fastEffectsSpec(),
                        label = "dot",
                    )
                    Box(Modifier.height(6.dp).width(width).clip(CircleShape).background(color))
                }
            }
        }
    }
}

@Composable
private fun DialTile(entry: Dial, row: Int, rows: Int, viewModel: KopuzViewModel, onAlbum: (AlbumInfo) -> Unit, onCatalog: (CatalogItem) -> Unit, modifier: Modifier) {
    val (art, title) = when (entry) {
        is Dial.Catalog -> entry.item.art() to entry.item.title
        is Dial.Album -> Art.Album(entry.album.id) to entry.album.title
    }
    val open = {
        when (entry) {
            is Dial.Catalog -> openCatalog(entry.item, entry.shelf, viewModel, onCatalog)
            is Dial.Album -> onAlbum(entry.album)
        }
    }
    if (!kopuzLook()) {
        val subtitle = when (entry) {
            is Dial.Album -> entry.album.artist
            is Dial.Catalog -> entry.item.subtitle.ifBlank { entry.item.track.artist }
        }
        Row(
            modifier.clip(ListItemDefaults.segmentedShapes(row, rows).shape)
                .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                .clickable(onClick = open).heightIn(min = 64.dp).padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Cover(art, false, viewModel::cover, MaterialTheme.shapes.medium, Modifier.size(48.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmallEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (subtitle.isNotBlank()) {
                    Text(
                        subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        return
    }
    Box(modifier.aspectRatio(1f).clip(MaterialTheme.shapes.large).clickable(onClick = open)) {
        Cover(art, hq = false, cover = viewModel::cover, shape = RectangleShape, modifier = Modifier.fillMaxSize())
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.45f to Color.Transparent, 1f to MaterialTheme.colorScheme.scrim.copy(alpha = 0.75f))))
        Text(
            title, color = Color.White, style = MaterialTheme.typography.labelLarge,
            maxLines = 2, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.align(Alignment.BottomStart).padding(8.dp),
        )
    }
}

private val shelfPadding = PaddingValues(horizontal = 16.dp)
private val shelfGap = Arrangement.spacedBy(12.dp)

private fun LazyListScope.trackShelf(key: String, title: String, tracks: List<TrackInfo>, viewModel: KopuzViewModel) {
    if (tracks.isEmpty()) return
    item(key = key) {
        Column {
            ShelfTitle(title)
            LazyRow(contentPadding = shelfPadding, horizontalArrangement = shelfGap) {
                itemsIndexed(tracks, key = { i, t -> "$i:${t.key}" }) { index, track ->
                    Tile(Art.Track(track.key), track.title, track.artist, viewModel) { viewModel.play(tracks, index) }
                }
            }
        }
    }
}

private fun LazyListScope.albumShelf(
    key: String,
    title: String,
    albums: List<AlbumInfo>,
    viewModel: KopuzViewModel,
    onAlbum: (AlbumInfo) -> Unit,
) {
    if (albums.isEmpty()) return
    item(key = key) {
        Column {
            ShelfTitle(title)
            LazyRow(contentPadding = shelfPadding, horizontalArrangement = shelfGap) {
                items(albums, key = { it.id }) { album ->
                    Tile(Art.Album(album.id), album.title, album.artist, viewModel) { onAlbum(album) }
                }
            }
        }
    }
}

internal fun LazyListScope.catalogShelf(
    key: String,
    title: String,
    items: List<CatalogItem>,
    viewModel: KopuzViewModel,
    onCatalog: (CatalogItem) -> Unit,
) {
    if (items.isEmpty()) return
    item(key = key) {
        Column {
            ShelfTitle(title)
            LazyRow(contentPadding = shelfPadding, horizontalArrangement = shelfGap) {
                itemsIndexed(items, key = { i, it -> "$i:${it.id}" }) { _, item ->
                    Tile(
                        item.art(), item.title, item.subtitle.takeIf { item.hasSubtitle() }, viewModel,
                        round = item.kind == CatalogItemKind.CATALOG_ITEM_ARTIST,
                        placeholder = if (item.kind == CatalogItemKind.CATALOG_ITEM_ARTIST) Icons.Rounded.Person else Icons.Rounded.LibraryMusic,
                    ) { openCatalog(item, items, viewModel, onCatalog) }
                }
            }
        }
    }
}

/** A track tile plays its shelf from itself; anything else opens its page. */
fun openCatalog(item: CatalogItem, shelf: List<CatalogItem>, viewModel: KopuzViewModel, onCatalog: (CatalogItem) -> Unit) {
    if (item.hasTrack()) {
        val tracks = shelf.filter { it.hasTrack() }.map { it.track }
        viewModel.play(tracks, tracks.indexOfFirst { it.key == item.track.key }.coerceAtLeast(0))
    } else {
        onCatalog(item)
    }
}

/** An album, playlist, artist or mood page the active source serves. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun CatalogScreen(
    item: CatalogItem,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    outer: PaddingValues,
    onCatalog: (CatalogItem) -> Unit,
    onBack: () -> Unit,
) {
    var detail by remember(item.kind, item.id) { mutableStateOf<CatalogDetail?>(null) }
    LaunchedEffect(item.kind, item.id) { detail = viewModel.catalogDetail(item.kind, item.id) }
    var loadingMore by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val round = item.kind == CatalogItemKind.CATALOG_ITEM_ARTIST
    val desktop = LocalDesktopTablet.current
    fun more() {
        val page = detail ?: return
        if (!page.hasContinuation() || loadingMore) return
        loadingMore = true
        scope.launch {
            viewModel.fetch { catalogPage(item.kind, item.id, page.continuation) }?.let { next ->
                detail = page.toBuilder().addAllTracks(next.tracksList).addAllShelves(next.shelvesList)
                    .apply { if (next.hasContinuation()) setContinuation(next.continuation) else clearContinuation() }.build()
            }
            loadingMore = false
        }
    }
    fun act(next: CatalogActions, block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Unit) {
        val page = detail ?: return
        detail = page.toBuilder().setActions(next).build()
        viewModel.command(block)
    }
    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        contentWindowInsets = pageInsets(outer),
        containerColor = if (desktop) Color.Transparent else MaterialTheme.colorScheme.background,
        topBar = {
            if (!desktop) {
                PageBar(
                    title = { Text(detail?.title ?: item.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    subtitle = (detail?.takeIf { it.hasSubtitle() }?.subtitle ?: item.subtitle.takeIf { item.hasSubtitle() })
                        ?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
                    navigationIcon = {
                        IconButton(shapes = IconButtonDefaults.shapes(), onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) }
                    },
                    actions = {
                        val page = detail
                        if (page != null) {
                            val a = page.actions
                            if (a.hasFollowRef()) {
                                FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = {
                                    act(a.toBuilder().setFollowed(!a.followed).build()) { follow(a.followRef, !a.followed) }
                                }) { Text(t(if (a.followed) "catalog_following" else "catalog_follow")) }
                            }
                            Box {
                                IconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
                                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                                    if (a.hasRateRef()) {
                                        val liked = a.rating == Rating.RATING_LIKE
                                        val disliked = a.rating == Rating.RATING_DISLIKE
                                        DropdownMenuItem(text = { Text(t(if (liked) "catalog_unlike" else "catalog_like")) }, onClick = {
                                            menu = false
                                            val next = if (liked) Rating.RATING_NONE else Rating.RATING_LIKE
                                            act(a.toBuilder().setRating(next).build()) { rate(a.rateRef, next) }
                                        })
                                        DropdownMenuItem(text = { Text(t(if (disliked) "catalog_undislike" else "catalog_dislike")) }, onClick = {
                                            menu = false
                                            val next = if (disliked) Rating.RATING_NONE else Rating.RATING_DISLIKE
                                            act(a.toBuilder().setRating(next).build()) { rate(a.rateRef, next) }
                                        })
                                    }
                                    if (a.hasSaveRef()) {
                                        DropdownMenuItem(text = { Text(t(if (a.saved) "catalog_unsave" else "catalog_save")) }, onClick = {
                                            menu = false
                                            act(a.toBuilder().setSaved(!a.saved).build()) { save(a.saveRef, !a.saved) }
                                        })
                                    }
                                    if (a.hasFollowRef() && a.followed) {
                                        DropdownMenuItem(text = { Text(t("catalog_unfollow")) }, onClick = {
                                            menu = false
                                            act(a.toBuilder().setFollowed(false).build()) { follow(a.followRef, false) }
                                        })
                                    }
                                    if (page.hasWebUrl()) {
                                        DropdownMenuItem(text = { Text(t("share")) }, onClick = {
                                            menu = false
                                            shareText(context, page.webUrl)
                                        })
                                    }
                                }
                            }
                        }
                    },
                    scrollBehavior = scroll,
                )
            }
        },
    ) { padding ->
        val page = detail
        if (page == null) {
            Centered(padding) { LoadingIndicator() }
            return@Scaffold
        }
        val tracks = page.tracksList
        LazyColumn(contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp)) {
            item(key = "header") {
                if (desktop) {
                    val a = page.actions
                    val kicker = when (item.kind) {
                        CatalogItemKind.CATALOG_ITEM_ALBUM -> t("album")
                        CatalogItemKind.CATALOG_ITEM_ARTIST -> t("artist")
                        CatalogItemKind.CATALOG_ITEM_PLAYLIST -> t("playlists")
                        else -> null
                    }
                    QtDesktopHero(
                        art = if (page.hasArtwork()) page.artwork.art() else item.art(),
                        title = page.title.ifBlank { item.title },
                        kicker = kicker,
                        subtitle = page.takeIf { it.hasSubtitle() }?.subtitle ?: item.subtitle.takeIf { item.hasSubtitle() },
                        detail = page.description.takeIf { page.hasDescription() && it.isNotBlank() },
                        round = round,
                        cover = viewModel::cover,
                    ) {
                        if (tracks.isNotEmpty()) {
                            Button(onClick = { actions.play(tracks, 0) }, shapes = ButtonDefaults.shapes()) {
                                Icon(Icons.Rounded.PlayArrow, null, Modifier.size(ButtonDefaults.IconSize))
                                Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                Text(t("play"))
                            }
                            FilledTonalButton(
                                onClick = { viewModel.shuffle(tracks) },
                                shapes = ButtonDefaults.shapes(),
                            ) {
                                Icon(Icons.Rounded.Shuffle, null, Modifier.size(ButtonDefaults.IconSize))
                                Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                Text(t("shuffle"))
                            }
                        }
                        if (a.hasFollowRef()) {
                            FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = {
                                act(a.toBuilder().setFollowed(!a.followed).build()) { follow(a.followRef, !a.followed) }
                            }) { Text(t(if (a.followed) "catalog_following" else "catalog_follow")) }
                        }
                        Box {
                            IconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
                            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                                if (a.hasRateRef()) {
                                    val liked = a.rating == Rating.RATING_LIKE
                                    val disliked = a.rating == Rating.RATING_DISLIKE
                                    DropdownMenuItem(text = { Text(t(if (liked) "catalog_unlike" else "catalog_like")) }, onClick = {
                                        menu = false
                                        val next = if (liked) Rating.RATING_NONE else Rating.RATING_LIKE
                                        act(a.toBuilder().setRating(next).build()) { rate(a.rateRef, next) }
                                    })
                                    DropdownMenuItem(text = { Text(t(if (disliked) "catalog_undislike" else "catalog_dislike")) }, onClick = {
                                        menu = false
                                        val next = if (disliked) Rating.RATING_NONE else Rating.RATING_DISLIKE
                                        act(a.toBuilder().setRating(next).build()) { rate(a.rateRef, next) }
                                    })
                                }
                                if (a.hasSaveRef()) {
                                    DropdownMenuItem(text = { Text(t(if (a.saved) "catalog_unsave" else "catalog_save")) }, onClick = {
                                        menu = false
                                        act(a.toBuilder().setSaved(!a.saved).build()) { save(a.saveRef, !a.saved) }
                                    })
                                }
                                if (a.hasFollowRef() && a.followed) {
                                    DropdownMenuItem(text = { Text(t("catalog_unfollow")) }, onClick = {
                                        menu = false
                                        act(a.toBuilder().setFollowed(false).build()) { follow(a.followRef, false) }
                                    })
                                }
                                if (page.hasWebUrl()) {
                                    DropdownMenuItem(text = { Text(t("share")) }, onClick = {
                                        menu = false
                                        shareText(context, page.webUrl)
                                    })
                                }
                            }
                        }
                    }
                } else {
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Cover(
                            if (page.hasArtwork()) page.artwork.art() else item.art(), hq = true, cover = viewModel::cover,
                            shape = if (round) CircleShape else MaterialTheme.shapes.extraLarge,
                            modifier = Modifier.fillMaxWidth(0.62f).aspectRatio(1f),
                            placeholder = if (round) Icons.Rounded.Person else Icons.Rounded.LibraryMusic,
                        )
                        if (page.hasDescription() && page.description.isNotBlank()) {
                            Spacer(Modifier.height(12.dp))
                            Text(
                                page.description, style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 4, overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (tracks.isNotEmpty()) {
                            Spacer(Modifier.height(16.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                Button(onClick = { actions.play(tracks, 0) }, shapes = ButtonDefaults.shapes()) {
                                    Icon(Icons.Rounded.PlayArrow, null, Modifier.size(ButtonDefaults.IconSize))
                                    Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                    Text(t("play"))
                                }
                                FilledTonalButton(
                                    onClick = { viewModel.shuffle(tracks) },
                                    shapes = ButtonDefaults.shapes(),
                                ) {
                                    Icon(Icons.Rounded.Shuffle, null, Modifier.size(ButtonDefaults.IconSize))
                                    Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                    Text(t("shuffle"))
                                }
                            }
                        }
                    }
                }
            }
            itemsIndexed(tracks, key = { i, t -> "t$i:${t.key}" }) { index, track ->
                TrackRow(tracks, index, track.key == current, track.key in favorites, viewModel::cover, actions)
            }
            page.shelvesList.forEachIndexed { index, shelf ->
                catalogShelf("s$index", shelf.title, shelf.itemsList, viewModel, onCatalog)
            }
            if (page.hasContinuation()) {
                item(key = "more") {
                    LaunchedEffect(page.continuation) { more() }
                    Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) { LoadingIndicator() }
                }
            }
        }
    }
}
