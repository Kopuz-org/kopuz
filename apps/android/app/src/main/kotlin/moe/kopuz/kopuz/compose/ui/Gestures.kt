@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.snap
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.abs

/** The system's haptic vocabulary, named for what the app does with each. */
class Haptics(private val feedback: HapticFeedback) {
    fun toggle(on: Boolean) = feedback.performHapticFeedback(if (on) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
    fun tick() = feedback.performHapticFeedback(HapticFeedbackType.SegmentTick)
    fun fineTick() = feedback.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
    fun confirm() = feedback.performHapticFeedback(HapticFeedbackType.Confirm)
    fun reject() = feedback.performHapticFeedback(HapticFeedbackType.Reject)
    fun longPress() = feedback.performHapticFeedback(HapticFeedbackType.LongPress)
    fun threshold() = feedback.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
    fun release() = feedback.performHapticFeedback(HapticFeedbackType.GestureEnd)
}

@Composable
fun rememberHaptics(): Haptics {
    val feedback = LocalHapticFeedback.current
    return remember(feedback) { Haptics(feedback) }
}

/**
 * Swipes on something that stands for the playing track: sideways skips, up or down hands off.
 * It follows the finger, ticks once past the point of no return, and springs back otherwise.
 */
@Composable
fun Modifier.trackSwipe(
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onUp: (() -> Unit)? = null,
    onDown: (() -> Unit)? = null,
): Modifier {
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()
    val next by rememberUpdatedState(onNext)
    val previous by rememberUpdatedState(onPrevious)
    val up by rememberUpdatedState(onUp)
    val down by rememberUpdatedState(onDown)
    val x = remember { Animatable(0f) }
    val y = remember { Animatable(0f) }
    val snapBack = if (LocalReduceMotion.current) snap<Float>() else MaterialTheme.motionScheme.fastSpatialSpec<Float>()
    val threshold = with(LocalDensity.current) { 72.dp.toPx() }
    return this
        .graphicsLayer {
            translationX = x.value
            translationY = y.value.coerceIn(if (up != null) -threshold else 0f, if (down != null) threshold else 0f)
            alpha = 1f - (abs(x.value) / (threshold * 4)).coerceIn(0f, 0.5f)
        }
        .pointerInput(threshold, snapBack) {
            var armed = false
            var dx = 0f
            var dy = 0f
            detectDragGestures(
                onDragStart = {
                    dx = 0f
                    dy = 0f
                    armed = false
                },
                onDragEnd = {
                    when {
                        abs(dx) > threshold && abs(dx) > abs(dy) -> {
                            haptics.confirm()
                            if (dx < 0) next() else previous()
                        }
                        dy < -threshold -> up?.invoke()
                        dy > threshold -> down?.invoke()
                    }
                    scope.launch { x.animateTo(0f, snapBack) }
                    scope.launch { y.animateTo(0f, snapBack) }
                },
                onDragCancel = {
                    scope.launch { x.animateTo(0f, snapBack) }
                    scope.launch { y.animateTo(0f, snapBack) }
                },
            ) { change, drag ->
                change.consume()
                dx += drag.x
                dy += drag.y
                scope.launch { x.snapTo(dx) }
                scope.launch { y.snapTo(dy) }
                val past = if (abs(dx) > abs(dy)) abs(dx) > threshold
                    else (up != null && dy < -threshold) || (down != null && dy > threshold)
                if (past != armed) {
                    armed = past
                    if (past) haptics.threshold()
                }
            }
        }
}
