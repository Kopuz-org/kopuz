@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import android.content.Intent
import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Sell
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.ListItem
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.album
import moe.kopuz.kopuz.compose.albumWebUrl
import moe.kopuz.kopuz.compose.artist
import moe.kopuz.kopuz.compose.artistAbout
import moe.kopuz.kopuz.compose.artistAlbums
import moe.kopuz.kopuz.compose.deleteAlbum
import moe.kopuz.kopuz.compose.folderTracks
import moe.kopuz.kopuz.compose.genreTracks
import moe.kopuz.kopuz.compose.genres
import moe.kopuz.kopuz.compose.listeningStats
import moe.kopuz.kopuz.compose.refreshArtistArtwork
import moe.kopuz.kopuz.compose.uploadArtwork

/** Where the browse pages lead: every page opens another by what the daemon keys it with. */
class Navigate(
    val album: (String) -> Unit,
    val artist: (String) -> Unit,
    val genre: (String) -> Unit,
    val folder: (String, String) -> Unit,
    val back: () -> Unit,
)

/** Hands [text] to the system share sheet. */
fun shareText(context: android.content.Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

private fun albumInfoLine(album: K.AlbumInfo?): String? =
    album?.let { listOfNotNull(it.year.takeIf { y -> y > 0 }?.toString(), it.genre.takeIf { g -> g.isNotBlank() }).joinToString(" · ") }
        ?.takeIf { it.isNotBlank() }

@Composable
fun AlbumScreen(
    id: String,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    nav: Navigate,
    onAddAll: (List<K.TrackInfo>) -> Unit,
) {
    val context = LocalContext.current
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    var revision by remember { mutableIntStateOf(0) }
    val album by produceState<K.AlbumInfo?>(null, id, revision) { value = viewModel.fetch { album(id) } }
    var deleting by remember { mutableStateOf(false) }
    var tracks by remember { mutableStateOf<List<K.TrackInfo>>(emptyList()) }
    val scope = rememberCoroutineScope()
    val pickCover = rememberImagePicker { type, bytes ->
        viewModel.command { uploadArtwork(K.ArtworkTarget.newBuilder().setAlbum(id).build(), type, bytes) }
        revision++
    }
    DetailScreen(
        title = album?.title.orEmpty(),
        subtitle = album?.artist,
        art = Art.Album(id),
        reloadKey = revision,
        load = { viewModel.albumTracks(id).also { tracks = it } },
        current, favorites, viewModel::cover, actions, padding,
        onShuffle = viewModel::shuffle,
        onBack = nav.back,
        info = albumInfoLine(album),
        onSubtitle = album?.takeIf { it.hasArtistKey() }?.let { a -> { nav.artist(a.artistKey) } },
        menu = { close ->
            if (capabilities.albumRadio) {
                DropdownMenuItem(text = { Text(t("start_radio")) }, onClick = {
                    close()
                    viewModel.playContext(K.QueueContext.newBuilder().setAlbumRadio(K.QueueContext.Id.newBuilder().setId(id)).build())
                })
            }
            DropdownMenuItem(text = { Text(t("add_all_to_queue")) }, onClick = {
                close()
                tracks.forEach(viewModel::addToQueue)
            })
            DropdownMenuItem(text = { Text(t("add_all_to_playlist")) }, onClick = {
                close()
                onAddAll(tracks)
            })
            if (capabilities.downloads) {
                DropdownMenuItem(text = { Text(t("download_offline")) }, onClick = {
                    close()
                    viewModel.download(tracks.map { it.key })
                })
            }
            DropdownMenuItem(text = { Text(t("share")) }, onClick = {
                close()
                scope.launch { viewModel.fetch { albumWebUrl(id) }?.let { shareText(context, it) } ?: viewModel.notify(t("share_no_album_page")) }
            })
            if (capabilities.editTags) {
                DropdownMenuItem(text = { Text(t("change_cover")) }, onClick = {
                    close()
                    pickCover()
                })
            }
            PluginActionItems(viewModel, K.ActionPlace.ACTION_PLACE_ALBUM, close) { it.setAlbumId(id).addAllTrackKeys(tracks.map { t -> t.key }) }
            if (capabilities.deleteFromDisk) {
                DropdownMenuItem(text = { Text(t("delete_album")) }, onClick = {
                    close()
                    deleting = true
                })
            }
        },
        below = {
            item(key = "panels") {
                PluginPanels(viewModel, K.PanelPlace.PANEL_PLACE_ALBUM, actions) { it.setAlbumId(id) }
            }
        },
    )
    if (deleting) {
        ConfirmDialog(t("delete_album"), album?.title.orEmpty(), t("delete"), { deleting = false }) {
            deleting = false
            viewModel.command { deleteAlbum(id, fromDisk = true) }
            nav.back()
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ArtistScreen(
    key: String,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    nav: Navigate,
) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val artist by produceState<K.ArtistInfo?>(null, key) { value = viewModel.fetch { artist(key) } }
    val about by produceState<K.ArtistAbout?>(null, key) { value = if (capabilities.artistInfo) viewModel.fetch { artistAbout(key) } else null }
    val albums by produceState(emptyList<K.AlbumInfo>(), key) { value = viewModel.fetch { artistAlbums(key) }.orEmpty() }
    var expanded by rememberSaveable { mutableStateOf(false) }
    DetailScreen(
        title = artist?.name.orEmpty(),
        subtitle = null,
        art = Art.Artist(key),
        reloadKey = key,
        load = { viewModel.artistTracks(key) },
        current, favorites, viewModel::cover, actions, padding,
        onShuffle = viewModel::shuffle,
        onBack = nav.back,
        round = true,
        info = artist?.albumCount?.takeIf { it > 0 }?.let { t("album_count", "count" to it) },
        menu = { close ->
            if (capabilities.artistRadio) {
                DropdownMenuItem(text = { Text(t("start_radio")) }, onClick = {
                    close()
                    viewModel.playContext(K.QueueContext.newBuilder().setArtistRadio(K.QueueContext.Key.newBuilder().setKey(key)).build())
                })
            }
            DropdownMenuItem(text = { Text(t("refresh_artist_image")) }, onClick = {
                close()
                viewModel.command { refreshArtistArtwork(listOf(key)) }
            })
            PluginActionItems(viewModel, K.ActionPlace.ACTION_PLACE_ARTIST, close) { it.setArtistKey(key) }
        },
        header = {
            Column {
                about?.takeIf { it.hasBiography() && it.biography.isNotBlank() }?.let { bio ->
                    Text(
                        bio.biography,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = if (expanded) Int.MAX_VALUE else 4,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.fillMaxWidth().clickable { expanded = !expanded }.padding(horizontal = 24.dp, vertical = 8.dp),
                    )
                }
                if (albums.isNotEmpty()) {
                    SectionTitle(t("albums"))
                    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        items(albums, key = { it.id }) { album ->
                            Column(Modifier.width(140.dp).clickable { nav.album(album.id) }) {
                                Cover(Art.Album(album.id), false, viewModel::cover, MaterialTheme.shapes.large, Modifier.fillMaxWidth().aspectRatio(1f))
                                Spacer(Modifier.height(6.dp))
                                Text(album.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                if (album.year > 0) {
                                    Text(album.year.toString(), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        }
                    }
                }
                val similar = about?.similarList.orEmpty()
                if (similar.isNotEmpty()) {
                    SectionTitle(t("similar_artists"))
                    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(similar, key = { it.name }) { other ->
                            AssistChip(
                                onClick = { if (other.hasKey()) nav.artist(other.key) },
                                enabled = other.hasKey(),
                                label = { Text(other.name) },
                                leadingIcon = { Icon(Icons.Rounded.Person, null, Modifier.size(18.dp)) },
                            )
                        }
                    }
                }
                SectionTitle(t("tracks"))
            }
        },
        below = {
            item(key = "panels") {
                PluginPanels(viewModel, K.PanelPlace.PANEL_PLACE_ARTIST, actions) { it.setArtistKey(key) }
            }
        },
    )
}

@Composable
fun SectionTitle(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleMedium,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp),
    )
}

/** A page of plain rows under a large title, the shape of every list page here. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ListPage(
    title: String,
    padding: PaddingValues,
    onBack: (() -> Unit)?,
    actions: @Composable () -> Unit = {},
    content: androidx.compose.foundation.lazy.LazyListScope.() -> Unit,
) {
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val desktop = LocalDesktopTablet.current
    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        contentWindowInsets = pageInsets(padding),
        containerColor = if (desktop) androidx.compose.ui.graphics.Color.Transparent else MaterialTheme.colorScheme.background,
        topBar = {
            PageBar(
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = {
                    if (!desktop && onBack != null) IconButton(shapes = IconButtonDefaults.shapes(), onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) }
                },
                actions = { actions() },
                scrollBehavior = scroll,
            )
        },
    ) { inner ->
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
            LazyColumn(
                modifier = if (desktop) Modifier.widthIn(max = 1040.dp).fillMaxSize() else Modifier.fillMaxSize(),
                contentPadding = PaddingValues(top = inner.calculateTopPadding(), bottom = inner.calculateBottomPadding() + 16.dp),
                content = content,
            )
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun GenresScreen(viewModel: KopuzViewModel, padding: PaddingValues, nav: Navigate) {
    val genres by produceState<List<String>?>(null) { value = viewModel.fetch { genres() }.orEmpty() }
    ListPage(t("genres"), padding, nav.back) {
        val list = genres
        if (list == null) {
            item { Centered(PaddingValues(32.dp)) { LoadingIndicator() } }
        } else {
            items(list, key = { it }) { genre ->
                ListItem(
                    modifier = Modifier.clickable { nav.genre(genre) },
                    headlineContent = { Text(genre) },
                    leadingContent = { Icon(Icons.Rounded.Sell, null) },
                )
            }
        }
    }
}

@Composable
fun GenreScreen(
    genre: String,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    nav: Navigate,
) {
    DetailScreen(
        title = genre, subtitle = null,
        art = Art.Target(K.ArtworkTarget.newBuilder().setCatalog("genre:$genre").build()),
        reloadKey = genre,
        load = { viewModel.fetch { genreTracks(genre) }.orEmpty() },
        current, favorites, viewModel::cover, actions, padding,
        onShuffle = viewModel::shuffle, onBack = nav.back,
        menu = { close ->
            DropdownMenuItem(text = { Text(t("play")) }, onClick = {
                close()
                viewModel.playContext(K.QueueContext.newBuilder().setGenre(K.QueueContext.Name.newBuilder().setName(genre)).build())
            })
        },
    )
}

/** The folders the library is read from, each opening the tracks under it. */
@Composable
fun FoldersScreen(viewModel: KopuzViewModel, padding: PaddingValues, nav: Navigate) {
    val view by viewModel.config.collectAsStateWithLifecycle()
    val folders = view?.config?.folderSourcesList.orEmpty().flatMap { source -> source.directoriesList.map { source.name to it } }
    ListPage(t("folders"), padding, nav.back) {
        if (folders.isEmpty()) item { Centered(PaddingValues(32.dp)) { Message(t("no_music_folders"), null) } }
        items(folders, key = { it.second }) { (name, path) ->
            ListItem(
                modifier = Modifier.clickable { nav.folder(path, path.substringAfterLast('/').ifBlank { name }) },
                headlineContent = { Text(path.substringAfterLast('/').ifBlank { path }) },
                supportingContent = { Text(path, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                leadingContent = { Icon(Icons.Rounded.Folder, null) },
            )
        }
    }
}

@Composable
fun FolderScreen(
    path: String,
    name: String,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    nav: Navigate,
) {
    DetailScreen(
        title = name, subtitle = path,
        art = Art.Target(K.ArtworkTarget.newBuilder().setCatalog("folder:$path").build()),
        reloadKey = path,
        load = { viewModel.fetch { folderTracks(path) }.orEmpty() },
        current, favorites, viewModel::cover, actions, padding,
        onShuffle = viewModel::shuffle, onBack = nav.back,
    )
}

@Composable
fun FavoritesScreen(
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    nav: Navigate,
) {
    DetailScreen(
        title = t("favorites"), subtitle = null,
        art = Art.Target(K.ArtworkTarget.newBuilder().setCatalog("favorites").build()),
        reloadKey = favorites,
        load = { viewModel.fetch { tracksByKeys(favorites.toList()) }.orEmpty() },
        current, favorites, viewModel::cover, actions, padding,
        onShuffle = viewModel::shuffle, onBack = nav.back,
    )
}

/** Listening activity over a period: totals, plays per day, and what was played most. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ActivityScreen(viewModel: KopuzViewModel, padding: PaddingValues, nav: Navigate) {
    var days by rememberSaveable { mutableStateOf<Int?>(30) }
    val stats by produceState<K.ListeningStats?>(null, days) { value = viewModel.fetch { listeningStats(days) } }
    ListPage(t("activity"), padding, nav.back) {
        item {
            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(listOf(7, 30, 365, null)) { span ->
                    FilterChip(
                        selected = days == span,
                        onClick = { days = span },
                        label = { Text(if (span == null) t("listening_all_time") else t(when (span) { 7 -> "listening_week"; 30 -> "listening_month"; else -> "listening_year" })) },
                    )
                }
            }
        }
        val current = stats
        if (current == null) {
            item { Centered(PaddingValues(32.dp)) { LoadingIndicator() } }
            return@ListPage
        }
        item {
            Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Counter(t("plays"), current.plays.toString(), Modifier.weight(1f))
                Counter("", t("listening_hours", "hours" to "%.1f".format(current.seconds / 3600.0)), Modifier.weight(1f))
            }
        }
        if (current.daysCount > 1) {
            item {
                val bar = MaterialTheme.colorScheme.primary
                val peak = current.daysList.maxOf { it.plays }.coerceAtLeast(1)
                Canvas(Modifier.fillMaxWidth().height(120.dp).padding(horizontal = 16.dp)) {
                    val width = size.width / current.daysCount
                    current.daysList.forEachIndexed { index, day ->
                        val height = size.height * day.plays / peak
                        drawRoundRect(
                            bar,
                            topLeft = Offset(index * width + width * 0.15f, size.height - height),
                            size = Size(width * 0.7f, height),
                            cornerRadius = CornerRadius(width * 0.2f),
                        )
                    }
                }
            }
        }
        if (current.tracksCount > 0) {
            item { SectionTitle(t("listening_top_tracks")) }
            itemsIndexed(current.tracksList, key = { i, it -> "t$i${it.key}" }) { index, track ->
                ListItem(
                    headlineContent = { Text(track.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    supportingContent = { Text(track.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    leadingContent = rowImage { Cover(Art.Track(track.key), false, viewModel::cover, MaterialTheme.shapes.small, Modifier.size(44.dp)) },
                    trailingContent = { Text(t("plays", "count" to track.plays)) },
                    overlineContent = { Text("#${index + 1}") },
                )
            }
        }
        ranked(t("top_artists"), current.artistsList)
        ranked(t("listening_top_albums"), current.albumsList)
    }
}

private fun androidx.compose.foundation.lazy.LazyListScope.ranked(title: String, list: List<K.Ranked>) {
    if (list.isEmpty()) return
    item { SectionTitle(title) }
    itemsIndexed(list, key = { i, it -> "$title$i${it.name}" }) { index, entry ->
        ListItem(
            overlineContent = { Text("#${index + 1}") },
            headlineContent = { Text(entry.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            supportingContent = entry.detail.takeIf { it.isNotBlank() }?.let { { Text(it, maxLines = 1) } },
            trailingContent = { Text(t("plays", "count" to entry.plays)) },
        )
    }
}

@Composable
private fun Counter(label: String, value: String, modifier: Modifier) {
    androidx.compose.material3.Card(modifier) {
        Column(Modifier.padding(16.dp)) {
            Text(value, style = MaterialTheme.typography.headlineMediumEmphasized)
            if (label.isNotEmpty()) Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** A yes-or-no question with a destructive answer. */
@Composable
fun ConfirmDialog(title: String, body: String, confirm: String, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(body) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(confirm) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}
