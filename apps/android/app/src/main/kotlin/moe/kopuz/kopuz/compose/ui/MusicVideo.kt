@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package moe.kopuz.kopuz.compose.ui

import android.app.PictureInPictureParams
import android.content.pm.PackageManager
import android.net.Uri
import android.util.Rational
import android.view.TextureView
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PictureInPictureAlt
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.MainActivity

internal val K.TrackInfo.isVideo: Boolean
    get() = hasCounterpart() && counterpart.version == K.TrackVersion.TRACK_VERSION_SONG

// Media3 reads synchronously on its loader thread. Keep one bounded range, never a service URL.
private class VideoRanges(private val model: KopuzViewModel, private val key: String) : BaseDataSource(true) {
    private var request: DataSpec? = null
    private var position = 0L
    private var chunk: K.VideoChunk? = null
    private var end = Long.MAX_VALUE

    override fun getUri(): Uri? = request?.uri
    override fun open(dataSpec: DataSpec): Long {
        transferInitializing(dataSpec)
        position = dataSpec.position
        end = if (dataSpec.length == C.LENGTH_UNSET.toLong()) Long.MAX_VALUE else position + dataSpec.length
        load()
        request = dataSpec
        transferStarted(dataSpec)
        return if (end == Long.MAX_VALUE) C.LENGTH_UNSET.toLong() else (end - position).coerceAtLeast(0)
    }

    private fun load() {
        val query = K.VideoRequest.newBuilder().setKey(key).setStart(position)
            .setLength(minOf(512L * 1024, end - position)).build()
        val next = runBlocking {
            model.fetch { stub.withDeadlineAfter(25, TimeUnit.SECONDS).getVideo(query) }
        } ?: throw IOException("Video range unavailable")
        if (next.start != position) throw IOException("Unexpected video range")
        chunk = next
        if (next.hasTotal()) end = minOf(end, next.total)
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (position >= end) return C.RESULT_END_OF_INPUT
        val current = chunk ?: return C.RESULT_END_OF_INPUT
        if (current.data.isEmpty) return C.RESULT_END_OF_INPUT
        if (position >= current.start + current.data.size()) load()
        val bytes = chunk ?: return C.RESULT_END_OF_INPUT
        val start = (position - bytes.start).toInt()
        val count = minOf(length, bytes.data.size() - start, (end - position).coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
        if (count <= 0) return C.RESULT_END_OF_INPUT
        bytes.data.substring(start, start + count).copyTo(buffer, offset)
        position += count
        bytesTransferred(count)
        return count
    }

    override fun close() {
        if (request != null) transferEnded()
        request = null
        chunk = null
    }
}

@Composable
internal fun MusicVideo(track: K.TrackInfo, player: K.PlayerState?, model: KopuzViewModel, modifier: Modifier) {
    val context = LocalContext.current
    val host = LocalActivity.current as? MainActivity
    val pip = host?.inPicture == true
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val speed by rememberUpdatedState(player?.speed?.takeIf { it > 0 } ?: 1f)
    // Output latency is wall-clock time; the playhead advances at [speed], so scale it before subtracting.
    val latency by rememberUpdatedState(player?.takeIf { it.hasOutputLatencyMs() }?.outputLatencyMs ?: 0L)
    var error by remember(track.key) { mutableStateOf(false) }
    var ratio by remember(track.key) { mutableFloatStateOf(16f / 9f) }
    val exo = remember(track.key) {
        ExoPlayer.Builder(context).build().apply {
            volume = 0f
            trackSelectionParameters = trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true).build()
        }
    }
    DisposableEffect(exo) {
        exo.addListener(object : Player.Listener {
            override fun onPlayerError(failure: PlaybackException) { error = true }
            override fun onVideoSizeChanged(size: VideoSize) {
                if (size.width > 0 && size.height > 0) ratio = size.width.toFloat() / size.height
            }
        })
        val factory = DataSource.Factory { VideoRanges(model, track.key) }
        val media = ProgressiveMediaSource.Factory(factory).createMediaSource(MediaItem.fromUri("kopuz://video/playing"))
        exo.setMediaSource(media, (model.playhead.value.now() - (latency * speed).toLong()).coerceAtLeast(0))
        exo.prepare()
        onDispose { exo.release() }
    }
    LaunchedEffect(exo, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            try {
                while (true) {
                    val head = model.playhead.value
                    val now = (head.now() - (latency * speed).toLong()).coerceAtLeast(0)
                    if (exo.playbackState != Player.STATE_BUFFERING && abs(exo.currentPosition - now) > 400) exo.seekTo(now)
                    if (exo.playbackParameters.speed != speed) exo.setPlaybackSpeed(speed)
                    exo.playWhenReady = head.playing
                    delay(300)
                }
            } finally {
                if (!exo.isReleased) exo.pause()
            }
        }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        if (error) {
            Text(t("video_unavailable"))
        } else {
            Box(Modifier.aspectRatio(ratio).then(if (pip) Modifier else Modifier.clip(MaterialTheme.shapes.extraLarge)).background(Color.Black)) {
                key(exo) {
                    AndroidView(factory = { TextureView(it).also(exo::setVideoTextureView) }, modifier = Modifier.fillMaxSize())
                }
                if (!pip && host != null && context.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)) {
                    FilledTonalIconButton(
                        modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp),
                        onClick = {
                            val aspect = Rational((ratio.coerceIn(0.43f, 2.38f) * 1000).toInt(), 1000)
                            host.enterPictureInPictureMode(PictureInPictureParams.Builder().setAspectRatio(aspect).build())
                        },
                    ) { Icon(Icons.Rounded.PictureInPictureAlt, t("video_pip")) }
                }
            }
        }
    }
}
