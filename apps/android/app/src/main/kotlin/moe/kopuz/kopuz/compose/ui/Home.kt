package moe.kopuz.kopuz.compose.ui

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
import kopuz.v1.KopuzOuterClass.ForYou
import kopuz.v1.KopuzOuterClass.SourceCapabilities
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel

/** Everything Home shows, read together so a refresh swaps it at once. */
private data class HomeData(
    val forYou: ForYou?,
    val recent: List<TrackInfo>,
    val added: List<AlbumInfo>,
    val discover: DiscoverRows?,
    val shelves: List<CatalogShelf>,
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
    val data by produceState<HomeData?>(null, reload, libraryRevision, capabilities.discover) {
        value = HomeData(
            forYou = viewModel.forYou(),
            recent = viewModel.recentTracks(),
            added = viewModel.recentlyAdded(),
            discover = viewModel.discoverRows(),
            shelves = if (capabilities.discover) viewModel.catalog()?.shelvesList.orEmpty() else emptyList(),
        )
    }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(t("home")) },
                actions = {
                    IconButton(onClick = { reload++ }) { Icon(Icons.Rounded.Refresh, t("refresh")) }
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
        val empty = home.recent.isEmpty() && home.added.isEmpty() && home.shelves.isEmpty() &&
            !(home.forYou?.hasMix() ?: false)
        if (empty) {
            Centered(padding) { Message(t("add_music_to_get_started"), null) }
            return@Scaffold
        }
        LazyColumn(
            contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            home.forYou?.takeIf { it.hasMix() && it.mix.itemsCount > 0 }?.let { mix ->
                item(key = "for_you") { ForYouCard(mix.mix.itemsList, viewModel) }
            }
            trackShelf("recent", t("recently_played"), home.recent, viewModel)
            albumShelf("added", t("recently_added"), home.added, viewModel, onAlbum)
            home.discover?.let { rows ->
                catalogShelf("mixes", t("for_you"), rows.mixesList, viewModel, onCatalog)
                albumShelf("never", t("discover_never_played"), rows.neverPlayedList, viewModel, onAlbum)
                trackShelf("forgotten", t("discover_forgotten_favorites"), rows.forgottenFavoritesList, viewModel)
            }
            home.shelves.forEachIndexed { index, shelf ->
                catalogShelf("shelf$index", shelf.title, shelf.itemsList, viewModel, onCatalog)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ForYouCard(tracks: List<TrackInfo>, viewModel: KopuzViewModel) {
    Card(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
        shape = MaterialTheme.shapes.extraLarge,
    ) {
        Row(Modifier.padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.AutoAwesome, null)
                    Spacer(Modifier.width(8.dp))
                    Text(t("for_you"), style = MaterialTheme.typography.titleLarge)
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    tracks.take(3).joinToString(", ") { it.artist.ifBlank { it.title } },
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.width(12.dp))
            Button(onClick = { viewModel.play(tracks, 0) }, shapes = ButtonDefaults.shapes()) {
                Icon(Icons.Rounded.PlayArrow, null, Modifier.size(ButtonDefaults.IconSize))
                Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                Text(t("play"))
            }
        }
    }
}

@Composable
private fun ShelfTitle(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.titleLarge,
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

private fun LazyListScope.catalogShelf(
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
    val detail by produceState<CatalogDetail?>(null, item.kind, item.id) { value = viewModel.catalogDetail(item.kind, item.id) }
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val round = item.kind == CatalogItemKind.CATALOG_ITEM_ARTIST
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(detail?.title ?: item.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                subtitle = (detail?.takeIf { it.hasSubtitle() }?.subtitle ?: item.subtitle.takeIf { item.hasSubtitle() })
                    ?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
                navigationIcon = {
                    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) }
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
        }
    }
}
