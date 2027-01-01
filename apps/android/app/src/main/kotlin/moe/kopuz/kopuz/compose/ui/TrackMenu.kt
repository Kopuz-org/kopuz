@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import java.util.Locale
import androidx.compose.material.icons.rounded.Block
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Group
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbUp
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.graphics.Color
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.deleteTracks
import moe.kopuz.kopuz.compose.dontRecommend
import moe.kopuz.kopuz.compose.jamEnqueue
import moe.kopuz.kopuz.compose.jamStatus
import moe.kopuz.kopuz.compose.rate
import moe.kopuz.kopuz.compose.removeDownload
import moe.kopuz.kopuz.compose.setStars
import moe.kopuz.kopuz.compose.stats
import moe.kopuz.kopuz.compose.updateMetadata

/** Credited artists with a navigable key, deduplicated by key in billing order. */
internal fun creditedArtists(track: K.TrackInfo): List<K.ArtistCredit> =
    track.creditsList
        .filter { it.hasKey() && it.key.isNotBlank() }
        .distinctBy { it.key }

internal fun canQueueJam(status: K.JamStatus?): Boolean {
    val room = status?.takeIf { it.hasActive() }?.active ?: return false
    return room.isHost || room.policy != K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_ONLY
}

/** A track dialog the menu opens; it outlives the menu, so the app holds it. */
sealed interface TrackDialog {
    val track: K.TrackInfo

    data class Edit(override val track: K.TrackInfo) : TrackDialog
    data class Info(override val track: K.TrackInfo) : TrackDialog
    data class Artists(override val track: K.TrackInfo, val artists: List<K.ArtistCredit>) : TrackDialog
    data class Stars(override val track: K.TrackInfo) : TrackDialog
    data class Delete(override val track: K.TrackInfo) : TrackDialog
}

/** The menu entries past the basic ones, each where the active source supports it. */
@Composable
fun TrackMenuExtras(
    viewModel: KopuzViewModel,
    capabilities: K.SourceCapabilities,
    track: K.TrackInfo,
    close: () -> Unit,
    open: (TrackDialog) -> Unit,
) {
    val context = LocalContext.current
    val jam by produceState<K.JamStatus?>(null) { value = viewModel.fetch { jamStatus() } }
    if (capabilities.rate) {
        DropdownMenuItem(text = { Text(t("catalog_like")) }, leadingIcon = { Icon(Icons.Rounded.ThumbUp, null) }, onClick = {
            close()
            viewModel.command { rate(track.key, K.Rating.RATING_LIKE) }
        })
        DropdownMenuItem(text = { Text(t("catalog_dislike")) }, leadingIcon = { Icon(Icons.Rounded.ThumbDown, null) }, onClick = {
            close()
            viewModel.command { rate(track.key, K.Rating.RATING_DISLIKE) }
        })
    }
    if (capabilities.ratings) {
        DropdownMenuItem(text = { Text(t("rating")) }, leadingIcon = { Icon(Icons.Rounded.Star, null) }, onClick = {
            close()
            open(TrackDialog.Stars(track))
        })
    }
    if (capabilities.dontRecommend) {
        DropdownMenuItem(text = { Text(t("dont_recommend")) }, leadingIcon = { Icon(Icons.Rounded.Block, null) }, onClick = {
            close()
            viewModel.command { dontRecommend(track.key) }
        })
    }
    if (canQueueJam(jam)) {
        DropdownMenuItem(text = { Text(t("mac_add_to_jam")) }, leadingIcon = { Icon(Icons.Rounded.Group, null) }, onClick = {
            close()
            viewModel.command { jamEnqueue(listOf(track.key), next = false) }
        })
    }
    DropdownMenuItem(text = { Text(t("share")) }, leadingIcon = { Icon(Icons.Rounded.Share, null) }, onClick = {
        close()
        viewModel.fetchTrackWebUrl(track) { url ->
            if (url != null) shareText(context, url) else viewModel.notify(t("share_no_page"))
        }
    })
    DropdownMenuItem(text = { Text(t("mac_copy_link")) }, leadingIcon = { Icon(Icons.Rounded.ContentCopy, null) }, onClick = {
        close()
        viewModel.fetchTrackWebUrl(track) { url ->
            if (url != null) {
                val manager = context.getSystemService(ClipboardManager::class.java)
                manager?.setPrimaryClip(ClipData.newPlainText(track.title, url))
                viewModel.notify(t("qt_copied"))
            } else {
                viewModel.notify(t("share_no_page"))
            }
        }
    })
    if (track.offline && capabilities.downloads) {
        DropdownMenuItem(text = { Text(t("remove_download")) }, leadingIcon = { Icon(Icons.Rounded.DownloadDone, null) }, onClick = {
            close()
            viewModel.command { removeDownload(track.key) }
        })
    }
    DropdownMenuItem(text = { Text(t("view_metadata")) }, leadingIcon = { Icon(Icons.Rounded.Info, null) }, onClick = {
        close()
        open(TrackDialog.Info(track))
    })
    if (capabilities.editTags) {
        DropdownMenuItem(text = { Text(t("edit_metadata")) }, leadingIcon = { Icon(Icons.Rounded.Edit, null) }, onClick = {
            close()
            open(TrackDialog.Edit(track))
        })
    }
    PluginActionItems(viewModel, K.ActionPlace.ACTION_PLACE_TRACK, close) { it.addTrackKeys(track.key) }
    if (capabilities.deleteFromDisk) {
        DropdownMenuItem(text = { Text(t("delete_song")) }, leadingIcon = { Icon(Icons.Rounded.Delete, null) }, onClick = {
            close()
            open(TrackDialog.Delete(track))
        })
    }
}

