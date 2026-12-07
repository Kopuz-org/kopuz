package moe.kopuz.kopuz

import android.app.Activity
import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.provider.Settings
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger

/**
 * Native Android Material 3 Expressive bridge for Kopuz.
 *
 * Supplies real Android 12+/14+ Material You dynamic color palettes, edge-to-edge system bar
 * appearance syncing, Material 3 Expressive haptic feedback, and live system typography/contrast
 * configuration over JNI without any Gradle or AndroidX dependency.
 */
object MaterialExpressive {
    private const val TAG = "kopuz-m3e"
    private val configGen = AtomicInteger(1)
    private val insetsGen = AtomicInteger(1)

    // Semantic haptic codes matching `theme::mobile::Haptic` on the Rust side.
    private const val HAPTIC_CLICK = 0
    private const val HAPTIC_TOGGLE_ON = 1
    private const val HAPTIC_TOGGLE_OFF = 2
    private const val HAPTIC_SEGMENT_TICK = 3
    private const val HAPTIC_SLIDER_TICK = 4
    private const val HAPTIC_CONFIRM = 5
    private const val HAPTIC_LONG_PRESS = 6
    private const val HAPTIC_REJECT = 7

    /** Packed `(configGen << 32) | insetsGen` so Rust checks both in one JNI call. */
    @JvmStatic
    fun generations(): Long =
        (configGen.get().toLong() shl 32) or (insetsGen.get().toLong() and 0xFFFF_FFFFL)

    @JvmStatic
    fun onConfigurationChanged(activity: Activity) {
        configGen.incrementAndGet()
        applyEdgeToEdge(activity)
    }

    /**
     * Bump configuration generation on resume so changes to Android Settings (contrast,
     * animator duration scale, wallpaper dynamic colors) made while backgrounded apply live.
     */
    @JvmStatic
    fun onResume(activity: Activity) {
        configGen.incrementAndGet()
        applyEdgeToEdge(activity)
    }

    /** Called when WindowInsets change so Rust refreshes cached safe-area insets without polling JNI. */
    @JvmStatic
    fun onInsetsChanged() {
        insetsGen.incrementAndGet()
    }

    /**
     * Configure true edge-to-edge rendering with transparent system bars and display cutout
     * coverage, matching Android 15/16 Material 3 Expressive window guidelines.
     */
    @JvmStatic
    fun applyEdgeToEdge(activity: Activity) {
        activity.runOnUiThread {
            try {
                val window = activity.window ?: return@runOnUiThread
                if (Build.VERSION.SDK_INT >= 30) {
                    window.setDecorFitsSystemWindows(false)
                    val params = window.attributes
                    params.layoutInDisplayCutoutMode =
                        WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                    window.attributes = params
                }
                @Suppress("DEPRECATION")
                window.statusBarColor = Color.TRANSPARENT
                @Suppress("DEPRECATION")
                window.navigationBarColor = Color.TRANSPARENT
                if (Build.VERSION.SDK_INT >= 29) {
                    window.isStatusBarContrastEnforced = false
                    window.isNavigationBarContrastEnforced = false
                }
            } catch (error: Throwable) {
                Log.w(TAG, "applyEdgeToEdge failed", error)
            }
        }
    }

    /**
     * Update status and navigation bar icon contrast and window background to stay synchronized
     * with Kopuz's active dark or light Material 3 Expressive color scheme.
     */
    @JvmStatic
    fun updateSystemBars(
        activity: Activity,
        dark: Boolean,
        surfaceArgb: Int,
        @Suppress("UNUSED_PARAMETER") navArgb: Int,
    ) {
        activity.runOnUiThread {
            try {
                val window = activity.window ?: return@runOnUiThread
                val opaqueSurface = (surfaceArgb and 0x00FFFFFF) or (0xFF shl 24)
                window.setBackgroundDrawable(ColorDrawable(opaqueSurface))
                if (Build.VERSION.SDK_INT >= 30) {
                    val controller = window.insetsController ?: return@runOnUiThread
                    val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                        WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                    val appearance = if (dark) 0 else mask
                    controller.setSystemBarsAppearance(appearance, mask)
                }
                // Keep transparent bars so GPUI renders edge-to-edge behind both bars.
                @Suppress("DEPRECATION")
                window.statusBarColor = Color.TRANSPARENT
                @Suppress("DEPRECATION")
                window.navigationBarColor = Color.TRANSPARENT
            } catch (error: Throwable) {
                Log.w(TAG, "updateSystemBars failed", error)
            }
        }
    }

