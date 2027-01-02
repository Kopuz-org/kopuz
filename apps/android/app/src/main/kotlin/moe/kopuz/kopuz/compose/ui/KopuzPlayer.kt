@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package moe.kopuz.kopuz.compose.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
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
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.LoopMode
import kopuz.v1.KopuzOuterClass.Phase
import kopuz.v1.KopuzOuterClass.SettingKey
import kopuz.v1.KopuzOuterClass.PlayerState
import kopuz.v1.KopuzOuterClass.QueueItem
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.Playhead
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.flow.StateFlow

/** The compact Kopuz player keeps its bare transport glyphs and smaller corner radius. */
@Composable
internal fun KopuzMiniPlayer(
    track: TrackInfo,
    playing: Boolean,
    cover: CoverLoader,
    onToggle: () -> Unit,
    onNext: () -> Unit,
    onOpen: () -> Unit,
    onPrevious: () -> Unit,
) {
    val haptics = rememberHaptics()
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .height(64.dp)
            .trackSwipe(onNext = onNext, onPrevious = onPrevious, onUp = onOpen)
            .clip(MaterialTheme.shapes.extraLarge)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .clickable(remember { MutableInteractionSource() }, indication = null, onClick = onOpen)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Cover(Art.Track(track.key), hq = false, cover = cover, shape = RoundedCornerShape(6.dp), modifier = Modifier.size(44.dp))
        TwoLines(track, Modifier.weight(1f))
        QuietButton(
            if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            t(if (playing) "pause" else "play"),
            onClick = { haptics.toggle(!playing); onToggle() },
            glyph = 22.dp,
            ink = MaterialTheme.colorScheme.onSurface,
        )
        QuietButton(Icons.Rounded.SkipNext, t("next_track"), onClick = { haptics.tick(); onNext() }, glyph = 22.dp)
    }
}

@Composable
private fun TwoLines(track: TrackInfo, modifier: Modifier = Modifier, artistModifier: Modifier = Modifier) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(track.title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(track.artist, modifier = artistModifier, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

internal enum class Pane { Queue, Lyrics }

/**
 * The desktop's phone sheet: the cover over a centred title, a thin seek bar between its clocks,
 * bare transport glyphs, and the queue and lyrics taking the cover's place when opened.
 */
@Composable
internal fun KopuzNowPlaying(
    track: TrackInfo,
    player: PlayerState?,
    playhead: StateFlow<Playhead>,
    favorite: Boolean,
    queue: List<QueueItem>,
    cover: CoverLoader,
    onClose: () -> Unit,
    viewModel: KopuzViewModel,
    actions: TrackActions?,
    playingFrom: String?,
    onPlayingFrom: (() -> Unit)?,
) {
    val playing = player?.phase == Phase.PHASE_PLAYING
    val shuffle = player?.queue?.shuffle == true
    val loop = player?.queue?.loop ?: LoopMode.LOOP_MODE_NONE
    var pane by remember { mutableStateOf<Pane?>(null) }
    BackHandler(enabled = pane != null) { pane = null }
    val view by viewModel.config.collectAsStateWithLifecycle()
    val haptics = rememberHaptics()
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        if (coverCast(view)) Backdrop(track, cover, view)
        Column(
            Modifier
                .fillMaxSize()
                .windowInsetsPadding(WindowInsets.systemBars)
                .padding(horizontal = 20.dp)
                .padding(bottom = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                QuietButton(Icons.Rounded.KeyboardArrowDown, t("close"), onClick = onClose, tone = Tone.Scrim)
                PlayerHeading(track, viewModel, playingFrom, onPlayingFrom) { pane = null }
                NowPlayingMenu(viewModel, track, player, actions, onClose)
            }
            val artistModifier = Modifier.playerArtist(track, actions, onClose)
            when (pane) {
                null -> if (track.isVideo) MusicVideo(track, player, viewModel, Modifier.weight(1f).fillMaxWidth())
                else Stage(
                    track, cover, favorite, viewModel, Modifier.weight(1f).fillMaxWidth(), onClose,
                    artistModifier = artistModifier,
                )
                else -> Column(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Cover(Art.Track(track.key), hq = false, cover = cover, shape = RoundedCornerShape(6.dp), modifier = Modifier.size(56.dp))
                        TwoLines(track, Modifier.weight(1f), artistModifier)
                    }
                    Box(Modifier.weight(1f).fillMaxWidth()) {
                        when (pane) {
                            Pane.Lyrics -> LyricsView(track, player, viewModel, Modifier.fillMaxSize())
                            else -> Column {
                                QueueSheet(
                                    queue = queue,
                                    currentIndex = player?.queue?.takeIf { it.hasIndex() }?.index,
                                    cover = cover,
                                    onJump = viewModel::jump,
                                    onRemove = viewModel::removeFromQueue,
                                    onMove = viewModel::moveQueue,
                                    onSave = actions?.saveSelection,
                                    autoplay = view?.config?.autoplayRadio == true,
                                    autoplayLocked = view?.locksList?.any { it.key == SettingKey.SETTING_KEY_AUTOPLAY_RADIO } == true,
                                    onToggleAutoplay = { on -> viewModel.editConfig(ConfigEdit.newBuilder().setAutoplayRadio(on).build()) },
                                )
                            }
                        }
                    }
                }
            }
            AudioVisualizer(viewModel, playing, Modifier.fillMaxWidth().height(40.dp))
            ThinSeek(track, playhead, viewModel::seek)
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
            ) {
                QuietButton(Icons.Rounded.Shuffle, t("shuffle"), onClick = { haptics.toggle(!shuffle); viewModel.toggleShuffle() }, glyph = 20.dp, lit = shuffle, toggleable = true)
                QuietButton(Icons.Rounded.SkipPrevious, t("previous_track"), onClick = { haptics.tick(); viewModel.previous() }, size = 56.dp, glyph = 28.dp)
                QuietButton(
                    if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    t(if (playing) "pause" else "play"),
                    onClick = { haptics.toggle(!playing); viewModel.toggle() },
                    size = 72.dp, glyph = 40.dp,
                    ink = MaterialTheme.colorScheme.onSurface,
                )
                QuietButton(Icons.Rounded.SkipNext, t("next_track"), onClick = { haptics.tick(); viewModel.next() }, size = 56.dp, glyph = 28.dp)
                QuietButton(
                    if (loop == LoopMode.LOOP_MODE_TRACK) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                    t(
                        when (loop) {
                            LoopMode.LOOP_MODE_TRACK -> "repeat_track"
                            LoopMode.LOOP_MODE_QUEUE -> "repeat_queue"
                            else -> "repeat_off"
                        },
                    ),
                    onClick = { haptics.tick(); viewModel.cycleLoop() },
                    glyph = 20.dp,
                    lit = loop != LoopMode.LOOP_MODE_NONE,
                    dot = loop == LoopMode.LOOP_MODE_QUEUE,
                    toggleable = true,
                )
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceAround) {
                QuietButton(Icons.AutoMirrored.Rounded.QueueMusic, t("up_next"), onClick = {
                    haptics.tick()
                    pane = if (pane == Pane.Queue) null else Pane.Queue
                }, glyph = 20.dp, lit = pane == Pane.Queue, toggleable = true)
                // Video, queue and lyrics replace the artwork and its action row.
                if (track.isVideo || pane != null) SleepTimerButton(viewModel)
                QuietButton(Icons.Rounded.Lyrics, t("lyrics"), onClick = {
                    haptics.tick()
                    pane = if (pane == Pane.Lyrics) null else Pane.Lyrics
                }, glyph = 20.dp, lit = pane == Pane.Lyrics, toggleable = true)
            }
        }
    }
}

