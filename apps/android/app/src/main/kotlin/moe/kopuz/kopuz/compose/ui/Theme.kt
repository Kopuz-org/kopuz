package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kopuz.v1.KopuzOuterClass.ConfigView

/** One of Kopuz's thirteen-color themes, the same ones the desktop app draws with. */
@Immutable
data class KopuzPalette(
    val name: String,
    val dark: Boolean,
    val bg: Long,
    val raised: Long,
    val surface: Long,
    val text: Long,
    val textMuted: Long,
    val accent: Long,
    val accentSoft: Long,
    val accentAlt: Long,
    val accentDeep: Long,
    val highlight: Long,
    val highlightDark: Long,
    val progress: Long,
    val danger: Long,
)

/** The Kopuz colors Material has no role for. */
@Immutable
data class KopuzColors(val progress: Color, val highlight: Color, val accentSoft: Color)

val LocalKopuzColors = staticCompositionLocalOf {
    KopuzColors(progress = Color(0xFF22C55E), highlight = Color(0xFFCF7A3A), accentSoft = Color(0xFFE8A866))
}

/** What a theme name in the config resolves to on this device. */
sealed interface ThemeChoice {
    data class Fixed(val palette: KopuzPalette) : ThemeChoice

    /** "system": the wallpaper's colors, Android's own reading of the desktop's cover-built System theme. */
    data object System : ThemeChoice
}

const val DEFAULT_THEME = "default"
private const val SYSTEM_THEME = "system"
private const val ALBUM_ART_THEME = "album-art"

val builtInPalettes: List<KopuzPalette> get() = BUILT_IN_PALETTES

/** Every theme the picker offers: the built-ins, then the config's custom themes. */
fun themeNames(view: ConfigView?): List<String> =
    listOf(SYSTEM_THEME, ALBUM_ART_THEME) + BUILT_IN_PALETTES.map { it.name } +
        view?.config?.customThemesMap?.keys.orEmpty().sorted()

/** The i18n key each theme is listed under, as the desktop picker lists it; a custom theme shows its own name. */
fun themeLabel(name: String): String {
    val key = when (name) {
        SYSTEM_THEME -> "system_colors"
        ALBUM_ART_THEME -> "album_art_gradient"
        "default" -> "default_theme"
        "amoled" -> "amoled_black"
        "gruvbox" -> "gruvbox_material"
        "gruvbox-classic" -> "gruvbox_classic"
        "gruvbox-dark-soft" -> "gruvbox_dark_soft"
        "catppuccin" -> "catppuccin_mocha"
        "ef-night" -> "ef_night"
        "ayu-dark" -> "ayu_dark"
        "ayu-mirage" -> "ayu_mirage"
        "onedarkpro" -> "one_dark_pro"
        "kanagawa-dragon" -> "kanagawa_dragon"
        "default-light" -> "default_light"
        "catppuccin-latte" -> "catppuccin_latte"
        "rosepine-dawn" -> "rosepine_dawn"
        "everforest-light" -> "everforest_light"
        "ayu-light" -> "ayu_light"
        "one-light" -> "one_light"
        "gruvbox-light" -> "gruvbox_light_soft"
        "dracula", "nord", "vague", "osmium", "everforest", "rosepine" -> name
        else -> return name
    }
    return t(key)
}

/** Whether the theme casts the playing cover behind Now Playing whatever the setting says. */
fun coverCast(view: ConfigView?): Boolean =
    (UiStyles.style.value == UiStyle.Kopuz && view?.config?.theme == ALBUM_ART_THEME) || view?.config?.coverArtBackground == true

fun resolveTheme(view: ConfigView?): ThemeChoice = themeNamed(view?.config?.theme.orEmpty(), view)

/** The theme [name] picks, among the built-ins and [view]'s custom themes; the default for anything else. */
fun themeNamed(raw: String, view: ConfigView?): ThemeChoice {
    val config = view?.config
    val name = raw.ifBlank { DEFAULT_THEME }
    if (name == SYSTEM_THEME) return ThemeChoice.System
    BUILT_IN_PALETTES.firstOrNull { it.name == name }?.let { return ThemeChoice.Fixed(it) }
    config?.customThemesMap?.get(name)?.varsMap?.let { vars -> fromVars(name, vars)?.let { return ThemeChoice.Fixed(it) } }
    return ThemeChoice.Fixed(BUILT_IN_PALETTES.first { it.name == DEFAULT_THEME })
}

/** A custom theme, by the theme editor's variable names. */
private fun fromVars(name: String, vars: Map<String, String>): KopuzPalette? {
    fun get(key: String): Long? = vars[key]?.removePrefix("#")?.takeIf { it.length == 6 }?.toLongOrNull(16)?.or(0xFF000000)
    val bg = get("bg") ?: return null
    return KopuzPalette(
        name = name,
        dark = Color(bg).luminance() < 0.5f,
        bg = bg,
        raised = get("raised") ?: return null,
        surface = get("surface") ?: return null,
        text = get("text") ?: return null,
        textMuted = get("text-muted") ?: return null,
        accent = get("accent") ?: return null,
        accentSoft = get("accent-soft") ?: return null,
        accentAlt = get("accent-alt") ?: return null,
        accentDeep = get("accent-deep") ?: return null,
        highlight = get("highlight") ?: return null,
        highlightDark = get("highlight-dark") ?: return null,
        progress = get("progress") ?: return null,
        danger = get("danger") ?: return null,
    )
}

