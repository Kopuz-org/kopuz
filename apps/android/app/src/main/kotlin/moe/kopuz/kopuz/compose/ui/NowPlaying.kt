@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.FilledTonalToggleButton
import androidx.compose.material3.ToggleButtonDefaults
import androidx.compose.material3.ToggleButton
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.ButtonGroup
import androidx.compose.material3.SliderState
import kotlin.math.sin
import kotlin.math.PI
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.unit.DpSize
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Slider
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.Canvas
import androidx.compose.material3.ButtonDefaults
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.background
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass.LoopMode
import kopuz.v1.KopuzOuterClass.Phase
import kopuz.v1.KopuzOuterClass.PlayerState
import kopuz.v1.KopuzOuterClass.QueueItem
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.Playhead
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.snapshotFlow
import androidx.compose.animation.core.Animatable
import kotlinx.coroutines.flow.StateFlow

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MiniPlayer(
    track: TrackInfo,
    playing: Boolean,
    playhead: StateFlow<Playhead>,
    cover: CoverLoader,
    onToggle: () -> Unit,
    onNext: () -> Unit,
    onOpen: () -> Unit,
    onPrevious: () -> Unit = {},
) {
    if (kopuzLook()) {
        KopuzMiniPlayer(track, playing, cover, onToggle, onNext, onOpen, onPrevious)
        return
    }
    val haptics = rememberHaptics()
    val position by rememberPosition(playhead)
    val duration = track.durationMs.coerceAtLeast(1)
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(onClick = onOpen)
                    .trackSwipe(onNext = onNext, onPrevious = onPrevious, onUp = onOpen)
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
                IconButton(shapes = IconButtonDefaults.shapes(), onClick = { haptics.tick(); onNext() }) {
                    Icon(Icons.Rounded.SkipNext, t("next_track"))
                }
            }
            LinearWavyProgressIndicator(
                progress = { (position.toFloat() / duration).coerceIn(0f, 1f) },
                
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
    playhead: StateFlow<Playhead>,
    favorite: Boolean,
    queue: List<QueueItem>,
    cover: CoverLoader,
    onClose: () -> Unit,
    viewModel: KopuzViewModel,
    actions: TrackActions? = null,
    playingFrom: String? = null,
    onPlayingFrom: (() -> Unit)? = null,
) {
    if (kopuzLook()) {
        KopuzNowPlaying(track, player, playhead, favorite, queue, cover, onClose, viewModel, actions, playingFrom, onPlayingFrom)
        return
    }
    val playing = player?.phase == Phase.PHASE_PLAYING
    val shuffle = player?.queue?.shuffle == true
    val loop = player?.queue?.loop ?: LoopMode.LOOP_MODE_NONE
    var showQueue by remember { mutableStateOf(false) }
    var showLyrics by remember { mutableStateOf(false) }
    val view by viewModel.config.collectAsStateWithLifecycle()
    val haptics = rememberHaptics()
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
                FilledTonalIconButton(onClick = onClose, shapes = IconButtonDefaults.shapes()) {
                    Icon(Icons.Rounded.KeyboardArrowDown, t("close"))
                }
                Column(
                    Modifier.weight(1f).padding(horizontal = 8.dp)
                        .then(if (onPlayingFrom != null) Modifier.clickable(onClick = onPlayingFrom) else Modifier),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        t(if (playingFrom != null) "playing_from" else "now_playing"), style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
                    )
                    if (playingFrom != null) {
                        Text(
                            playingFrom, style = MaterialTheme.typography.labelLarge, maxLines = 1,
                            overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
                        )
                    }
                }
                NowPlayingMenu(viewModel, track, player, actions)
            }
            if (showLyrics) {
                LyricsView(track.key, playhead, viewModel::lyrics, viewModel::seek, Modifier.fillMaxWidth().weight(1f))
            } else {
                Spacer(Modifier.weight(1f))
                Cover(
                    Art.Track(track.key),
                    hq = true,
                    cover = cover,
                    shape = MaterialTheme.shapes.extraLargeIncreased,
                    modifier = Modifier.fillMaxWidth().aspectRatio(1f)
                        .trackSwipe(onNext = viewModel::next, onPrevious = viewModel::previous, onDown = onClose),
                )
            }
            Spacer(Modifier.height(32.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(track.title, style = MaterialTheme.typography.headlineMediumEmphasized, maxLines = 2, overflow = TextOverflow.Ellipsis)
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
                    onCheckedChange = { haptics.toggle(it); viewModel.toggleFavorite(track.key) },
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
                IconToggleButton(checked = shuffle, onCheckedChange = { haptics.toggle(it); viewModel.toggleShuffle() }, shapes = IconButtonDefaults.toggleableShapes()) {
                    Icon(Icons.Rounded.Shuffle, t("shuffle"))
                }
                val previousPress = remember { MutableInteractionSource() }
                val playPress = remember { MutableInteractionSource() }
                val nextPress = remember { MutableInteractionSource() }
                ButtonGroup(
                    overflowIndicator = {},
                    modifier = Modifier.weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    customItem(
                        buttonGroupContent = {
                            FilledTonalIconButton(
                                onClick = { haptics.tick(); viewModel.previous() },
                                shapes = IconButtonDefaults.shapes(),
                                interactionSource = previousPress,
                                modifier = Modifier.animateWidth(previousPress).size(IconButtonDefaults.mediumContainerSize()),
                            ) { Icon(Icons.Rounded.SkipPrevious, t("previous_track")) }
                        },
                        menuContent = {},
                    )
                    customItem(
                        buttonGroupContent = { PlayPauseButton(playing, viewModel::toggle, large = true, interaction = playPress, modifier = Modifier.animateWidth(playPress)) },
                        menuContent = {},
                    )
                    customItem(
                        buttonGroupContent = {
                            FilledTonalIconButton(
                                onClick = { haptics.tick(); viewModel.next() },
                                shapes = IconButtonDefaults.shapes(),
                                interactionSource = nextPress,
                                modifier = Modifier.animateWidth(nextPress).size(IconButtonDefaults.mediumContainerSize()),
                            ) { Icon(Icons.Rounded.SkipNext, t("next_track")) }
                        },
                        menuContent = {},
                    )
                }
                IconToggleButton(checked = loop != LoopMode.LOOP_MODE_NONE, onCheckedChange = { haptics.tick(); viewModel.cycleLoop() }, shapes = IconButtonDefaults.toggleableShapes()) {
                    Icon(
                        if (loop == LoopMode.LOOP_MODE_TRACK) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        t("repeat_queue"),
                    )
                }
            }
            Spacer(Modifier.height(20.dp))
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 24.dp),
                horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
            ) {
                FilledTonalToggleButton(
                    checked = showLyrics,
                    onCheckedChange = { haptics.toggle(it); showLyrics = it },
                    shapes = ButtonGroupDefaults.connectedLeadingButtonShapes(),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Rounded.Lyrics, null, Modifier.size(ToggleButtonDefaults.IconSize))
                    Spacer(Modifier.size(ToggleButtonDefaults.IconSpacing))
                    Text(t("lyrics"), maxLines = 1)
                }
                FilledTonalToggleButton(
                    checked = showQueue,
                    onCheckedChange = { haptics.tick(); showQueue = it },
                    shapes = ButtonGroupDefaults.connectedTrailingButtonShapes(),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.AutoMirrored.Rounded.QueueMusic, null, Modifier.size(ToggleButtonDefaults.IconSize))
                    Spacer(Modifier.size(ToggleButtonDefaults.IconSpacing))
                    Text(t("up_next"), maxLines = 1)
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