/** The cover as large as the room allows, the title centred under it and the track actions. */
@Composable
private fun Stage(
    track: TrackInfo,
    cover: CoverLoader,
    favorite: Boolean,
    viewModel: KopuzViewModel,
    modifier: Modifier,
    onClose: () -> Unit,
    artistModifier: Modifier,
) {
    val haptics = rememberHaptics()
    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        val side = min(maxWidth, maxHeight - 132.dp).coerceAtLeast(120.dp)
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Cover(
                Art.Track(track.key),
                hq = true,
                cover = cover,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier
                    .size(side)
                    .shadow(16.dp, RoundedCornerShape(12.dp))
                    .trackSwipe(onNext = viewModel::next, onPrevious = viewModel::previous, onDown = onClose),
            )
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    track.title, fontSize = 26.sp, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
                )
                Text(
                    track.artist, modifier = artistModifier, fontSize = 17.sp, color = wash(0.7f),
                    maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuietButton(
                        if (favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        t(if (favorite) "remove_from_favorites" else "add_to_favorites"),
                        onClick = { haptics.toggle(!favorite); viewModel.toggleFavorite(track.key) },
                        glyph = 20.dp,
                        tone = Tone.Soft,
                        lit = favorite,
                        dot = false,
                        toggleable = true,
                    )
                    SleepTimerButton(viewModel)
                }
            }
        }
    }
}

/** The desktop's seek bar: a hair of track between the two clocks, the played part in the text color, a knob only while dragged. */
@Composable
private fun ThinSeek(track: TrackInfo, playhead: StateFlow<Playhead>, onSeek: (Long) -> Unit) {
    val position = rememberPosition(playhead)
    val seconds by rememberSeconds(position)
    val duration = track.durationMs.coerceAtLeast(1)
    var scrub by remember(track.key) { mutableStateOf<Float?>(null) }
    val seekable = track.seekable && track.hasDurationMs()
    val haptics = rememberHaptics()
    val interaction = remember { MutableInteractionSource() }
    val dragged by interaction.collectIsDraggedAsState()
    val pressed by interaction.collectIsPressedAsState()
    val fill = MaterialTheme.colorScheme.onSurface
    val rest = wash(Wash.ACTIVE)
    val slider = remember { SliderState() }
    LaunchedEffect(slider, duration, track.key) {
        snapshotFlow { scrub ?: (position.value.toFloat() / duration).coerceIn(0f, 1f) }.collect { slider.value = it }
    }
    val clock = TextStyle(fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, fontFeatureSettings = "tnum")
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(formatTime(scrub?.let { (it * duration).toLong() } ?: (seconds * 1000)), style = clock)
        Slider(
            state = slider,
            onValueChange = { next: Float ->
                if (scrub == null) haptics.threshold()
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
                val knob = if (dragged || pressed) 14.dp else 0.dp
                Box(Modifier.size(14.dp), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(knob).clip(CircleShape).background(fill))
                }
            },
            track = { state: SliderState ->
                Canvas(Modifier.fillMaxWidth().height(4.dp)) {
                    val radius = CornerRadius(size.height / 2)
                    drawRoundRect(rest, cornerRadius = radius)
                    drawRoundRect(fill, size = Size(size.width * state.value.coerceIn(0f, 1f), size.height), cornerRadius = radius)
                }
            },
            modifier = Modifier.weight(1f).height(24.dp),
        )
        Text(if (track.hasDurationMs()) formatTime(track.durationMs) else "", style = clock)
    }
}
