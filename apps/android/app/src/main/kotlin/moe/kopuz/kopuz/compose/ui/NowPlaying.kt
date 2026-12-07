package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.background
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass.ConfigView
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass.LoopMode
import kopuz.v1.KopuzOuterClass.Phase
import kopuz.v1.KopuzOuterClass.PlayerState
import kopuz.v1.KopuzOuterClass.QueueItem
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.Playhead

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MiniPlayer(
    track: TrackInfo,
    playing: Boolean,
    playhead: Playhead,
    cover: CoverLoader,
    onToggle: () -> Unit,
    onNext: () -> Unit,
    onOpen: () -> Unit,
) {
    val position by rememberPosition(playhead)
    val duration = track.durationMs.coerceAtLeast(1)
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(onClick = onOpen)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Cover(Art.Track(track.key), hq = false, cover = cover, shape = MaterialTheme.shapes.medium, modifier = Modifier.size(48.dp))
                Column(Modifier.weight(1f)) {
                    Text(track.title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        track.artist,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                PlayPauseButton(playing, onToggle, large = false)
                IconButton(onClick = onNext) {
                    Icon(Icons.Rounded.SkipNext, t("next_track"))
                }
            }
            LinearWavyProgressIndicator(
                progress = { (position.toFloat() / duration).coerceIn(0f, 1f) },
                color = LocalKopuzColors.current.progress,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 8.dp),
                amplitude = { if (playing) 1f else 0f },
            )
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
fun NowPlaying(
    track: TrackInfo,
    player: PlayerState?,
    playhead: Playhead,
    favorite: Boolean,
    queue: List<QueueItem>,
    cover: CoverLoader,
    onClose: () -> Unit,
    viewModel: KopuzViewModel,
) {
    val playing = player?.phase == Phase.PHASE_PLAYING
    val shuffle = player?.queue?.shuffle == true
    val loop = player?.queue?.loop ?: LoopMode.LOOP_MODE_NONE
    var showQueue by remember { mutableStateOf(false) }
    var showLyrics by remember { mutableStateOf(false) }
    val view by viewModel.config.collectAsStateWithLifecycle()
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
        if (coverCast(view)) Backdrop(track, cover, view)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .windowInsetsPadding(WindowInsets.systemBars)
                .padding(horizontal = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(Modifier.fillMaxWidth().height(64.dp), verticalAlignment = Alignment.CenterVertically) {
                FilledTonalIconButton(onClick = onClose) {
                    Icon(Icons.Rounded.KeyboardArrowDown, t("close"))
                }
                Spacer(Modifier.weight(1f))
                Text(t("now_playing"), style = MaterialTheme.typography.labelLarge)
                Spacer(Modifier.weight(1f))
                FilledTonalIconToggleButton(
                    checked = showLyrics,
                    onCheckedChange = { showLyrics = it },
                    shapes = IconButtonDefaults.toggleableShapes(),
                ) {
                    Icon(Icons.Rounded.Lyrics, t("lyrics"))
                }
                Spacer(Modifier.width(8.dp))
                FilledTonalIconButton(onClick = { showQueue = true }) {
                    Icon(Icons.AutoMirrored.Rounded.QueueMusic, t("up_next"))
                }
            }
            if (showLyrics) {
                LyricsView(track.key, playhead, viewModel::lyrics, viewModel::seek, Modifier.fillMaxWidth().weight(1f))
            } else {
                Spacer(Modifier.weight(1f))
                Cover(
                    Art.Track(track.key),
                    hq = true,
                    cover = cover,
                    shape = RoundedCornerShape(32.dp),
                    modifier = Modifier.fillMaxWidth().aspectRatio(1f),
                )
            }
            Spacer(Modifier.height(32.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(track.title, style = MaterialTheme.typography.headlineMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(
                        track.artist,
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                FilledTonalIconToggleButton(
                    checked = favorite,
                    onCheckedChange = { viewModel.toggleFavorite(track.key) },
                    shapes = IconButtonDefaults.toggleableShapes(),
                ) {
                    Icon(
                        if (favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        t(if (favorite) "remove_from_favorites" else "add_to_favorites"),
                    )
                }
            }
            Spacer(Modifier.height(24.dp))
            SeekBar(track, playing, playhead, viewModel::seek)
            Spacer(Modifier.height(16.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconToggleButton(checked = shuffle, onCheckedChange = { viewModel.toggleShuffle() }) {
                    Icon(Icons.Rounded.Shuffle, t("shuffle"))
                }
                FilledTonalIconButton(
                    onClick = viewModel::previous,
                    shapes = IconButtonDefaults.shapes(),
                    modifier = Modifier.size(IconButtonDefaults.mediumContainerSize()),
                ) {
                    Icon(Icons.Rounded.SkipPrevious, t("previous_track"))
                }
                PlayPauseButton(playing, viewModel::toggle, large = true)
                FilledTonalIconButton(
                    onClick = viewModel::next,
                    shapes = IconButtonDefaults.shapes(),
                    modifier = Modifier.size(IconButtonDefaults.mediumContainerSize()),
                ) {
                    Icon(Icons.Rounded.SkipNext, t("next_track"))
                }
                IconToggleButton(checked = loop != LoopMode.LOOP_MODE_NONE, onCheckedChange = { viewModel.cycleLoop() }) {
                    Icon(
                        if (loop == LoopMode.LOOP_MODE_TRACK) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        t("repeat_queue"),
                    )
                }
            }
            if (showLyrics) Spacer(Modifier.height(24.dp)) else Spacer(Modifier.weight(1f))
        }
    }
    if (showQueue) {
        ModalBottomSheet(onDismissRequest = { showQueue = false }) {
            QueueSheet(
                queue = queue,
                currentIndex = player?.queue?.takeIf { it.hasIndex() }?.index,
                cover = cover,
                onJump = viewModel::jump,
                onRemove = viewModel::removeFromQueue,
            )
        }
    }
}

/**
 * The playing cover behind Now Playing, as the desktop draws it: blurred and darkened by the
 * cover-art background settings, or, for the album-art theme, a soft gradient into the canvas.
 */
@Composable
private fun Backdrop(track: TrackInfo, cover: CoverLoader, view: ConfigView?) {
    val config = view?.config
    val explicit = config?.coverArtBackground == true
    val blur = if (explicit) config.coverArtBlur else GRADIENT_BLUR
    val darkening = if (explicit) config.coverArtDarkening.coerceAtMost(95) else GRADIENT_DARKENING
    val canvas = MaterialTheme.colorScheme.surface
    Box(Modifier.fillMaxSize()) {
        Cover(
            Art.Track(track.key), hq = false, cover = cover,
            shape = RectangleShape,
            modifier = Modifier.fillMaxSize().blur(blur.dp, BlurredEdgeTreatment.Rectangle),
        )
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = darkening / 100f)))
        if (!explicit) {
            Box(
                Modifier.fillMaxSize().background(
                    Brush.verticalGradient(0f to Color.Transparent, 0.75f to canvas.copy(alpha = 0.85f), 1f to canvas),
                ),
            )
        }
    }
}

private const val GRADIENT_BLUR = 80
private const val GRADIENT_DARKENING = 45

@Composable
private fun QueueSheet(
    queue: List<QueueItem>,
    currentIndex: Int?,
    cover: CoverLoader,
    onJump: (Int) -> Unit,
    onRemove: (Int) -> Unit,
) {
    val list = rememberLazyListState()
    LaunchedEffect(currentIndex) { if (currentIndex != null) list.scrollToItem(currentIndex.coerceAtLeast(0)) }
    Text(
        t("up_next"),
        style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
    )
    LazyColumn(state = list) {
        items(queue, key = { "${it.index}:${it.track.key}" }) { item ->
            val current = item.index == currentIndex
            ListItem(
                modifier = Modifier.clickable { onJump(item.index) },
                headlineContent = { Text(item.track.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                supportingContent = { Text(item.track.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                leadingContent = {
                    Cover(Art.Track(item.track.key), false, cover, MaterialTheme.shapes.medium, Modifier.size(48.dp))
                },
                trailingContent = {
                    if (!current) {
                        IconButton(onClick = { onRemove(item.index) }) {
                            Icon(Icons.Rounded.Close, t("remove"))
                        }
                    }
                },
                colors = ListItemDefaults.colors(
                    containerColor = if (current) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent,
                ),
            )
        }
    }
}

/** The wavy line is the playhead; a tap or a drag along it seeks. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SeekBar(track: TrackInfo, playing: Boolean, playhead: Playhead, onSeek: (Long) -> Unit) {
    val position by rememberPosition(playhead)
    val duration = track.durationMs.coerceAtLeast(1)
    var scrub by remember { mutableStateOf<Float?>(null) }
    val seekable = track.seekable && track.hasDurationMs()
    Column(Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(48.dp)
                .then(
                    if (!seekable) Modifier else Modifier
                        .pointerInput(duration) {
                            detectTapGestures { onSeek((it.x / size.width * duration).toLong().coerceIn(0, duration)) }
                        }
                        .pointerInput(duration) {
                            detectHorizontalDragGestures(
                                onDragStart = { scrub = (it.x / size.width).coerceIn(0f, 1f) },
                                onDragEnd = {
                                    scrub?.let { onSeek((it * duration).toLong()) }
                                    scrub = null
                                },
                                onDragCancel = { scrub = null },
                            ) { change, _ -> scrub = (change.position.x / size.width).coerceIn(0f, 1f) }
                        },
                ),
            contentAlignment = Alignment.Center,
        ) {
            LinearWavyProgressIndicator(
                progress = { scrub ?: (position.toFloat() / duration).coerceIn(0f, 1f) },
                color = LocalKopuzColors.current.progress,
                modifier = Modifier.fillMaxWidth(),
                amplitude = { if (playing && scrub == null) 1f else 0f },
            )
        }
        Row(Modifier.fillMaxWidth()) {
            val shown = scrub?.let { (it * duration).toLong() } ?: position
            Text(formatTime(shown), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.weight(1f))
            if (track.hasDurationMs()) {
                Text(formatTime(track.durationMs), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** Play and pause morph between a circle and a rounded square, as Expressive's toggle buttons do. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun PlayPauseButton(playing: Boolean, onToggle: () -> Unit, large: Boolean) {
    val shapes = if (large) {
        IconButtonDefaults.shapes(
            shape = if (playing) IconButtonDefaults.largeSquareShape else IconButtonDefaults.largeRoundShape,
            pressedShape = IconButtonDefaults.largePressedShape,
        )
    } else {
        IconButtonDefaults.shapes(
            shape = if (playing) IconButtonDefaults.smallSquareShape else IconButtonDefaults.smallRoundShape,
            pressedShape = IconButtonDefaults.smallPressedShape,
        )
    }
    val size = if (large) IconButtonDefaults.largeContainerSize() else IconButtonDefaults.mediumContainerSize()
    val iconSize = if (large) IconButtonDefaults.largeIconSize else IconButtonDefaults.mediumIconSize
    FilledIconButton(onClick = onToggle, shapes = shapes, modifier = Modifier.size(size)) {
        Icon(
            if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            t(if (playing) "pause" else "play"),
            Modifier.size(iconSize),
        )
    }
}
