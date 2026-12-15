@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.Playhead
import androidx.compose.runtime.derivedStateOf
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.StateFlow

/** Keep the last row reachable while allowing the list to draw behind the floating mini-player. */
@Composable
internal fun pageInsets(outer: PaddingValues): WindowInsets =
    if (LocalDesktopTablet.current) WindowInsets(0, 0, 0, 0)
    else ScaffoldDefaults.contentWindowInsets.union(WindowInsets(bottom = outer.calculateBottomPadding()))

/** A Fluent message, resolved in the current language. */
fun t(key: String, vararg args: Pair<String, Any>): String = I18n.t(key, *args)

typealias CoverLoader = suspend (Art, Boolean) -> ImageBitmap?

/** What a track row's menu can do; a null action hides its entry. */
data class TrackActions(
    val play: (List<TrackInfo>, Int) -> Unit,
    val playNext: (TrackInfo) -> Unit,
    val addToQueue: (TrackInfo) -> Unit,
    val toggleFavorite: (String) -> Unit,
    val openAlbum: ((TrackInfo) -> Unit)?,
    val openArtist: ((TrackInfo) -> Unit)?,
    val addToPlaylist: ((TrackInfo) -> Unit)? = null,
    val saveSelection: ((List<TrackInfo>) -> Unit)? = null,
    val startRadio: ((TrackInfo) -> Unit)? = null,
    val download: ((TrackInfo) -> Unit)? = null,
    val removeAt: ((Int) -> Unit)? = null,
    val more: (@Composable (TrackInfo, () -> Unit) -> Unit)? = null,
    val move: ((Int, Int) -> Unit)? = null,
)

