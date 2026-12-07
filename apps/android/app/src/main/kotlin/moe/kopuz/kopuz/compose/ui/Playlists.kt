package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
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
    onNew: (String) -> Unit,
) {
    var naming by remember { mutableStateOf(false) }
    if (naming) {
        NameDialog(t("add_playlist"), "", t("create"), onDismiss) { onNew(it) }
        return
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("add_to_playlist")) },
        text = {
            LazyColumn(Modifier.heightIn(max = 420.dp)) {
                item {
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
