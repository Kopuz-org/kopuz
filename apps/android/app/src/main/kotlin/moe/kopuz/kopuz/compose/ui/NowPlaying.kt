@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.AllInclusive
import androidx.compose.material.icons.rounded.Checklist
import androidx.compose.material.icons.rounded.DragHandle
import androidx.compose.material.icons.rounded.SelectAll
import androidx.compose.material.icons.rounded.Deselect
import androidx.compose.material3.Checkbox
import sh.calvin.reorderable.ReorderableItem
import sh.calvin.reorderable.rememberReorderableLazyListState
import androidx.compose.material3.FilledTonalToggleButton
import androidx.compose.material3.ToggleButtonDefaults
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
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.draw.clip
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
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.produceState
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.material.icons.rounded.MyLocation
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.first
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
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.ConfigView
import kopuz.v1.KopuzOuterClass.SettingKey
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.background
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.LocalConfiguration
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
    favorite: Boolean,
    onFavorite: () -> Unit,
    onPrevious: () -> Unit = {},
) {
    if (kopuzLook()) {
        KopuzMiniPlayer(track, playing, cover, onToggle, onNext, onOpen, onPrevious)
        return
    }
    val haptics = rememberHaptics()
    val colors = MaterialTheme.colorScheme
    Surface(
        onClick = onOpen,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)
            .trackSwipe(onNext = onNext, onPrevious = onPrevious, onUp = onOpen),
        shape = CircleShape,
        color = colors.primaryContainer,
        contentColor = colors.onPrimaryContainer,
    ) {
        Row(
            Modifier.padding(start = 8.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(56.dp), contentAlignment = Alignment.Center) {
                androidx.compose.animation.Crossfade(track.key, animationSpec = if (LocalReduceMotion.current) androidx.compose.animation.core.snap() else tween(260), label = "mini art") {
                    Cover(Art.Track(it), false, cover, CircleShape, Modifier.size(46.dp))
                }
                if (track.durationMs > 0) MiniProgress(playhead, track.durationMs)
            }
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(track.title, style = MaterialTheme.typography.titleMediumEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    track.artist, style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
            if (LocalConfiguration.current.screenWidthDp >= 380) {
                IconToggleButton(
                    checked = favorite, onCheckedChange = { haptics.toggle(it); onFavorite() },
                    shapes = IconButtonDefaults.toggleableShapes(),
                    colors = IconButtonDefaults.iconToggleButtonColors(
                        contentColor = colors.onPrimaryContainer, checkedContentColor = colors.onPrimaryContainer,
                    ),
                ) {
                    Icon(
                        if (favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        t(if (favorite) "remove_from_favorites" else "add_to_favorites"),
                    )
                }
            }
            PlayPauseButton(playing, onToggle, large = false)
            IconButton(shapes = IconButtonDefaults.shapes(), onClick = { haptics.tick(); onNext() }) {
                Icon(Icons.Rounded.SkipNext, t("next_track"))
            }
        }
    }
}

/** A small ring advances by less than a pixel per tick on a typical track. */
@Composable
private fun MiniProgress(playhead: StateFlow<Playhead>, duration: Long) {
    val progress by produceState(0f, playhead, duration) {
        playhead.collectLatest { head ->
            do {
                value = (head.now().toFloat() / duration).coerceIn(0f, 1f)
                if (!head.playing) break
                delay(250)
            } while (true)
        }
    }
    CircularProgressIndicator(
        progress = { progress }, modifier = Modifier.fillMaxSize(), strokeWidth = 3.dp,
        color = MaterialTheme.colorScheme.onPrimaryContainer,
        trackColor = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.18f),
    )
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
    val pip = (androidx.activity.compose.LocalActivity.current as? moe.kopuz.kopuz.compose.MainActivity)?.inPicture == true
    if (pip) {
        if (track.isVideo) MusicVideo(track, player, viewModel, Modifier.fillMaxSize())
        else Cover(Art.Track(track.key), true, cover, RectangleShape, Modifier.fillMaxSize())
        return
    }
    if (kopuzLook()) {
        KopuzNowPlaying(track, player, playhead, favorite, queue, cover, onClose, viewModel, actions, playingFrom, onPlayingFrom)
        return
    }
    var pane by rememberSaveable { mutableStateOf<Pane?>(null) }
    BackHandler(enabled = pane != null) { pane = null }
    val view by viewModel.config.collectAsStateWithLifecycle()
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
        if (coverCast(view)) Backdrop(track, cover, view)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(Modifier.fillMaxWidth().heightIn(min = 64.dp), verticalAlignment = Alignment.CenterVertically) {
                FilledTonalIconButton(onClick = onClose, shapes = IconButtonDefaults.shapes()) {
                    Icon(Icons.Rounded.KeyboardArrowDown, t("close"))
                }
                PlayerHeading(track, viewModel, playingFrom, onPlayingFrom) { pane = null }
                NowPlayingMenu(viewModel, track, player, actions, onClose)
            }
            BoxWithConstraints(Modifier.fillMaxWidth().weight(1f).padding(bottom = 12.dp)) {
                val split = maxWidth >= 560.dp && (maxWidth > maxHeight || maxWidth >= 840.dp)
                val short = maxHeight < 560.dp
                val controlHeight = maxHeight * 0.75f
                val media: @Composable (Modifier) -> Unit = { modifier ->
                    Box(modifier, contentAlignment = Alignment.Center) {
                        when (pane) {
                            Pane.Queue -> QueueSheet(
                                queue, player?.queue?.takeIf { it.hasIndex() }?.index, cover,
                                onJump = viewModel::jump, onRemove = viewModel::removeFromQueue,
                                onMove = viewModel::moveQueue, onSave = actions?.saveSelection,
                                autoplay = view?.config?.autoplayRadio == true,
                                autoplayLocked = view?.locksList?.any { it.key == SettingKey.SETTING_KEY_AUTOPLAY_RADIO } == true,
                                onToggleAutoplay = { on -> viewModel.editConfig(ConfigEdit.newBuilder().setAutoplayRadio(on).build()) },
                            )
                            Pane.Lyrics -> LyricsView(track, player, viewModel, Modifier.fillMaxSize())
                            null -> if (track.isVideo) MusicVideo(track, player, viewModel, Modifier.fillMaxSize())
                            else PlayerArtwork(
                                track, player?.phase == Phase.PHASE_PLAYING, viewModel, cover,
                                Modifier.aspectRatio(1f)
                                    .trackSwipe(onNext = viewModel::next, onPrevious = viewModel::previous, onDown = onClose),
                            )
                        }
                    }
                }
                val controls: @Composable (Modifier) -> Unit = { modifier ->
                    PlayerControls(
                        track, player, playhead, favorite, viewModel, short, pane,
                        onPaneChange = { pane = it },
                        artistModifier = Modifier.playerArtist(track, actions, onClose),
                        modifier = modifier,
                    )
                }
                if (split) {
                    Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                        media(Modifier.weight(1f).fillMaxHeight())
                        controls(Modifier.weight(1.2f).fillMaxHeight())
                    }
                } else {
                    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
                        media(Modifier.fillMaxWidth().weight(1f))
                        Spacer(Modifier.height(if (short) 8.dp else 20.dp))
                        controls(Modifier.fillMaxWidth().heightIn(max = controlHeight))
                    }
                }
            }
        }
    }
}

