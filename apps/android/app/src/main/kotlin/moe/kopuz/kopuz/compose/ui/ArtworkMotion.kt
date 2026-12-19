package moe.kopuz.kopuz.compose.ui

import android.content.Intent
import android.net.Uri
import android.view.TextureView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.edit
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import kopuz.v1.KopuzOuterClass as K
import kotlinx.coroutines.awaitCancellation
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel

private val K.TrackInfo.artKey get() = if (albumId.isBlank()) "track:$key" else "album:$albumId"

@Composable
internal fun ArtworkMenu(track: K.TrackInfo, model: KopuzViewModel, close: () -> Unit) {
    val context = LocalContext.current
    val enabled by model.motionArtwork.enabled.collectAsStateWithLifecycle()
    if (!enabled || LocalReduceMotion.current || kopuzLook() || track.isVideo) return
    val prefs = context.getSharedPreferences("canvas", 0)
    val clipRevision = model.clipRevision.intValue
    val existing = remember(track.artKey, clipRevision) { prefs.getString(track.artKey, null) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && uri.scheme == "content") {
            try {
                context.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                prefs.edit { putString(track.artKey, uri.toString()) }
                model.clipRevision.intValue++
            } catch (_: SecurityException) {
                model.notify(t("video_unavailable"))
            }
        }
        close()
    }
    DropdownMenuItem(
        text = { Text(t(if (existing == null) "canvas_add" else "canvas_remove")) },
        leadingIcon = { Icon(Icons.Rounded.Movie, null) },
        onClick = {
            if (existing == null) picker.launch(arrayOf("video/*"))
            else {
                prefs.edit { remove(track.artKey) }
                if (existing !in prefs.all.values) {
                    runCatching { context.contentResolver.releasePersistableUriPermission(existing.toUri(), Intent.FLAG_GRANT_READ_URI_PERMISSION) }
                }
                model.clipRevision.intValue++
                close()
            }
        },
    )
}

@Composable
internal fun PlayerArtwork(track: K.TrackInfo, playing: Boolean, model: KopuzViewModel, cover: CoverLoader, modifier: Modifier) {
    val context = LocalContext.current
    val enabled by model.motionArtwork.enabled.collectAsStateWithLifecycle()
    val reduced = LocalReduceMotion.current
    val clip = remember(track.artKey, model.clipRevision.intValue) {
        context.getSharedPreferences("canvas", 0).getString(track.artKey, null)?.toUri()
    }
    val shape = MaterialTheme.shapes.extraLargeIncreased
    Box(modifier.clip(shape)) {
        Crossfade(track.key, animationSpec = if (reduced) snap() else tween(360), label = "art") { id ->
            Cover(Art.Track(id), true, cover, androidx.compose.ui.graphics.RectangleShape,
                Modifier.fillMaxSize(),
                preview = remember(id) { model.cachedCover(Art.Track(id), true) })
        }
        if (enabled && !reduced && clip != null) key(clip) { LoopingClip(clip, playing) }
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
private fun LoopingClip(uri: Uri, playing: Boolean) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var ratio by remember { mutableFloatStateOf(1f) }
    var failed by remember { mutableStateOf(false) }
    if (failed) return
    val exo = remember {
        ExoPlayer.Builder(context).build().apply {
            volume = 0f
            repeatMode = Player.REPEAT_MODE_ONE
            trackSelectionParameters = trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true).build()
        }
    }
    DisposableEffect(exo) {
        exo.addListener(object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) { failed = true }
            override fun onVideoSizeChanged(size: androidx.media3.common.VideoSize) {
                if (size.width > 0 && size.height > 0) ratio = size.width.toFloat() / size.height
            }
        })
        exo.setMediaItem(MediaItem.fromUri(uri))
        exo.prepare()
        onDispose { exo.release() }
    }
    LaunchedEffect(lifecycle, playing) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            exo.playWhenReady = playing
            try { awaitCancellation() } finally { if (!exo.isReleased) exo.pause() }
        }
    }
    AndroidView(
        factory = { TextureView(it).also(exo::setVideoTextureView) },
        modifier = Modifier.fillMaxSize().graphicsLayer {
            scaleX = maxOf(1f, ratio)
            scaleY = maxOf(1f, 1f / ratio)
        },
    )
}