/** Shows whichever track dialog is open. */
@Composable
fun TrackDialogHost(
    viewModel: KopuzViewModel,
    dialog: TrackDialog?,
    onOpenArtist: (String) -> Unit = {},
    onDismiss: () -> Unit,
) {
    when (dialog) {
        null -> Unit
        is TrackDialog.Edit -> EditTagsDialog(viewModel, dialog.track, onDismiss)
        is TrackDialog.Info -> TrackInfoDialog(dialog.track, onDismiss)
        is TrackDialog.Artists -> ArtistsDialog(dialog.artists, onOpenArtist, onDismiss)
        is TrackDialog.Stars -> StarsDialog(viewModel, dialog.track, onDismiss)
        is TrackDialog.Delete -> ConfirmDialog(t("delete_song"), dialog.track.title, t("delete"), onDismiss) {
            onDismiss()
            viewModel.command { deleteTracks(listOf(dialog.track.key), fromDisk = true) }
        }
    }
}

internal fun formatKhz(hz: Int): String =
    if (hz % 1000 == 0) "${hz / 1000}" else String.format(Locale.US, "%.1f", hz / 1000.0)

internal fun trackInfoRows(track: K.TrackInfo): List<Pair<String, String>> = buildList {
    if (track.title.isNotBlank()) add(t("title") to track.title)
    if (track.artist.isNotBlank()) add(t("artist") to track.artist)
    if (track.album.isNotBlank()) add(t("album") to track.album)
    if (track.hasDurationMs() && track.durationMs > 0) {
        val total = track.durationMs / 1000
        add(t("duration") to "%d:%02d".format(total / 60, total % 60))
    }
    val quality = buildList {
        if (track.hasFormat() && track.format.isNotBlank()) add(track.format)
        if (track.bitDepth > 0) add(t("bit_depth_bits", "bits" to track.bitDepth))
        if (track.khz > 0) add(t("sample_rate_khz", "khz" to formatKhz(track.khz)))
        if (track.bitrate > 0) add(t("bitrate_kbps", "kbps" to track.bitrate))
    }.joinToString(" · ")
    if (quality.isNotBlank()) add(t("sample_rate") to quality)
    if (track.hasPlays() && track.plays.isNotBlank()) add(t("plays") to track.plays)
}

@Composable
private fun TrackInfoDialog(track: K.TrackInfo, onDismiss: () -> Unit) {
    val rows = remember(track) { trackInfoRows(track) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("view_metadata")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                rows.forEach { (label, value) ->
                    Column {
                        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(value, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("close")) } },
    )
}

@Composable
private fun ArtistsDialog(artists: List<K.ArtistCredit>, onOpenArtist: (String) -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("go_to_artist")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                artists.forEach { credit ->
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.clickable {
                            onDismiss()
                            onOpenArtist(credit.key)
                        },
                        headlineContent = { Text(credit.name.ifBlank { credit.key }) },
                        leadingContent = { Icon(Icons.Rounded.Person, null) },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

@Composable
private fun StarsDialog(viewModel: KopuzViewModel, track: K.TrackInfo, onDismiss: () -> Unit) {
    val ratings by produceState<Map<String, Int>>(emptyMap(), track.key) {
        value = viewModel.fetch { stats() }?.ratingsMap.orEmpty()
    }
    var picked by remember(track.key) { mutableStateOf<Int?>(null) }
    val stars = picked ?: ratings[track.key] ?: 0
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(track.title) },
        text = {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                (1..5).forEach { n ->
                    IconButton(shapes = IconButtonDefaults.shapes(), onClick = { picked = if (stars == n) 0 else n }) {
                        Icon(if (n <= stars) Icons.Rounded.Star else Icons.Rounded.StarBorder, n.toString())
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                viewModel.command { setStars(track.key, stars) }
            }) { Text(t("save")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

@Composable
private fun EditTagsDialog(viewModel: KopuzViewModel, track: K.TrackInfo, onDismiss: () -> Unit) {
    var title by remember { mutableStateOf(track.title) }
    var artist by remember { mutableStateOf(track.artist) }
    var album by remember { mutableStateOf(track.album) }
    var number by remember { mutableStateOf(if (track.hasTrackNumber()) track.trackNumber.toString() else "") }
    var disc by remember { mutableStateOf(if (track.hasDiscNumber()) track.discNumber.toString() else "") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("edit_metadata")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(title, { title = it }, label = { Text(t("title")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                OutlinedTextField(artist, { artist = it }, label = { Text(t("artist")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                OutlinedTextField(album, { album = it }, label = { Text(t("album")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val digits = KeyboardOptions(keyboardType = KeyboardType.Number)
                    OutlinedTextField(number, { number = it.filter(Char::isDigit) }, label = { Text(t("track_number")) }, singleLine = true, keyboardOptions = digits, modifier = Modifier.weight(1f))
                    OutlinedTextField(disc, { disc = it.filter(Char::isDigit) }, label = { Text(t("disc_number")) }, singleLine = true, keyboardOptions = digits, modifier = Modifier.weight(1f))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                val patch = K.TrackMetadataPatch.newBuilder().setKey(track.key).apply {
                    if (title != track.title) setTitle(title)
                    if (artist != track.artist) setArtist(artist)
                    if (album != track.album) setAlbum(album)
                    number.toIntOrNull()?.let { setTrackNumber(it) } ?: run { if (track.hasTrackNumber()) setClearTrackNumber(true) }
                    disc.toIntOrNull()?.let { setDiscNumber(it) } ?: run { if (track.hasDiscNumber()) setClearDiscNumber(true) }
                }.build()
                viewModel.command { updateMetadata(patch) }
            }) { Text(t("save")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}