internal fun Modifier.playerArtist(track: TrackInfo, actions: TrackActions?, onClose: () -> Unit): Modifier {
    val openArtist = actions?.openArtist ?: return this
    val artists = creditedArtists(track)
    if (track.artist.isBlank() || artists.isEmpty()) return this
    return clickable(onClickLabel = t("go_to_artist")) {
        if (artists.size == 1) onClose()
        openArtist(track)
    }
}

@Composable
private fun PlayerControls(
    track: TrackInfo,
    player: PlayerState?,
    playhead: StateFlow<Playhead>,
    favorite: Boolean,
    viewModel: KopuzViewModel,
    short: Boolean,
    pane: Pane?,
    onPaneChange: (Pane?) -> Unit,
    artistModifier: Modifier,
    modifier: Modifier,
) {
    val haptics = rememberHaptics()
    val playing = player?.phase == Phase.PHASE_PLAYING
    val shuffle = player?.queue?.shuffle == true
    val loop = player?.queue?.loop ?: LoopMode.LOOP_MODE_NONE
    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        // Never let ButtonGroup overflow hide a transport action on small phones.
        val compact = short || maxWidth < 360.dp
        Column(Modifier.widthIn(max = 480.dp).verticalScroll(rememberScrollState())) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(track.title, style = if (short) MaterialTheme.typography.titleLargeEmphasized else MaterialTheme.typography.headlineMediumEmphasized, maxLines = if (short) 1 else 2, overflow = TextOverflow.Ellipsis)
                    Text(
                        track.artist,
                        modifier = artistModifier,
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                SleepTimerButton(viewModel)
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
            Spacer(Modifier.height(if (short) 4.dp else 16.dp))
            AudioVisualizer(viewModel, playing, Modifier.fillMaxWidth().height(if (short) 36.dp else 48.dp))
            SeekBar(track, playing, playhead, viewModel::seek)
            Spacer(Modifier.height(if (short) 4.dp else 12.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconToggleButton(checked = shuffle, onCheckedChange = { haptics.toggle(it); viewModel.toggleShuffle() }, shapes = IconButtonDefaults.toggleableShapes()) {
                    Icon(Icons.Rounded.Shuffle, t("shuffle"))
                }
                if (compact) {
                    FilledTonalIconButton(onClick = { haptics.tick(); viewModel.previous() }, shapes = IconButtonDefaults.shapes()) {
                        Icon(Icons.Rounded.SkipPrevious, t("previous_track"))
                    }
                    PlayPauseButton(playing, viewModel::toggle, large = false)
                    FilledTonalIconButton(onClick = { haptics.tick(); viewModel.next() }, shapes = IconButtonDefaults.shapes()) {
                        Icon(Icons.Rounded.SkipNext, t("next_track"))
                    }
                } else {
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
                }
                IconToggleButton(checked = loop == LoopMode.LOOP_MODE_TRACK || loop == LoopMode.LOOP_MODE_QUEUE, onCheckedChange = { haptics.tick(); viewModel.cycleLoop() }, shapes = IconButtonDefaults.toggleableShapes()) {
                    Icon(
                        if (loop == LoopMode.LOOP_MODE_TRACK) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        t(when (loop) {
                            LoopMode.LOOP_MODE_TRACK -> "repeat_track"
                            LoopMode.LOOP_MODE_QUEUE -> "repeat_queue"
                            else -> "repeat_off"
                        }),
                    )
                }
            }
            Spacer(Modifier.height(if (short) 8.dp else 16.dp))
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
            ) {
                FilledTonalToggleButton(
                    checked = pane == Pane.Lyrics,
                    onCheckedChange = { haptics.toggle(it); onPaneChange(if (it) Pane.Lyrics else null) },
                    shapes = ButtonGroupDefaults.connectedLeadingButtonShapes(),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Rounded.Lyrics, null, Modifier.size(ToggleButtonDefaults.IconSize))
                    Spacer(Modifier.size(ToggleButtonDefaults.IconSpacing))
                    Text(t("lyrics"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                FilledTonalToggleButton(
                    checked = pane == Pane.Queue,
                    onCheckedChange = { haptics.tick(); onPaneChange(if (it) Pane.Queue else null) },
                    shapes = ButtonGroupDefaults.connectedTrailingButtonShapes(),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.AutoMirrored.Rounded.QueueMusic, null, Modifier.size(ToggleButtonDefaults.IconSize))
                    Spacer(Modifier.size(ToggleButtonDefaults.IconSpacing))
                    Text(t("shortcuts_queue"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** The playing cover behind Now Playing, blurred and darkened by the cover-art background settings, fading into the surface. */
@Composable
internal fun Backdrop(track: TrackInfo, cover: CoverLoader, view: ConfigView?) {
    val config = view?.config
    val blur = config?.coverArtBlur?.coerceIn(0, 100) ?: DEFAULT_BLUR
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

internal fun List<QueueItem>.moved(from: Int, to: Int): List<QueueItem> =
    toMutableList().apply { add(to, removeAt(from)) }

internal fun List<QueueItem>.selectedTracks(positions: Set<Int>): List<TrackInfo> =
    filter { it.index in positions }.map { it.track }

@Composable
internal fun QueueSheet(
    queue: List<QueueItem>,
    currentIndex: Int?,
    cover: CoverLoader,
    onJump: (Int) -> Unit,
    onRemove: (Int) -> Unit,
    onMove: (Int, Int) -> Unit,
    onSave: ((List<TrackInfo>) -> Unit)?,
    autoplay: Boolean = false,
    autoplayLocked: Boolean = false,
    onToggleAutoplay: ((Boolean) -> Unit)? = null,
) {
    val haptics = rememberHaptics()
    val kopuz = kopuzLook()
    val removeLabel = t("remove_from_queue")
    val currentPosition = remember(queue, currentIndex) { queue.indexOfFirst { it.index == currentIndex } }
    val list = rememberLazyListState(initialFirstVisibleItemIndex = currentPosition.coerceAtLeast(0))
    val scope = rememberCoroutineScope()
    // Queue indexes are occurrence IDs for this snapshot, including repeated tracks.
    var selected by remember(queue) { mutableStateOf<Set<Int>?>(null) }
    var order by remember(queue) { mutableStateOf(queue) }
    val reorder = rememberReorderableLazyListState(list) { from, to ->
        if (from.index in order.indices && to.index in order.indices) {
            order = order.moved(from.index, to.index)
            haptics.tick()
        }
    }
    BackHandler(enabled = selected != null) { selected = null }
    suspend fun centerCurrent() {
        val height = snapshotFlow { list.layoutInfo.viewportSize.height }.first { it > 0 }
        list.scrollToItem(currentPosition, -height / 3)
    }
    // Position once on entry, including when the queue arrives after the player state.
    LaunchedEffect(currentPosition >= 0) {
        if (currentPosition >= 0) centerCurrent()
    }
    Column(Modifier.fillMaxSize()) {
        val selection = selected
        if (selection != null && onSave != null) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { selected = null }) { Icon(Icons.Rounded.Close, t("cancel")) }
                Text(t("library_selected", "count" to selection.size), Modifier.weight(1f), maxLines = 1)
                val all = selection.size == queue.size
                IconButton(onClick = { selected = if (all) emptySet() else queue.map { it.index }.toSet() }) {
                    Icon(if (all) Icons.Rounded.Deselect else Icons.Rounded.SelectAll,
                        t(if (all) "deselect_all_tracks" else "select_all_tracks"))
                }
                FilledTonalIconButton(
                    enabled = selection.isNotEmpty(),
                    onClick = {
                        onSave(queue.selectedTracks(selection))
                        selected = null
                    },
                ) { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, t("add_to_playlist")) }
            }
        } else if (currentPosition >= 0) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                val upcoming = queue.lastIndex - currentPosition
                TextButton(
                    enabled = currentPosition > 0,
                    onClick = { scope.launch { list.scrollToItem(currentPosition, -list.layoutInfo.viewportSize.height) } },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(t("queue_history") + " · " + currentPosition, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                FilledTonalIconButton(onClick = { scope.launch { centerCurrent() } }, shapes = IconButtonDefaults.shapes()) {
                    Icon(Icons.Rounded.MyLocation, t("jump_to_current_song"))
                }
                TextButton(
                    enabled = upcoming > 0,
                    onClick = { scope.launch { list.scrollToItem(currentPosition + 1) } },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(t("queue_next_up") + " · " + upcoming, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (onToggleAutoplay != null) {
                    IconToggleButton(
                        checked = autoplay,
                        enabled = !autoplayLocked,
                        onCheckedChange = {
                            haptics.toggle(it)
                            onToggleAutoplay(it)
                        },
                        shapes = IconButtonDefaults.toggleableShapes(),
                    ) {
                        Icon(Icons.Rounded.AllInclusive, t("autoplay"))
                    }
                }
                if (onSave != null) {
                    IconButton(onClick = { selected = queue.map { it.index }.toSet() }) {
                        Icon(Icons.Rounded.Checklist, t("save_queue_as_playlist"))
                    }
                }
            }
        }
        LazyColumn(
            state = list,
            contentPadding = PaddingValues(vertical = if (kopuz) 0.dp else 4.dp),
            verticalArrangement = Arrangement.spacedBy(if (kopuz) 0.dp else ListItemDefaults.SegmentedGap),
        ) {
            itemsIndexed(order, key = { _, item -> "${item.index}:${item.track.key}" }) { index, item ->
                ReorderableItem(reorder, key = "${item.index}:${item.track.key}") {
                    val current = item.index == currentIndex
                    val shapes = ListItemDefaults.segmentedShapes(index, queue.size)
                    val remove = {
                        haptics.confirm()
                        onRemove(item.index)
                    }
                    val dismiss = rememberSwipeToDismissBoxState()
                    LaunchedEffect(dismiss.currentValue) {
                        if (dismiss.currentValue != SwipeToDismissBoxValue.Settled) {
                            if (!current) remove()
                            dismiss.reset()
                        }
                    }
                    SwipeToDismissBox(
                        state = dismiss,
                        modifier = if (selection != null) Modifier else Modifier.semantics {
                            customActions = buildList {
                                if (!current) add(CustomAccessibilityAction(removeLabel) { remove(); true })
                                if (index > 0) add(CustomAccessibilityAction(t("move_up")) { onMove(item.index, queue[index - 1].index); true })
                                if (index < queue.lastIndex) add(CustomAccessibilityAction(t("move_down")) { onMove(item.index, queue[index + 1].index); true })
                            }
                        },
                        enableDismissFromStartToEnd = !current && selection == null,
                        enableDismissFromEndToStart = !current && selection == null,
                        backgroundContent = {
                            if (dismiss.dismissDirection != SwipeToDismissBoxValue.Settled) Box(
                                Modifier.fillMaxSize().clip(if (kopuz) RectangleShape else shapes.shape)
                                    .background(MaterialTheme.colorScheme.errorContainer).padding(horizontal = 24.dp),
                                contentAlignment = if (dismiss.dismissDirection == SwipeToDismissBoxValue.StartToEnd) Alignment.CenterStart else Alignment.CenterEnd,
                            ) { Icon(Icons.Rounded.Close, t("remove"), tint = MaterialTheme.colorScheme.onErrorContainer) }
                        },
                    ) {
                        GroupItem(
                            shapes = shapes,
                            selected = selection?.contains(item.index) ?: current,
                            onClick = {
                                haptics.tick()
                                if (selection == null) onJump(item.index)
                                else selected = if (item.index in selection) selection - item.index else selection + item.index
                            },
                            trailingContent = {
                                if (selection != null) {
                                    Checkbox(checked = item.index in selection, onCheckedChange = null)
                                } else if (queue.size > 1) {
                                    Box(
                                        Modifier.size(48.dp).draggableHandle(
                                            onDragStarted = { haptics.longPress() },
                                            onDragStopped = {
                                                val destination = order.indexOfFirst { it.index == item.index }
                                                if (destination >= 0 && queue[destination].index != item.index) {
                                                    onMove(item.index, queue[destination].index)
                                                }
                                                order = queue
                                            },
                                        ), contentAlignment = Alignment.Center,
                                    ) { Icon(Icons.Rounded.DragHandle, t("palette_hint_move")) }
                                }
                            },
                            colors = ListItemDefaults.segmentedColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
                            leadingContent = rowImage {
                                Cover(
                                    Art.Track(item.track.key), false, cover,
                                    if (kopuz) RoundedCornerShape(6.dp) else MaterialTheme.shapes.medium,
                                    Modifier.size(if (kopuz) 40.dp else 48.dp),
                                )
                            },
                            supportingContent = { Text(item.track.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        ) { Text(item.track.title, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    }
                }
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
    var scrub by remember(track.key) { mutableStateOf<Float?>(null) }
    val seekable = track.seekable && track.hasDurationMs()
    val haptics = rememberHaptics()
    val interaction = remember { MutableInteractionSource() }
    val reduceMotion = LocalReduceMotion.current
    val amplitudeState = animateFloatAsState(
        if (playing && !reduceMotion && scrub == null) 1f else 0f,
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
    LaunchedEffect(slider, duration, track.key) {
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
                Canvas(Modifier.fillMaxWidth().height(16.dp)) {
                    val fraction = state.value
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