@Composable
fun Cover(
    art: Art,
    hq: Boolean,
    cover: CoverLoader,
    shape: Shape,
    modifier: Modifier = Modifier,
    placeholder: ImageVector = Icons.Rounded.MusicNote,
    preview: ImageBitmap? = null,
) {
    val image by androidx.compose.runtime.key(art, hq) {
        produceState(preview) { cover(art, hq)?.let { value = it } }
    }
    Box(
        modifier = modifier.clip(shape).background(MaterialTheme.colorScheme.surfaceContainerHighest),
        contentAlignment = Alignment.Center,
    ) {
        val bitmap = image
        if (bitmap != null) {
            Image(bitmap, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            Icon(
                placeholder,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.fillMaxSize(0.4f),
            )
        }
    }
}

@Composable
internal fun rowImage(content: @Composable () -> Unit): (@Composable () -> Unit)? =
    if (LocalShowRowImages.current) content else null

@Composable
fun TrackRow(
    tracks: List<TrackInfo>,
    index: Int,
    current: Boolean,
    favorite: Boolean,
    cover: CoverLoader,
    actions: TrackActions,
) {
    val kopuz = kopuzLook()
    val desktop = LocalDesktopTablet.current
    val track = tracks[index]
    val colors = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val row = if (kopuz) Modifier else {
        val shapes = ListItemDefaults.segmentedShapes(index, tracks.size)
        Modifier.padding(horizontal = if (desktop) 20.dp else 16.dp).padding(bottom = ListItemDefaults.SegmentedGap)
            .clip(if (current) shapes.selectedShape else shapes.shape)
    }
    ListItem(
        modifier = row.combinedClickable(
            onClick = { actions.play(tracks, index) },
            onLongClick = {
                haptics.longPress()
                menu = true
            },
        ),
        headlineContent = {
            if (desktop) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Column(Modifier.weight(1.2f)) {
                        Text(
                            track.title, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            style = if (current && !kopuz) MaterialTheme.typography.titleMediumEmphasized else MaterialTheme.typography.bodyLarge,
                        )
                        if (track.artist.isNotBlank()) {
                            Text(
                                track.artist,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodySmall,
                                color = if (current && !kopuz) colors.onSecondaryContainer.copy(alpha = 0.8f) else colors.onSurfaceVariant,
                            )
                        }
                    }
                    if (track.album.isNotBlank()) {
                        Text(
                            track.album,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.bodyMedium,
                            color = if (current && !kopuz) colors.onSecondaryContainer.copy(alpha = 0.8f) else colors.onSurfaceVariant,
                            modifier = Modifier.weight(0.9f),
                        )
                    }
                }
            } else {
                Text(
                    track.title, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = if (current && !kopuz) MaterialTheme.typography.titleMediumEmphasized else MaterialTheme.typography.bodyLarge,
                )
            }
        },
        supportingContent = if (desktop) null else {
            {
                Text(
                    listOf(track.artist, track.album).filter { it.isNotBlank() }.joinToString(" · "),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        },
        leadingContent = rowImage {
            Cover(
                Art.Track(track.key),
                hq = false,
                cover = cover,
                shape = if (desktop) RoundedCornerShape(10.dp) else MaterialTheme.shapes.medium,
                modifier = Modifier.size(if (desktop) 44.dp else 56.dp),
            )
        },
        trailingContent = {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (desktop) {
                    IconButton(
                        onClick = {
                            haptics.toggle(!favorite)
                            actions.toggleFavorite(track.key)
                        },
                        modifier = Modifier.size(36.dp),
                    ) {
                        Icon(
                            if (favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                            contentDescription = t(if (favorite) "remove_from_favorites" else "add_to_favorites"),
                            tint = if (favorite) colors.tertiary else colors.onSurfaceVariant.copy(alpha = 0.65f),
                            modifier = Modifier.size(18.dp),
                        )
                    }
                    if (track.hasDurationMs() && track.durationMs > 0L) {
                        Text(
                            formatTime(track.durationMs),
                            style = MaterialTheme.typography.labelMedium,
                            color = if (current && !kopuz) colors.onSecondaryContainer else colors.onSurfaceVariant,
                            modifier = Modifier.widthIn(min = 42.dp),
                        )
                    }
                }
                Box {
                    IconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) {
                        Icon(Icons.Rounded.MoreVert, t("more_actions_for", "name" to track.title))
                    }
                    if (menu) DropdownMenu(expanded = true, onDismissRequest = { menu = false }) {
                    MenuEntry(t("play_next"), Icons.AutoMirrored.Rounded.QueueMusic) {
                        menu = false
                        actions.playNext(track)
                    }
                    MenuEntry(t("add_to_queue"), Icons.AutoMirrored.Rounded.PlaylistAdd) {
                        menu = false
                        actions.addToQueue(track)
                    }
                    actions.addToPlaylist?.let { add ->
                        MenuEntry(t("add_to_playlist"), Icons.AutoMirrored.Rounded.PlaylistAdd) {
                            menu = false
                            add(track)
                        }
                    }
                    actions.startRadio?.let { radio ->
                        MenuEntry(t("start_radio"), Icons.Rounded.Radio) {
                            menu = false
                            radio(track)
                        }
                    }
                    actions.download?.takeIf { !track.offline }?.let { download ->
                        MenuEntry(t("download_offline"), Icons.Rounded.Download) {
                            menu = false
                            download(track)
                        }
                    }
                    actions.move?.let { move ->
                        if (index > 0) {
                            MenuEntry(t("move_up"), Icons.Rounded.ArrowUpward) {
                                menu = false
                                move(index, index - 1)
                            }
                        }
                        if (index < tracks.lastIndex) {
                            MenuEntry(t("move_down"), Icons.Rounded.ArrowDownward) {
                                menu = false
                                move(index, index + 1)
                            }
                        }
                    }
                    actions.removeAt?.let { remove ->
                        MenuEntry(t("remove_from_playlist"), Icons.Rounded.RemoveCircleOutline) {
                            menu = false
                            remove(index)
                        }
                    }
                    MenuEntry(
                        t(if (favorite) "remove_from_favorites" else "add_to_favorites"),
                        if (favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    ) {
                        menu = false
                        haptics.toggle(!favorite)
                        actions.toggleFavorite(track.key)
                    }
                    if (actions.openAlbum != null && track.albumId.isNotBlank()) {
                        MenuEntry(t("go_to_album"), Icons.Rounded.Album) {
                            menu = false
                            actions.openAlbum.invoke(track)
                        }
                    }
                    if (actions.openArtist != null && track.creditsCount > 0) {
                        MenuEntry(t("go_to_artist"), Icons.Rounded.Person) {
                            menu = false
                            actions.openArtist.invoke(track)
                        }
                    }
                    actions.more?.invoke(track) { menu = false }
                }
                }
            }
        },
        colors = ListItemDefaults.colors(
            containerColor = when {
                !current -> if (kopuz) Color.Transparent else colors.surfaceContainer
                kopuz -> colors.primary.copy(alpha = 0.12f)
                else -> colors.secondaryContainer
            },
            headlineColor = when {
                !current -> colors.onSurface
                kopuz -> colors.primary
                else -> colors.onSecondaryContainer
            },
            supportingColor = if (current && !kopuz) colors.onSecondaryContainer else colors.onSurfaceVariant,
            leadingIconColor = if (current && !kopuz) colors.onSecondaryContainer else colors.onSurfaceVariant,
            trailingIconColor = if (current && !kopuz) colors.onSecondaryContainer else colors.onSurfaceVariant,
        ),
    )
}

@Composable
private fun MenuEntry(label: String, icon: ImageVector, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label) },
        leadingIcon = { Icon(icon, contentDescription = null) },
        onClick = onClick,
    )
}

/**
 * The playhead advanced every frame while playing. Collected here rather than above, so a new
 * anchor from the daemon recomposes only what reads the position, never the screen that holds it.
 */
@Composable
fun rememberPosition(playhead: StateFlow<Playhead>): State<Long> = produceState(0L, playhead) {
    playhead.collectLatest { head ->
        value = head.now()
        while (head.playing) {
            withFrameMillis { }
            value = head.now()
        }
    }
}

/** The position in whole seconds, which is all a clock label shows, so it recomposes once a second. */
@Composable
fun rememberSeconds(position: State<Long>): State<Long> = remember(position) { derivedStateOf { position.value / 1000 } }

@Composable
fun Centered(padding: PaddingValues, content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) { content() }
}

@Composable
fun Message(title: String, detail: String?) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, style = MaterialTheme.typography.titleLargeEmphasized)
        if (detail != null) {
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

fun formatTime(ms: Long): String {
    val seconds = ms / 1000
    return "%d:%02d".format(seconds / 60, seconds % 60)
}