    /**
     * Dispatch Material 3 Expressive semantic haptic feedback through Android's native vibrator
     * primitives (Android 14+ TOGGLE_ON/OFF, SEGMENT_TICK, SEGMENT_FREQUENT_TICK with graceful
     * fallbacks on Android 12-13).
     */
    @JvmStatic
    fun performHaptic(activity: Activity, kind: Int) {
        activity.runOnUiThread {
            try {
                val view = activity.window?.decorView ?: return@runOnUiThread
                val constant = when (kind) {
                    HAPTIC_TOGGLE_ON -> if (Build.VERSION.SDK_INT >= 34) {
                        HapticFeedbackConstants.TOGGLE_ON
                    } else {
                        HapticFeedbackConstants.CONFIRM
                    }
                    HAPTIC_TOGGLE_OFF -> if (Build.VERSION.SDK_INT >= 34) {
                        HapticFeedbackConstants.TOGGLE_OFF
                    } else {
                        HapticFeedbackConstants.CLOCK_TICK
                    }
                    HAPTIC_SEGMENT_TICK -> if (Build.VERSION.SDK_INT >= 34) {
                        HapticFeedbackConstants.SEGMENT_TICK
                    } else {
                        HapticFeedbackConstants.CLOCK_TICK
                    }
                    HAPTIC_SLIDER_TICK -> if (Build.VERSION.SDK_INT >= 34) {
                        HapticFeedbackConstants.SEGMENT_FREQUENT_TICK
                    } else {
                        HapticFeedbackConstants.CLOCK_TICK
                    }
                    HAPTIC_CONFIRM -> HapticFeedbackConstants.CONFIRM
                    HAPTIC_LONG_PRESS -> HapticFeedbackConstants.LONG_PRESS
                    HAPTIC_REJECT -> HapticFeedbackConstants.REJECT
                    else -> HapticFeedbackConstants.KEYBOARD_TAP
                }
                @Suppress("DEPRECATION")
                view.performHapticFeedback(
                    constant,
                    HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING,
                )
            } catch (error: Throwable) {
                Log.w(TAG, "performHaptic($kind) failed", error)
            }
        }
    }

