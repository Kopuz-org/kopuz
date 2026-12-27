package moe.kopuz.kopuz.compose.ui

import android.animation.ValueAnimator
import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.view.Surface
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.toSize
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.time.LocalDate
import java.time.Month
import kotlin.math.PI
import kotlin.math.exp
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sign
import kotlin.math.sin
import kotlin.random.Random
import moe.kopuz.kopuz.compose.KopuzViewModel

/** Seconds that new flakes keep arriving, thickening and thinning at either end. */
internal const val SNOWFALL = 16f
private const val THICKEN = 3f
private const val THIN = 5f

/** When whatever is still in the air fades out. */
internal const val SNOW_LIFE = 32f
private const val FADE = 0.6f

/** A stalled frame counts as this much, so the snow resumes where it was. */
private const val LONGEST_STEP = 0.05f

/** The area one flake has to itself, and the most a large screen gets. */
private const val ROOM = 8_000f
internal const val MOST_FLAKES = 220f

/** Seconds a flake takes to give in to the air around it, near and far. */
private const val SETTLE_NEAR = 0.6f
private const val SETTLE_FAR = 0.35f
internal const val FASTEST_FLAKE = 700f

internal const val FINGER_REACH = 130f
private const val FASTEST_FINGER = 2_000f

/** Far below a screen's real 6300 dp to the meter, at which every footstep would empty it. */
private const val DP_PER_METER = 1_200f

internal fun festive(date: LocalDate) = date.month == Month.DECEMBER && date.dayOfMonth in 24..25

internal class Flake(var at: Offset, var velocity: Offset, val depth: Float, private val phase: Float) {
    val radius get() = 1.2f + 2.3f * depth
    val fall get() = 60f + 80f * depth

    fun resting(age: Float) = Offset(sin(age * (0.6f + 0.5f * depth) + phase) * (12f + 14f * depth), fall)

    fun push(by: Offset) {
        velocity = (velocity + by).atMost(FASTEST_FLAKE)
    }
}

private fun Offset.atMost(longest: Float): Offset {
    val length = getDistance()
    return if (length > longest) this * (longest / length) else this
}

/** The acceleration a finger gives a flake at [at]: aside, along with it, and round behind it. */
internal fun stir(at: Offset, finger: Offset, velocity: Offset): Offset {
    val offset = at - finger
    val distance = offset.getDistance()
    if (distance >= FINGER_REACH || distance <= 1e-3f) return Offset.Zero
    val near = (1f - distance / FINGER_REACH).pow(2)
    val away = offset / distance
    val speed = velocity.getDistance()
    val side = sign(velocity.x * away.y - velocity.y * away.x)
    val round = Offset(away.y, -away.x) * side
    return (away * (50f + 1.2f * speed) + velocity * 2.5f + round * (1.5f * speed)) * near
}

/** The snow itself, in dp and seconds. */
internal class Snow(private val random: Random = Random.Default) {
    val flakes = mutableListOf<Flake>()
    var age = 0f
    var fade = 1f
        private set
    var leaving = false

    /** Where the finger on the screen is, if there is one. */
    var finger: Offset? = null
    private var lastFinger: Offset? = null

    /** The part of the next flake that has already built up. */
    private var owed = 0f

    val isOver get() = fade <= 0f || (age >= SNOWFALL && flakes.isEmpty())

    /** Flakes per second for a screen of [area]: what keeps it evenly filled, less at either end. */
    private fun rate(area: Size): Float {
        val filled = min(area.width * area.height / ROOM, MOST_FLAKES)
        val crossing = area.height.coerceAtLeast(1f) / 100f
        return filled / crossing * min(age / THICKEN, (SNOWFALL - age) / THIN).coerceIn(0f, 1f)
    }

    fun step(elapsed: Float, area: Size) {
        val dt = elapsed.coerceAtMost(LONGEST_STEP)
        if (dt <= 0f || area.isEmpty()) return
        age += dt
        leaving = leaving || age >= SNOW_LIFE
        if (leaving) fade -= dt / FADE
        owed += rate(area) * dt
        while (owed >= 1f) {
            owed -= 1f
            // Squared, so most of the snow is far off and small.
            val flake = Flake(Offset.Zero, Offset.Zero, random.nextFloat().pow(2), random.nextFloat() * 2f * PI.toFloat())
            flake.at = Offset(random.nextFloat() * area.width, -flake.radius)
            flake.velocity = Offset(0f, flake.fall)
            flakes += flake
        }
        val finger = finger
        val speed = lastFinger?.let { last -> finger?.let { ((it - last) / dt).atMost(FASTEST_FINGER) } } ?: Offset.Zero
        lastFinger = finger
        for (flake in flakes) {
            val settle = SETTLE_FAR + (SETTLE_NEAR - SETTLE_FAR) * flake.depth
            flake.push((flake.resting(age) - flake.velocity) * (1f - exp(-dt / settle)))
            if (finger != null) flake.push(stir(flake.at, finger, speed) * dt)
            val moved = flake.at + flake.velocity * dt
            // Blown out of one side, back in at the other.
            flake.at = moved.copy(x = (moved.x + flake.radius).mod(area.width + 2 * flake.radius) - flake.radius)
        }
        flakes.removeAll { it.at.y >= area.height + it.radius }
    }

