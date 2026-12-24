@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.FileOpen
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.FolderOff
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.IconButton
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import kopuz.v1.KopuzOuterClass.PlaylistCapability
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.createFolder
import moe.kopuz.kopuz.compose.deleteFolder
import moe.kopuz.kopuz.compose.editPlaylist
import moe.kopuz.kopuz.compose.importCsv
import moe.kopuz.kopuz.compose.importLink
import moe.kopuz.kopuz.compose.importM3u
import moe.kopuz.kopuz.compose.movePlaylist
import moe.kopuz.kopuz.compose.refreshPlaylist
import moe.kopuz.kopuz.compose.renameFolder
import moe.kopuz.kopuz.compose.reorderPlaylist
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass.PlaylistInfo
import moe.kopuz.kopuz.compose.Art

/** Asks for a playlist name, for a new playlist or a rename. */
@Composable
fun NameDialog(title: String, initial: String, confirm: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var name by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            OutlinedTextField(name, { name = it }, label = { Text(t("playlist_name_input")) }, singleLine = true)
        },
        confirmButton = {
            TextButton(enabled = name.isNotBlank(), onClick = { onConfirm(name.trim()) }) { Text(confirm) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

/** Picks the playlist tracks go into, or starts a new one holding them. */
@Composable
fun PlaylistPicker(
    playlists: List<PlaylistInfo>,
    cover: CoverLoader,
    onDismiss: () -> Unit,
    onPick: (PlaylistInfo) -> Unit,
    onNew: ((String) -> Unit)?,
) {
    var naming by remember { mutableStateOf(false) }
    if (naming && onNew != null) {
        NameDialog(t("add_playlist"), "", t("create"), { naming = false }) {
            naming = false
            onNew(it)
        }
        return
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t(if (onNew == null) "playlists" else "add_to_playlist")) },
        text = {
            LazyColumn(Modifier.heightIn(max = 420.dp)) {
                if (onNew != null) item {
                    ListItem(
                        modifier = Modifier.clickable { naming = true },
                        headlineContent = { Text(t("add_playlist")) },
                        leadingContent = { Icon(Icons.Rounded.Add, null) },
                    )
                }
                items(playlists, key = { it.id }) { playlist ->
                    ListItem(
                        modifier = Modifier.clickable { onPick(playlist) },
                        headlineContent = { Text(playlist.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        leadingContent = {
                            Cover(
                                Art.Playlist(playlist.id), false, cover, MaterialTheme.shapes.small,
                                Modifier.size(40.dp), Icons.AutoMirrored.Rounded.QueueMusic,
                            )
                        },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

/** A playlist's page: its tracks, reorderable where the source allows, and every edit the source takes. */
@Composable
fun PlaylistScreen(
    playlist: PlaylistInfo,
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    onBack: () -> Unit,
) {
    var dialog by remember { mutableStateOf<String?>(null) }
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val library by viewModel.library.collectAsStateWithLifecycle()
    val editable = capabilities.playlists != PlaylistCapability.PLAYLIST_CAPABILITY_NONE
    val reorderable = capabilities.playlists == PlaylistCapability.PLAYLIST_CAPABILITY_REORDER
    LaunchedEffect(playlist.id, capabilities.sync) {
        if (capabilities.sync) viewModel.attempt { refreshPlaylist(playlist.id) }
    }
    val rows = actions.copy(
        removeAt = if (editable) { { viewModel.removeFromPlaylist(playlist, it) } } else actions.removeAt,
        move = if (reorderable) {
            { from, to -> viewModel.playlistCommand { reorderPlaylist(playlist.id, from, to) } }
        } else {
            actions.move
        },
    )
    DetailScreen(
        title = playlist.name,
        subtitle = null,
        art = Art.Playlist(playlist.id),
        reloadKey = playlist.trackKeysList,
        load = { viewModel.playlistTracks(playlist) },
        current, favorites, viewModel::cover, rows, padding,
        onShuffle = viewModel::shuffle,
        onBack = onBack,
        menu = { close ->
            if (capabilities.playlistRadio) {
                DropdownMenuItem(text = { Text(t("start_radio")) }, onClick = {
                    close()
                    viewModel.playContext(K.QueueContext.newBuilder().setPlaylistRadio(K.QueueContext.Id.newBuilder().setId(playlist.id)).build())
                })
            }
            if (capabilities.downloads) {
                DropdownMenuItem(text = { Text(t("download_offline")) }, onClick = {
                    close()
                    viewModel.download(playlist.trackKeysList)
                })
            }
            DropdownMenuItem(text = { Text(t("refresh")) }, onClick = {
                close()
                viewModel.playlistCommand { refreshPlaylist(playlist.id) }
            })
            if (editable) {
                DropdownMenuItem(text = { Text(t(if (capabilities.playlistDetails) "playlist_edit_details" else "rename_playlist")) }, onClick = {
                    close()
                    dialog = "edit"
                })
                if (library.folders.isNotEmpty()) {
                    DropdownMenuItem(text = { Text(t("move_to_folder")) }, onClick = {
                        close()
                        dialog = "move"
                    })
                }
                DropdownMenuItem(text = { Text(t("delete_playlist")) }, onClick = {
                    close()
                    dialog = "delete"
                })
            }
        },
    )
    when (dialog) {
        "edit" -> EditPlaylistDialog(viewModel, playlist, capabilities.playlistDetails, { dialog = null }) { name, description, privacy ->
            dialog = null
            viewModel.playlistCommand { editPlaylist(playlist.id, name, description, privacy) }
        }
        "move" -> FolderPicker(library.folders, library.folders.firstOrNull { playlist.id in it.playlistIdsList }?.id, { dialog = null }) { folder ->
            dialog = null
            viewModel.playlistCommand { movePlaylist(playlist.id, folder) }
        }
        "delete" -> ConfirmDialog(t("delete_playlist"), playlist.name, t("delete"), { dialog = null }) {
            dialog = null
            viewModel.deletePlaylist(playlist)
            onBack()
        }
    }
}

@Composable
private fun EditPlaylistDialog(
    viewModel: KopuzViewModel,
    playlist: PlaylistInfo,
    details: Boolean,
    onDismiss: () -> Unit,
    onSave: (String, String?, K.PlaylistPrivacy?) -> Unit,
) {
    val loaded by produceState(!details to null as K.CatalogDetail?, playlist.id, details) {
        value = true to if (details) {
            viewModel.fetch { catalogDetail(K.CatalogItemKind.CATALOG_ITEM_PLAYLIST, playlist.id) }
        } else {
            null
        }
    }
    val detail = loaded.second
    var name by remember { mutableStateOf(playlist.name) }
    var description by remember(detail) { mutableStateOf(detail?.description.orEmpty()) }
    var privacy by remember(detail) {
        mutableStateOf(
            detail?.takeIf { it.hasPrivacy() }?.privacy ?: K.PlaylistPrivacy.PLAYLIST_PRIVACY_PRIVATE,
        )
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t(if (details) "playlist_edit_details" else "rename_playlist")) },
        text = {
            if (details && !loaded.first) {
                Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                    LoadingIndicator()
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(name, { name = it }, label = { Text(t("playlist_name_input")) }, singleLine = true)
                    if (details) {
                        OutlinedTextField(description, { description = it }, label = { Text(t("playlist_description")) }, minLines = 2)
                        Text(t("playlist_privacy"), style = MaterialTheme.typography.labelLarge)
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(
                                K.PlaylistPrivacy.PLAYLIST_PRIVACY_PRIVATE to "playlist_privacy_private",
                                K.PlaylistPrivacy.PLAYLIST_PRIVACY_UNLISTED to "playlist_privacy_unlisted",
                                K.PlaylistPrivacy.PLAYLIST_PRIVACY_PUBLIC to "playlist_privacy_public",
                            ).forEach { (value, label) ->
                                FilterChip(selected = privacy == value, onClick = { privacy = value }, label = { Text(t(label)) })
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = name.isNotBlank() && (!details || loaded.first),
                onClick = {
                    onSave(name.trim(), description.takeIf { details }, privacy.takeIf { details })
                },
            ) { Text(t("save")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

/** Picks the folder a playlist moves to, or none. */
@Composable
fun FolderPicker(folders: List<K.PlaylistFolderInfo>, current: String?, onDismiss: () -> Unit, onPick: (String?) -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("move_to_folder")) },
        text = {
            LazyColumn(Modifier.heightIn(max = 420.dp)) {
                if (current != null) {
                    item {
                        ListItem(
                            modifier = Modifier.clickable { onPick(null) },
                            headlineContent = { Text(t("remove_from_folder")) },
                            leadingContent = { Icon(Icons.Rounded.FolderOff, null) },
                        )
                    }
                }
                items(folders, key = { it.id }) { folder ->
                    ListItem(
                        modifier = Modifier.clickable { onPick(folder.id) },
                        headlineContent = { Text(folder.name) },
                        leadingContent = { Icon(Icons.Rounded.Folder, null) },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

/** The Playlists tab: new playlist, imports, folders holding their playlists, then the loose ones. */
fun LazyListScope.playlistRows(
    library: moe.kopuz.kopuz.compose.LibraryState,
    cover: CoverLoader,
    expanded: Set<String>,
    onToggleFolder: (String) -> Unit,
    onPlaylist: (PlaylistInfo) -> Unit,
    onFolderMenu: (K.PlaylistFolderInfo) -> Unit,
    header: @Composable () -> Unit,
) {
    item(key = "header") { header() }
    val byId = library.playlists.associateBy { it.id }
    val filed = library.folders.flatMap { it.playlistIdsList }.toSet()
    library.folders.forEach { folder ->
        item(key = "folder:" + folder.id) {
            ListItem(
                modifier = Modifier.clickable { onToggleFolder(folder.id) },
                headlineContent = { Text(folder.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                supportingContent = { Text(t("playlist_folder_count", "count" to folder.playlistIdsCount)) },
                leadingContent = {
                    Box(Modifier.size(56.dp), contentAlignment = Alignment.Center) {
                        Icon(if (folder.id in expanded) Icons.Rounded.FolderOpen else Icons.Rounded.Folder, null)
                    }
                },
                trailingContent = {
                    IconButton(shapes = IconButtonDefaults.shapes(), onClick = { onFolderMenu(folder) }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
                },
            )
        }
        if (folder.id in expanded) {
            items(folder.playlistIdsList.mapNotNull(byId::get), key = { "in:" + folder.id + ":" + it.id }) { playlist ->
                PlaylistRow(playlist, cover, Modifier.padding(start = 24.dp)) { onPlaylist(playlist) }
            }
        }
    }
    items(library.playlists.filter { it.id !in filed }, key = { it.id }) { playlist ->
        PlaylistRow(playlist, cover, Modifier) { onPlaylist(playlist) }
    }
}

@Composable
private fun PlaylistRow(playlist: PlaylistInfo, cover: CoverLoader, modifier: Modifier, onClick: () -> Unit) {
    ListItem(
        modifier = modifier.clickable(onClick = onClick),
        headlineContent = { Text(playlist.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = { Text(t("track_count", "count" to playlist.trackKeysCount)) },
        leadingContent = {
            Cover(Art.Playlist(playlist.id), false, cover, MaterialTheme.shapes.medium, Modifier.size(56.dp), Icons.AutoMirrored.Rounded.QueueMusic)
        },
    )
}

/** The Playlists tab's top: new playlist, new folder, and the three imports. */
@Composable
fun PlaylistTools(viewModel: KopuzViewModel) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    var dialog by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun imported(result: Result<K.PlaylistImport>) {
        result.onSuccess { done ->
            viewModel.notify(
                if (done.missingCount == 0) t("playlist_imported", "matched" to done.matched)
                else t("playlist_imported_partly", "matched" to done.matched, "missing" to done.missingCount),
            )
            viewModel.playlistCommand { }
        }.onFailure(viewModel::failed)
    }
    val pickM3u = rememberTextPicker("audio/x-mpegurl", "audio/mpegurl", "application/vnd.apple.mpegurl", "*/*") { name, text ->
        scope.launch { imported(viewModel.attempt { importM3u(name, text) }) }
    }
    val pickCsv = rememberTextPicker("text/csv", "text/comma-separated-values", "*/*") { name, text ->
        scope.launch { imported(viewModel.attempt { importCsv(name, text) }) }
    }
    if (capabilities.playlists == PlaylistCapability.PLAYLIST_CAPABILITY_NONE) return
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        item { AssistChip(onClick = { dialog = "playlist" }, label = { Text(t("add_playlist")) }, leadingIcon = { Icon(Icons.Rounded.Add, null) }) }
        item { AssistChip(onClick = { dialog = "folder" }, label = { Text(t("new_folder")) }, leadingIcon = { Icon(Icons.Rounded.CreateNewFolder, null) }) }
        item { AssistChip(onClick = pickM3u, label = { Text(t("import_playlist")) }, leadingIcon = { Icon(Icons.Rounded.FileOpen, null) }) }
        item { AssistChip(onClick = pickCsv, label = { Text(t("import_playlist_csv")) }, leadingIcon = { Icon(Icons.Rounded.FileOpen, null) }) }
        item { AssistChip(onClick = { dialog = "link" }, label = { Text(t("import_playlist_link")) }, leadingIcon = { Icon(Icons.Rounded.Link, null) }) }
    }
    when (dialog) {
        "playlist" -> NameDialog(t("add_playlist"), "", t("create"), { dialog = null }) {
            dialog = null
            viewModel.createPlaylist(it, emptyList())
        }
        "folder" -> NameDialog(t("new_folder"), "", t("create"), { dialog = null }) {
            dialog = null
            viewModel.playlistCommand { createFolder(it) }
        }
        "link" -> NameDialog(t("import_playlist_link"), "", t("import"), { dialog = null }) { link ->
            dialog = null
            scope.launch { imported(viewModel.attempt { importLink(link) }) }
        }
    }
}

/** Rename or delete a playlist folder. */
@Composable
fun FolderDialog(folder: K.PlaylistFolderInfo, viewModel: KopuzViewModel, onDismiss: () -> Unit) {
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    when {
        renaming -> NameDialog(t("rename_folder"), folder.name, t("save"), onDismiss) {
            onDismiss()
            viewModel.playlistCommand { renameFolder(folder.id, it) }
        }
        deleting -> ConfirmDialog(t("delete_folder"), folder.name, t("delete"), onDismiss) {
            onDismiss()
            viewModel.playlistCommand { deleteFolder(folder.id) }
        }
        else -> AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(folder.name) },
            text = {
                Column {
                    ListItem(modifier = Modifier.clickable { renaming = true }, headlineContent = { Text(t("rename_folder")) })
                    ListItem(modifier = Modifier.clickable { deleting = true }, headlineContent = { Text(t("delete_folder")) })
                }
            },
            confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
        )
    }
}