    /**
     * Return true edge-to-edge safe-area insets (system bars + display cutout) in logical dp as
     * `"top,bottom,left,right"`. Needed because `setDecorFitsSystemWindows(false)` expands
     * NativeActivity's contentRect to full screen, zeroing gpui-pre-mobile's rect-derived insets.
     */
    @JvmStatic
    fun readSafeInsetsDp(activity: Activity): String {
        return try {
            val rootInsets = activity.window?.decorView?.rootWindowInsets ?: return ""
            val insets = if (Build.VERSION.SDK_INT >= 30) {
                rootInsets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout(),
                )
            } else {
                return ""
            }
            val density = activity.resources.displayMetrics.density.takeIf { it > 0f } ?: 1f
            "${insets.top / density},${insets.bottom / density},${insets.left / density},${insets.right / density}"
        } catch (error: Throwable) {
            Log.w(TAG, "readSafeInsetsDp failed", error)
            ""
        }
    }

    /**
     * Ask Android's ConnectivityManager whether the device has OS-validated internet:
     * returns `1` when an active (or VPN-underlying) network has `INTERNET` + `VALIDATED`,
     * or `-1` when uncertain so Rust verifies with HTTP/HTTPS probes instead of false drops.
     */
    @JvmStatic
    fun hasValidatedInternet(context: Context): Int {
        return try {
            val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return -1
            val active = cm.activeNetwork ?: return -1
            val caps = cm.getNetworkCapabilities(active) ?: return -1
            if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
            ) {
                return 1
            }
            // Some Android VPN apps omit VALIDATED on the VPN transport while Wi-Fi/cellular is validated.
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
                caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            ) {
                @Suppress("DEPRECATION")
                val anyValidated = cm.allNetworks.any { net ->
                    val netCaps = cm.getNetworkCapabilities(net)
                    netCaps != null &&
                        netCaps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                        netCaps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                }
                if (anyValidated) return 1
            }
            -1
        } catch (error: Throwable) {
            Log.w(TAG, "hasValidatedInternet failed", error)
            -1
        }
    }

    /**
     * Return live system display & accessibility config as `"fontScale,contrast,reduceMotion,isDark"`.
     */
    @JvmStatic
    fun readSystemConfigString(context: Context): String {
        val config = context.resources.configuration
        val fontScale = config.fontScale.takeIf { it.isFinite() && it > 0f } ?: 1.0f
        val isDark = (config.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES
        val contrast = if (Build.VERSION.SDK_INT >= 34) {
            try {
                val uiMode = context.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
                uiMode?.contrast?.takeIf { it.isFinite() } ?: 0.0f
            } catch (_: Throwable) {
                0.0f
            }
        } else {
            0.0f
        }
        val reduceMotion = try {
            Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1.0f,
            ) == 0.0f
        } catch (_: Throwable) {
            false
        }
        val rm = if (reduceMotion) 1 else 0
        val dk = if (isDark) 1 else 0
        return "$fontScale,$contrast,$rm,$dk"
    }

    /**
     * Read all 30 Material 3 Expressive color roles from Android's real Material You dynamic
     * palette as 30 comma-separated 8-hex-digit ARGB values, or an empty string if unavailable.
     */
    @JvmStatic
    fun readSystemPaletteHex(context: Context, dark: Boolean): String {
        if (Build.VERSION.SDK_INT < 31) return ""
        val roles = try {
            if (Build.VERSION.SDK_INT >= 34) {
                readApi34Roles(context, dark) ?: readApi31Roles(context, dark)
            } else {
                readApi31Roles(context, dark)
            }
        } catch (error: Throwable) {
            Log.w(TAG, "readSystemPaletteHex(dark=$dark) failed", error)
            null
        } ?: return ""
        return roles.joinToString(",") { color ->
            String.format(Locale.US, "%08x", color)
        }
    }

    /** Exact Android 14+ (API 34+) OS dynamic color roles, including all 5 surface containers. */
    private fun readApi34Roles(context: Context, dark: Boolean): IntArray? {
        val suffix = if (dark) "dark" else "light"
        val inverseSuffix = if (dark) "light" else "dark"
        val names = arrayOf(
            "system_primary_$suffix",
            "system_on_primary_$suffix",
            "system_primary_container_$suffix",
            "system_on_primary_container_$suffix",
            "system_primary_$inverseSuffix",
            "system_secondary_$suffix",
            "system_on_secondary_$suffix",
            "system_secondary_container_$suffix",
            "system_on_secondary_container_$suffix",
            "system_tertiary_$suffix",
            "system_on_tertiary_$suffix",
            "system_tertiary_container_$suffix",
            "system_on_tertiary_container_$suffix",
            "system_error_$suffix",
            "system_on_error_$suffix",
            "system_error_container_$suffix",
            "system_on_error_container_$suffix",
            "system_surface_dim_$suffix",
            "system_surface_$suffix",
            "system_surface_bright_$suffix",
            "system_surface_container_lowest_$suffix",
            "system_surface_container_low_$suffix",
            "system_surface_container_$suffix",
            "system_surface_container_high_$suffix",
            "system_surface_container_highest_$suffix",
            "system_on_surface_$suffix",
            "system_on_surface_variant_$suffix",
            "system_outline_$suffix",
            "system_outline_variant_$suffix",
            // Exact M3 tonal spec: inverse_surface is N90 in dark (on_surface_dark) and N20 in light (on_surface_light).
            "system_on_surface_$suffix",
        )
        val res = context.resources
        val out = IntArray(names.size)
        for (i in names.indices) {
            val id = res.getIdentifier(names[i], "color", "android")
            if (id == 0) return null
            out[i] = context.getColor(id)
        }
        return out
    }

    /** Android 12-13 (API 31-33) Material You tonal palette projection onto all 30 M3 roles. */
    private fun readApi31Roles(context: Context, dark: Boolean): IntArray {
        val c = { id: Int -> context.getColor(id) }
        val a1 = { tone: Int -> c(toneRes("system_accent1", tone)) }
        val a2 = { tone: Int -> c(toneRes("system_accent2", tone)) }
        val a3 = { tone: Int -> c(toneRes("system_accent3", tone)) }
        val n1 = { tone: Int -> c(toneRes("system_neutral1", tone)) }
        val n2 = { tone: Int -> c(toneRes("system_neutral2", tone)) }
        return if (dark) {
            val s = blend(n1(900), Color.BLACK, 0.28f)
            intArrayOf(
                a1(200), a1(800), a1(700), a1(100), a1(600),
                a2(200), a2(800), a2(700), a2(100),
                a3(200), a3(800), a3(700), a3(100),
                0xFFFFB4AB.toInt(), 0xFF690005.toInt(), 0xFF93000A.toInt(), 0xFFFFDAD6.toInt(),
                s,
                s,
                blend(n1(800), n1(700), 0.35f),
                blend(n1(900), Color.BLACK, 0.55f),
                n1(900),
                blend(n1(900), n1(800), 0.35f),
                blend(n1(900), n1(800), 0.70f),
                n1(800),
                n1(100),
                n2(200),
                n2(400),
                n2(700),
                n1(100),
            )
        } else {
            intArrayOf(
                a1(600), Color.WHITE, a1(100), a1(900), a1(200),
                a2(600), Color.WHITE, a2(100), a2(900),
                a3(600), Color.WHITE, a3(100), a3(900),
                0xFFBA1A1A.toInt(), Color.WHITE, 0xFFFFDAD6.toInt(), 0xFF410002.toInt(),
                n1(100),
                n1(10),
                n1(10),
                Color.WHITE,
                blend(n1(10), n1(50), 0.45f),
                n1(50),
                blend(n1(50), n1(100), 0.50f),
                n1(100),
                n1(900),
                n2(700),
                n2(500),
                n2(200),
                n1(800),
            )
        }
    }

    private fun toneRes(family: String, tone: Int): Int {
        return when ("${family}_$tone") {
            "system_accent1_100" -> android.R.color.system_accent1_100
            "system_accent1_200" -> android.R.color.system_accent1_200
            "system_accent1_600" -> android.R.color.system_accent1_600
            "system_accent1_700" -> android.R.color.system_accent1_700
            "system_accent1_800" -> android.R.color.system_accent1_800
            "system_accent1_900" -> android.R.color.system_accent1_900
            "system_accent2_100" -> android.R.color.system_accent2_100
            "system_accent2_200" -> android.R.color.system_accent2_200
            "system_accent2_600" -> android.R.color.system_accent2_600
            "system_accent2_700" -> android.R.color.system_accent2_700
            "system_accent2_800" -> android.R.color.system_accent2_800
            "system_accent2_900" -> android.R.color.system_accent2_900
            "system_accent3_100" -> android.R.color.system_accent3_100
            "system_accent3_200" -> android.R.color.system_accent3_200
            "system_accent3_600" -> android.R.color.system_accent3_600
            "system_accent3_700" -> android.R.color.system_accent3_700
            "system_accent3_800" -> android.R.color.system_accent3_800
            "system_accent3_900" -> android.R.color.system_accent3_900
            "system_neutral1_10" -> android.R.color.system_neutral1_10
            "system_neutral1_50" -> android.R.color.system_neutral1_50
            "system_neutral1_100" -> android.R.color.system_neutral1_100
            "system_neutral1_700" -> android.R.color.system_neutral1_700
            "system_neutral1_800" -> android.R.color.system_neutral1_800
            "system_neutral1_900" -> android.R.color.system_neutral1_900
            "system_neutral2_200" -> android.R.color.system_neutral2_200
            "system_neutral2_400" -> android.R.color.system_neutral2_400
            "system_neutral2_500" -> android.R.color.system_neutral2_500
            "system_neutral2_700" -> android.R.color.system_neutral2_700
            else -> android.R.color.system_neutral1_900
        }
    }

    private fun blend(a: Int, b: Int, ratio: Float): Int {
        val t = ratio.coerceIn(0f, 1f)
        val inv = 1f - t
        val r = (Color.red(a) * inv + Color.red(b) * t).toInt().coerceIn(0, 255)
        val g = (Color.green(a) * inv + Color.green(b) * t).toInt().coerceIn(0, 255)
        val bl = (Color.blue(a) * inv + Color.blue(b) * t).toInt().coerceIn(0, 255)
        return Color.rgb(r, g, bl)
    }
}
