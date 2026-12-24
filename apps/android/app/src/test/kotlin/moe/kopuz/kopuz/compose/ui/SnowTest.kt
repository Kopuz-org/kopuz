package moe.kopuz.kopuz.compose.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import java.time.LocalDate
import kotlin.random.Random
import org.junit.Assert.*
import org.junit.Test

class SnowTest {
    private val phone = Size(411f, 891f)

    private fun Snow.fallFor(seconds: Float, area: Size = phone) = apply {
        repeat((seconds * 60).toInt()) { step(1 / 60f, area) }
    }

    private fun one(at: Offset) = Snow(Random(24)).apply {
        age = SNOWFALL
        flakes += Flake(at, Offset(0f, 100f), depth = 0.5f, phase = 0f)
    }

    @Test fun itSnowsOnChristmasEveAndChristmasDayOnly() {
        fun on(month: Int, day: Int) = festive(LocalDate.of(2026, month, day))
        assertTrue(on(12, 24) && on(12, 25))
        assertFalse(on(12, 23) || on(12, 26) || on(11, 24) || on(1, 25))
    }

    @Test fun aLaunchGetsOneChance() {
        val launch = SnowLaunch()
        launch.take(false)
        launch.take(true)
        assertNull(launch.snow)
    }

    @Test fun itFillsTheScreenAndEndsByItself() {
        assertTrue(Snow(Random(24)).fallFor(0.5f).flakes.size < 5)
        assertTrue(Snow(Random(24)).fallFor(8f).flakes.size > 25)
        assertTrue(Snow(Random(24)).fallFor(10f, Size(7680f, 4320f)).flakes.size <= MOST_FLAKES * 1.5f)
        assertFalse(Snow(Random(24)).fallFor(SNOWFALL / 2).isOver)
        assertTrue(Snow(Random(24)).fallFor(SNOW_LIFE + 1).isOver)
    }

    @Test fun turningItOffFadesItOut() {
        val snow = Snow(Random(24)).fallFor(6f)
        snow.leaving = true
        assertTrue(snow.fallFor(1f).isOver)
    }

    @Test fun aSwipeMovesAFlakeAndAFingerOutOfReachDoesNot() {
        val swiped = one(Offset(200f, 400f))
        val left = one(Offset(200f, 400f))
        repeat(6) {
            swiped.finger = Offset(150f + 25f * it, 390f)
            swiped.step(1 / 60f, phone)
            left.step(1 / 60f, phone)
        }
        assertTrue((swiped.flakes[0].at - left.flakes[0].at).getDistance() > 8f)
        assertEquals(Offset.Zero, stir(Offset(FINGER_REACH, 0f), Offset.Zero, Offset(900f, 0f)))
        assertEquals(Offset.Zero, stir(Offset.Zero, Offset.Zero, Offset(900f, 0f)))
    }

    @Test fun flakesLagBehindAMovingPhoneAndStayWithinTheSides() {
        val snow = one(Offset(5f, 400f))
        snow.swing(Offset(200f, 0f))
        assertTrue(snow.flakes[0].velocity.x < -100f)
        snow.swing(Offset(1e6f, 0f))
        assertTrue(snow.flakes[0].velocity.getDistance() <= FASTEST_FLAKE + 0.1f)
        snow.step(1 / 60f, phone)
        assertTrue(snow.flakes[0].at.x in -4f..phone.width + 4f)
    }
}