    /** The phone changed speed by [change] and the air in it did not, yet. */
    fun swing(change: Offset) {
        for (flake in flakes) flake.push(change * -(0.5f + 0.4f * flake.depth))
    }
}

/** One launch's chance at snow, whether or not any falls. */
internal class SnowLaunch {
    private var taken = false
    var snow by mutableStateOf<Snow?>(null)

    fun take(falls: Boolean) {
        if (!taken && falls) snow = Snow()
        taken = true
    }
}

/** Lets the finger stir [snow] without taking any touch from what is under it. */
internal fun Modifier.stirs(snow: Snow?) = if (snow == null) this else pointerInput(snow) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            snow.finger = event.changes.firstOrNull { it.pressed }?.let { it.position / density }
        }
    }
}

/** Snow for a moment at launch on Christmas Eve and Christmas Day, stirred by a finger and by moving the phone. */
@Composable
internal fun Snowfall(viewModel: KopuzViewModel) {
    val config = viewModel.config.collectAsStateWithLifecycle().value?.config ?: return
    val enabled by viewModel.christmasSnow.enabled.collectAsStateWithLifecycle()
    val wanted = enabled && !config.reduceAnimations && ValueAnimator.areAnimatorsEnabled()
    val launch = viewModel.snowLaunch
    LaunchedEffect(launch) { launch.take(wanted && festive(LocalDate.now())) }
    val snow = launch.snow ?: return

    val density = LocalDensity.current.density
    var area by remember { mutableStateOf(Size.Zero) }
    var frame by remember { mutableLongStateOf(0L) }
    LaunchedEffect(snow, wanted) { if (!wanted) snow.leaving = true }
    LaunchedEffect(snow) {
        while (!snow.isOver) {
            withFrameNanos { now ->
                if (frame != 0L) snow.step((now - frame) / 1e9f, area)
                frame = now
            }
        }
        launch.snow = null
    }
    SwingWithPhone(snow)

    // Snow in a light theme's own text color is soot, so there it takes the muted one, thinned.
    val colors = MaterialTheme.colorScheme
    val dark = colors.background.luminance() < 0.179f
    val color = if (dark) colors.onBackground else colors.onSurfaceVariant
    val strength = if (dark) 1f else 0.55f
    Canvas(Modifier.fillMaxSize().onSizeChanged { area = it.toSize() / density }) {
        // Read here, so that a frame redraws the snow and recomposes nothing.
        if (frame == 0L) return@Canvas
        for (flake in snow.flakes) {
            val shade = color.copy(alpha = (0.35f + 0.5f * flake.depth) * strength * snow.fade.coerceIn(0f, 1f))
            val center = flake.at * density
            val radius = flake.radius * density
            if (flake.depth > 0.3f) {
                val glow = Brush.radialGradient(
                    0.4f to shade.copy(alpha = shade.alpha * 0.5f),
                    0.65f to shade.copy(alpha = shade.alpha * 0.18f),
                    1f to shade.copy(alpha = 0f),
                    center = center,
                    radius = radius * 2.5f,
                )
                drawCircle(glow, radius * 2.5f, center)
            }
            drawCircle(shade, radius, center)
        }
    }
}

@Composable
private fun SwingWithPhone(snow: Snow) {
    val view = LocalView.current
    LifecycleResumeEffect(snow) {
        val sensors = view.context.getSystemService(Context.SENSOR_SERVICE) as SensorManager
        val listener = object : SensorEventListener {
            private var last = 0L

            override fun onSensorChanged(event: SensorEvent) {
                val dt = if (last == 0L) 0f else ((event.timestamp - last) / 1e9f).coerceIn(0f, LONGEST_STEP)
                last = event.timestamp
                val (x, y) = event.values
                // The sensor keeps to the phone's own axes, with y up, however the screen is turned.
                val moved = when (view.display?.rotation) {
                    Surface.ROTATION_90 -> Offset(-y, -x)
                    Surface.ROTATION_180 -> Offset(-x, y)
                    Surface.ROTATION_270 -> Offset(y, x)
                    else -> Offset(x, -y)
                }
                snow.swing(moved * (dt * DP_PER_METER))
            }

            override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
        }
        sensors.getDefaultSensor(Sensor.TYPE_LINEAR_ACCELERATION)?.let {
            sensors.registerListener(listener, it, SensorManager.SENSOR_DELAY_GAME)
        }
        onPauseOrDispose { sensors.unregisterListener(listener) }
    }
}