private fun on(color: Color): Color = if (color.luminance() > 0.4f) Color(0xFF111111) else Color.White

/** Kopuz's tokens laid onto Material's roles: `bg` is the canvas, `raised` the cards, `accent` the primary. */
fun KopuzPalette.colorScheme(): ColorScheme {
    val bg = Color(bg)
    val raised = Color(raised)
    val text = Color(text)
    val muted = Color(textMuted)
    val accent = Color(accent)
    val accentSoft = Color(accentSoft)
    val accentAlt = Color(accentAlt)
    val accentDeep = Color(accentDeep)
    val highlight = Color(highlight)
    val highlightDark = Color(highlightDark)
    val surface = Color(surface)
    val danger = Color(danger)
    val step = { amount: Float -> lerp(bg, raised, amount) }
    val base = if (dark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = accent,
        onPrimary = on(accent),
        primaryContainer = lerp(accentDeep, accent, if (dark) 0.35f else 0.25f),
        onPrimaryContainer = if (dark) accentSoft else text,
        inversePrimary = accentSoft,
        secondary = accentAlt,
        onSecondary = on(accentAlt),
        secondaryContainer = lerp(raised, accent, 0.22f),
        onSecondaryContainer = text,
        tertiary = highlight,
        onTertiary = on(highlight),
        tertiaryContainer = lerp(raised, highlightDark, 0.4f),
        onTertiaryContainer = text,
        background = bg,
        onBackground = text,
        surface = bg,
        onSurface = text,
        surfaceVariant = raised,
        onSurfaceVariant = muted,
        surfaceTint = accent,
        surfaceBright = step(1.4f),
        surfaceDim = bg,
        surfaceContainerLowest = bg,
        surfaceContainerLow = step(0.5f),
        surfaceContainer = step(0.8f),
        surfaceContainerHigh = raised,
        surfaceContainerHighest = lerp(raised, surface, 0.25f),
        inverseSurface = text,
        inverseOnSurface = bg,
        error = danger,
        onError = on(danger),
        errorContainer = lerp(bg, danger, 0.3f),
        onErrorContainer = text,
        outline = surface,
        outlineVariant = lerp(raised, surface, 0.4f),
    )
}

/** How the app is drawn: Android's Material You, or the desktop app's own look. */
enum class UiStyle(val key: String) {
    MaterialYou("material"),
    Kopuz("kopuz"),
}

/** The chosen [UiStyle], kept on this device only: the desktop has no use for it. */
object UiStyles {
    private const val PREFS = "kopuz"
    private const val KEY = "ui_style"
    private val state = MutableStateFlow(UiStyle.MaterialYou)
    val style: StateFlow<UiStyle> = state

    fun load(context: Context) {
        val saved = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null)
        state.value = UiStyle.entries.firstOrNull { it.key == saved } ?: UiStyle.MaterialYou
    }

    fun set(context: Context, style: UiStyle) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(KEY, style.key).apply()
        state.value = style
    }
}

/** The desktop's corners: small and even, where Material You rounds generously. */
private val KopuzShapes = Shapes(
    extraSmall = androidx.compose.foundation.shape.RoundedCornerShape(2.dp),
    small = androidx.compose.foundation.shape.RoundedCornerShape(4.dp),
    medium = androidx.compose.foundation.shape.RoundedCornerShape(6.dp),
    large = androidx.compose.foundation.shape.RoundedCornerShape(8.dp),
    extraLarge = androidx.compose.foundation.shape.RoundedCornerShape(12.dp),
)

/**
 * Material You draws with the wallpaper's dynamic colors and Expressive motion; the Kopuz style
 * draws with the theme the config names, the desktop's copper on black by default.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun KopuzTheme(view: ConfigView?, style: UiStyle, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val dark = isSystemInDarkTheme()
    val choice = if (style == UiStyle.Kopuz) resolveTheme(view) else ThemeChoice.System
    val (scheme, extra) = remember(choice, dark) {
        when (choice) {
            is ThemeChoice.Fixed -> choice.palette.colorScheme() to KopuzColors(
                progress = Color(choice.palette.progress),
                highlight = Color(choice.palette.highlight),
                accentSoft = Color(choice.palette.accentSoft),
            )
            ThemeChoice.System -> {
                val scheme = if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
                scheme to KopuzColors(progress = scheme.primary, highlight = scheme.tertiary, accentSoft = scheme.inversePrimary)
            }
        }
    }
    CompositionLocalProvider(LocalKopuzColors provides extra) {
        MaterialExpressiveTheme(
            colorScheme = scheme,
            motionScheme = if (style == UiStyle.Kopuz) MotionScheme.standard() else MotionScheme.expressive(),
            shapes = if (style == UiStyle.Kopuz) KopuzShapes else Shapes(),
            content = content,
        )
    }
}
