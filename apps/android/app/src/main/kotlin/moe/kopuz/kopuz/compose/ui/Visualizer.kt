package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import kopuz.v1.KopuzOuterClass.SpectrumFrame
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import moe.kopuz.kopuz.compose.KopuzViewModel
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

internal val VISUALIZER_STYLES = listOf(
    "off" to "disabled",
    "bars" to "visualizer_bars",
    "wave" to "visualizer_wave",
    "mirror" to "visualizer_mirror",
    "radial" to "visualizer_radial",
)

internal fun clampSpectrum(values: List<Float>, minVal: Float = 0f, maxVal: Float = 1f): FloatArray =
    FloatArray(values.size) { values[it].coerceIn(minVal, maxVal) }

/** Live audio visualizer fed by the daemon's `WatchSpectrum` stream. */
@Composable
internal fun AudioVisualizer(
    viewModel: KopuzViewModel,
    playing: Boolean,
    modifier: Modifier = Modifier.fillMaxWidth().height(52.dp),
    color: Color = MaterialTheme.colorScheme.primary,
) {
    val style by viewModel.visualizer.value.collectAsStateWithLifecycle()
    val reduceMotion = LocalReduceMotion.current
    if (style == "off" || reduceMotion) return

    val lifecycleOwner = LocalLifecycleOwner.current
    var frame by remember { mutableStateOf<SpectrumFrame?>(null) }
    LaunchedEffect(style, playing, lifecycleOwner) {
        if (!playing) {
            frame = null
            return@LaunchedEffect
        }
        lifecycleOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            try {
                while (true) {
                    try {
                        viewModel.spectrum(bands = 32, fps = 30).collect { next ->
                            frame = if (next.active) next else null
                        }
                    } catch (cancel: CancellationException) {
                        throw cancel
                    } catch (_: Exception) {
                        frame = null
                    }
                    delay(500)
                }
            } finally {
                frame = null
            }
        }
    }

    val current = frame
    val bands = remember(current) { clampSpectrum(current?.bandsList.orEmpty()) }
    val wave = remember(current) { clampSpectrum(current?.waveformList.orEmpty(), -1f, 1f) }
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        if (w <= 0f || h <= 0f) return@Canvas
        when (style) {
            "wave" -> {
                if (wave.size < 2) return@Canvas
                val path = Path()
                val step = w / (wave.size - 1)
                val mid = h / 2f
                wave.forEachIndexed { i, sample ->
                    val x = i * step
                    val y = mid - sample * mid * 0.85f
                    if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
                }
                drawPath(path, color = color.copy(alpha = 0.9f), style = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round))
            }
            "mirror" -> {
                if (bands.isEmpty()) return@Canvas
                val step = w / bands.size
                val barW = (step * 0.62f).coerceAtLeast(2.dp.toPx())
                val mid = h / 2f
                val radius = CornerRadius(barW / 2f, barW / 2f)
                bands.forEachIndexed { i, mag ->
                    val half = (mag * mid * 0.92f).coerceAtLeast(2.dp.toPx())
                    val x = i * step + (step - barW) / 2f
                    drawRoundRect(
                        color = color.copy(alpha = 0.35f + 0.65f * mag),
                        topLeft = Offset(x, mid - half),
                        size = Size(barW, half * 2f),
                        cornerRadius = radius,
                    )
                }
            }
            "radial" -> {
                if (bands.isEmpty()) return@Canvas
                val cx = w / 2f
                val cy = h / 2f
                val inner = min(w, h) * 0.22f
                val maxLen = min(w, h) * 0.26f
                val stroke = (2.5f).dp.toPx()
                bands.forEachIndexed { i, mag ->
                    val angle = (i.toDouble() / bands.size) * 2.0 * PI - PI / 2.0
                    val len = (mag * maxLen).coerceAtLeast(2.dp.toPx())
                    val sx = cx + (cos(angle) * inner).toFloat()
                    val sy = cy + (sin(angle) * inner).toFloat()
                    val ex = cx + (cos(angle) * (inner + len)).toFloat()
                    val ey = cy + (sin(angle) * (inner + len)).toFloat()
                    drawLine(
                        color = color.copy(alpha = 0.4f + 0.6f * mag),
                        start = Offset(sx, sy),
                        end = Offset(ex, ey),
                        strokeWidth = stroke,
                        cap = StrokeCap.Round,
                    )
                }
            }
            else -> {
                if (bands.isEmpty()) return@Canvas
                val step = w / bands.size
                val barW = (step * 0.62f).coerceAtLeast(2.dp.toPx())
                val radius = CornerRadius(barW / 2f, barW / 2f)
                bands.forEachIndexed { i, mag ->
                    val barH = (mag * h * 0.92f).coerceAtLeast(2.dp.toPx())
                    val x = i * step + (step - barW) / 2f
                    drawRoundRect(
                        color = color.copy(alpha = 0.35f + 0.65f * mag),
                        topLeft = Offset(x, h - barH),
                        size = Size(barW, barH),
                        cornerRadius = radius,
                    )
                }
            }
        }
    }
}
