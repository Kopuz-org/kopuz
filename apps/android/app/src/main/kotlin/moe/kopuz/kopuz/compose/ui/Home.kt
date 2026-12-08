@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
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
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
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
import androidx.compose.material3.AssistChip
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import kotlinx.coroutines.launch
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

/** Everything Home shows, read together so a refresh swaps it at once. */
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

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun HomeScreen(
    viewModel: KopuzViewModel,
    capabilities: SourceCapabilities,
    libraryRevision: Int,
    outer: PaddingValues,
    onAlbum: (AlbumInfo) -> Unit,
    onCatalog: (CatalogItem) -> Unit,
) {
    var reload by rememberSaveable { mutableIntStateOf(0) }
    var data by remember { mutableStateOf<HomeData?>(null) }
    var loadingMore by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var refreshing by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()
    LaunchedEffect(reload, libraryRevision, capabilities.discover) {
        val page = if (capabilities.discover) viewModel.catalog() else null
        val historyPage = capabilities.pagesList.firstOrNull { it.label.value == "catalog_page_history" }
        var history = historyPage?.let { viewModel.catalogDetail(CatalogItemKind.CATALOG_ITEM_PAGE, it.id) }
        var reads = 0
        while (historyPage != null && history != null && history.hasContinuation() && reads < 5) {
            val cursor = history.continuation
            val next = viewModel.fetch { catalogPage(CatalogItemKind.CATALOG_ITEM_PAGE, historyPage.id, cursor) } ?: break
            history = history.toBuilder().addAllTracks(next.tracksList).addAllShelves(next.shelvesList)
                .apply { if (next.hasContinuation()) setContinuation(next.continuation) else clearContinuation() }.build()
            reads++
        }
        data = HomeData(
            history = history?.let { page ->
                page.tracksList.map { CatalogItem.newBuilder().setKind(CatalogItemKind.CATALOG_ITEM_TRACK).setId(it.key).setTitle(it.title).setTrack(it).build() } +
                    page.shelvesList.flatMap { it.itemsList }
            }.orEmpty(),
            recent = viewModel.recentTracks(),
            added = viewModel.recentlyAdded(),
            discover = viewModel.discoverRows(),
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
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(t("home")) },
                actions = {
                    Box {
                        IconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.Refresh, t("refresh")) }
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
        val home = data
        if (home == null) {
            Centered(padding) { LoadingIndicator() }
            return@Scaffold
        }
        val empty = home.recent.isEmpty() && home.added.isEmpty() && home.shelves.isEmpty()
        if (empty) {
            Centered(padding) { Message(t("add_music_to_get_started"), null) }
            return@Scaffold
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
                val dial = speedDial(home)
                if (dial.size >= 3) item(key = "speed_dial") { SpeedDial(dial, viewModel, onAlbum, onCatalog) }
                val dialed = dial.take(9).mapNotNull { (it as? Dial.Catalog)?.item?.takeIf { item -> item.hasTrack() }?.track?.key }.toSet()
            trackShelf("recent", t("recently_played"), home.recent.filter { it.key !in dialed }, viewModel)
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
    Column(Modifier.width(150.dp).clickable(onClick = onClick)) {
        Cover(
            art, hq = false, cover = viewModel::cover,
            shape = if (round) CircleShape else MaterialTheme.shapes.large,
            modifier = Modifier.fillMaxWidth().aspectRatio(1f),
            placeholder = placeholder,
        )
        Spacer(Modifier.height(8.dp))
        Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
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
private fun SpeedDial(dial: List<Dial>, viewModel: KopuzViewModel, onAlbum: (AlbumInfo) -> Unit, onCatalog: (CatalogItem) -> Unit) {
    val pages = dial.chunked(9)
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
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                pages[index].chunked(3).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        row.forEach { entry -> DialTile(entry, viewModel, onAlbum, onCatalog, Modifier.weight(1f)) }
                        repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
        if (pages.size > 1) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                repeat(pages.size) { index ->
                    val selected = pager.currentPage == index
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
private fun DialTile(entry: Dial, viewModel: KopuzViewModel, onAlbum: (AlbumInfo) -> Unit, onCatalog: (CatalogItem) -> Unit, modifier: Modifier) {
    val (art, title) = when (entry) {
        is Dial.Catalog -> entry.item.art() to entry.item.title
        is Dial.Album -> Art.Album(entry.album.id) to entry.album.title
    }
    Box(
        modifier.aspectRatio(1f).clip(MaterialTheme.shapes.large).clickable {
            when (entry) {
                is Dial.Catalog -> openCatalog(entry.item, entry.shelf, viewModel, onCatalog)
                is Dial.Album -> onAlbum(entry.album)
            }
        },
    ) {
        Cover(art, hq = false, cover = viewModel::cover, shape = MaterialTheme.shapes.large, modifier = Modifier.fillMaxSize())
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
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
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