/** The playing cover behind Now Playing, blurred and darkened by the cover-art background settings, fading into the surface. */
@Composable
internal fun Backdrop(track: TrackInfo, cover: CoverLoader, view: ConfigView?) {
    val config = view?.config
    val blur = config?.coverArtBlur?.takeIf { it > 0 } ?: DEFAULT_BLUR
    val darkening = config?.coverArtDarkening?.coerceAtMost(95) ?: DEFAULT_DARKENING
    val canvas = MaterialTheme.colorScheme.surface
    Box(Modifier.fillMaxSize()) {
        Cover(
            Art.Track(track.key), hq = false, cover = cover,
            shape = RectangleShape,
            modifier = Modifier.fillMaxSize().blur(blur.dp, BlurredEdgeTreatment.Rectangle),
        )
        Box(Modifier.fillMaxSize().background(canvas.copy(alpha = darkening / 100f)))
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.6f to Color.Transparent, 1f to canvas)))
    }
}

private const val DEFAULT_BLUR = 80
private const val DEFAULT_DARKENING = 60

@Composable
internal fun QueueSheet(
    queue: List<QueueItem>,
    currentIndex: Int?,
    cover: CoverLoader,
    onJump: (Int) -> Unit,
    onRemove: (Int) -> Unit,
) {
    val list = rememberLazyListState()
    val haptics = rememberHaptics()
    val kopuz = kopuzLook()
    LaunchedEffect(currentIndex) { if (currentIndex != null) list.scrollToItem(currentIndex.coerceAtLeast(0)) }
    if (!kopuz) {
        Text(
            t("up_next"),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
        )
    }
    LazyColumn(state = list) {
        items(queue, key = { "${it.index}:${it.track.key}" }) { item ->
            val current = item.index == currentIndex
            val dismiss = rememberSwipeToDismissBoxState()
            LaunchedEffect(dismiss.currentValue) {
                if (dismiss.currentValue != SwipeToDismissBoxValue.Settled) {
                    haptics.confirm()
                    onRemove(item.index)
                }
            }
            SwipeToDismissBox(
                state = dismiss,
                enableDismissFromStartToEnd = !current,
                enableDismissFromEndToStart = !current,
                backgroundContent = {
                    Box(
                        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.errorContainer).padding(horizontal = 24.dp),
                        contentAlignment = if (dismiss.dismissDirection == SwipeToDismissBoxValue.StartToEnd) Alignment.CenterStart else Alignment.CenterEnd,
                    ) { Icon(Icons.Rounded.Close, t("remove"), tint = MaterialTheme.colorScheme.onErrorContainer) }
                },
            ) {
            ListItem(
                modifier = Modifier.clickable { haptics.tick(); onJump(item.index) },
                headlineContent = { Text(item.track.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                supportingContent = { Text(item.track.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                leadingContent = {
                    Cover(Art.Track(item.track.key), false, cover, if (kopuz) RoundedCornerShape(6.dp) else MaterialTheme.shapes.medium, Modifier.size(if (kopuz) 40.dp else 48.dp))
                },
                colors = if (kopuz) {
                    ListItemDefaults.colors(
                        containerColor = if (current) MaterialTheme.colorScheme.primary.copy(alpha = 0.12f) else MaterialTheme.colorScheme.background,
                        headlineColor = if (current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                        supportingColor = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else ListItemDefaults.colors(
                    containerColor = if (current) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surfaceContainerLow,
                    headlineColor = if (current) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurface,
                    supportingColor = if (current) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                    leadingIconColor = if (current) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                    trailingIconColor = if (current) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                ),
            )
            }
        }
    }
}

/**
 * The playhead as Material's slider: a handle with a gap either side, the played part drawn as a
 * wave while music plays, and the slider's own semantics so TalkBack and keys can scrub.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun SeekBar(track: TrackInfo, playing: Boolean, playhead: StateFlow<Playhead>, onSeek: (Long) -> Unit) {
    val position = rememberPosition(playhead)
    val seconds by rememberSeconds(position)
    val duration = track.durationMs.coerceAtLeast(1)
    var scrub by remember { mutableStateOf<Float?>(null) }
    val seekable = track.seekable && track.hasDurationMs()
    val haptics = rememberHaptics()
    val interaction = remember { MutableInteractionSource() }
    val amplitudeState = animateFloatAsState(
        if (playing && scrub == null) 1f else 0f,
        MaterialTheme.motionScheme.slowEffectsSpec(),
        label = "wave",
    )
    val amplitude by amplitudeState
    val waving by remember { derivedStateOf { amplitudeState.value > 0f } }
    val phase = remember { Animatable(0f) }
    LaunchedEffect(waving) {
        while (waving) {
            phase.animateTo(1f, tween(1600, easing = LinearEasing))
            phase.snapTo(0f)
        }
    }
    val wavePath = remember { Path() }
    val active = MaterialTheme.colorScheme.primary
    val inactive = MaterialTheme.colorScheme.secondaryContainer
    val slider = remember { SliderState() }
    LaunchedEffect(slider, duration) {
        snapshotFlow { scrub ?: (position.value.toFloat() / duration).coerceIn(0f, 1f) }.collect { slider.value = it }
    }
    Column(Modifier.fillMaxWidth()) {
        Slider(
            state = slider,
            onValueChange = { next: Float ->
                val previous = scrub
                if (previous == null) haptics.threshold() else if ((next * 20).toInt() != (previous * 20).toInt()) haptics.fineTick()
                scrub = next
            },
            onValueChangeFinished = {
                haptics.release()
                scrub?.let { onSeek((it * duration).toLong()) }
                scrub = null
            },
            enabled = seekable,
            interactionSource = interaction,
            thumb = { _: SliderState ->
                SliderDefaults.Thumb(
                    interactionSource = interaction,
                    enabled = seekable,
                    thumbSize = DpSize(4.dp, 44.dp),
                    colors = SliderDefaults.colors(thumbColor = active),
                )
            },
            track = { state: SliderState ->
                val fraction = state.value
                Canvas(Modifier.fillMaxWidth().height(16.dp)) {
                    val stroke = 4.dp.toPx()
                    val gap = 6.dp.toPx() + 2.dp.toPx()
                    val mid = size.height / 2
                    val split = fraction.coerceIn(0f, 1f) * size.width
                    val end = (split - gap).coerceAtLeast(0f)
                    if (end > 0f) {
                        val wave = amplitude * 3.dp.toPx()
                        val length = 28.dp.toPx()
                        val shift = phase.value
                        wavePath.reset()
                        wavePath.moveTo(0f, mid)
                        var x = 0f
                        while (x <= end) {
                            wavePath.lineTo(x, mid + wave * sin((x / length + shift) * 2f * PI.toFloat()))
                            x += 2f
                        }
                        wavePath.lineTo(end, mid + wave * sin((end / length + shift) * 2f * PI.toFloat()))
                        drawPath(wavePath, active, style = Stroke(stroke, cap = StrokeCap.Round))
                    }
                    val start = split + gap
                    if (start < size.width) {
                        drawLine(inactive, Offset(start, mid), Offset(size.width, mid), stroke, StrokeCap.Round)
                        drawCircle(active, stroke / 2, Offset(size.width - stroke / 2, mid))
                    }
                }
            },
            modifier = Modifier.fillMaxWidth(),
        )
        Row(Modifier.fillMaxWidth()) {
            val shown = scrub?.let { (it * duration).toLong() } ?: (seconds * 1000)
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
fun PlayPauseButton(
    playing: Boolean,
    onToggle: () -> Unit,
    large: Boolean,
    interaction: MutableInteractionSource? = null,
    modifier: Modifier = Modifier,
) {
    val shapes = if (large) {
        IconButtonDefaults.shapes(
            shape = if (playing) IconButtonDefaults.largeSquareShape else IconButtonDefaults.largeRoundShape,
            pressedShape = IconButtonDefaults.largePressedShape,
        )
    } else {
        IconButtonDefaults.shapes(
            shape = if (playing) IconButtonDefaults.mediumSquareShape else IconButtonDefaults.mediumRoundShape,
            pressedShape = IconButtonDefaults.mediumPressedShape,
        )
    }
    val size = if (large) IconButtonDefaults.largeContainerSize(IconButtonDefaults.IconButtonWidthOption.Wide) else IconButtonDefaults.mediumContainerSize()
    val iconSize = if (large) IconButtonDefaults.largeIconSize else IconButtonDefaults.mediumIconSize
    val haptics = rememberHaptics()
    FilledIconButton(onClick = { haptics.toggle(!playing); onToggle() }, shapes = shapes, interactionSource = interaction, modifier = modifier.size(size)) {
        Icon(
            if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            t(if (playing) "pause" else "play"),
            Modifier.size(iconSize),
        )
    }
}
