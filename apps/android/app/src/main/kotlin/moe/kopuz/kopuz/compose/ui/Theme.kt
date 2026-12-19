package moe.kopuz.kopuz.compose.ui

import android.content.Context
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.materialkolor.hct.Hct
import com.materialkolor.ktx.themeColorOrNull
import com.materialkolor.material3.dynamicColorScheme
import com.materialkolor.material3.ktx.animateColorScheme
import com.materialkolor.palettes.TonalPalette
import kopuz.v1.KopuzOuterClass.ConfigView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.withContext
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel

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
        "flexoki-light" -> "flexoki_light"
        "dracula", "nord", "vague", "osmium", "everforest", "rosepine", "flexoki" -> name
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

/** WCAG contrast between two colors, 1 to 21. */
private fun contrast(a: Color, b: Color): Float {
    val (hi, lo) = a.luminance().let { la -> b.luminance().let { lb -> if (la > lb) la to lb else lb to la } }
    return (hi + 0.05f) / (lo + 0.05f)
}

/** Near-black or white, whichever reads better on [color]; 0.179 is where both give equal contrast. */
private fun on(color: Color): Color = if (color.luminance() > 0.179f) Color(0xFF111111) else Color.White

/** [preferred] when it passes AA (4.5:1) on [container], the better of black or white when it does not. */
private fun ink(container: Color, preferred: Color): Color =
    if (contrast(container, preferred) >= 4.5f) preferred else on(container)

/** [color] pushed until it reaches 3:1 against [surface], so accents stay visible as Material asks of them. */
private fun visible(color: Color, surface: Color, dark: Boolean): Color {
    var shade = color
    var step = 0
    while (contrast(shade, surface) < 3f && step < 10) {
        shade = lerp(shade, if (dark) Color.White else Color.Black, 0.1f)
        step++
    }
    return shade
}

/**
 * Kopuz's tokens laid onto Material's roles: `bg` is the canvas, `raised` the cards, `accent` the
 * primary. Every `on*` role is checked to reach AA on what it sits on, and the fixed accent roles
 * are built from the palette rather than left at Material's baseline purple.
 */
fun KopuzPalette.colorScheme(): ColorScheme {
    val bg = Color(bg)
    val raised = Color(raised)
    val text = Color(text)
    val muted = Color(textMuted)
    val accent = visible(Color(accent), bg, dark)
    val accentSoft = Color(accentSoft)
    val accentAlt = visible(Color(accentAlt), bg, dark)
    val accentDeep = Color(accentDeep)
    val highlight = visible(Color(highlight), bg, dark)
    val highlightDark = Color(highlightDark)
    val surface = Color(surface)
    val danger = visible(Color(danger), bg, dark)
    val toward = if (dark) Color.Black else Color.White
    val step = { amount: Float -> lerp(bg, raised, amount) }
    val primaryContainer = lerp(accentDeep, accent, if (dark) 0.35f else 0.25f)
    val secondaryContainer = lerp(raised, accent, 0.22f)
    val tertiaryContainer = lerp(raised, highlightDark, 0.4f)
    val errorContainer = lerp(bg, danger, 0.3f)
    val primaryFixed = lerp(accent, Color.White, 0.7f)
    val primaryFixedDim = lerp(accent, Color.White, 0.45f)
    val secondaryFixed = lerp(accentAlt, Color.White, 0.7f)
    val secondaryFixedDim = lerp(accentAlt, Color.White, 0.45f)
    val tertiaryFixed = lerp(highlight, Color.White, 0.7f)
    val tertiaryFixedDim = lerp(highlight, Color.White, 0.45f)
    val base = if (dark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = accent,
        onPrimary = on(accent),
        primaryContainer = primaryContainer,
        onPrimaryContainer = ink(primaryContainer, if (dark) accentSoft else text),
        inversePrimary = accentSoft,
        secondary = accentAlt,
        onSecondary = on(accentAlt),
        secondaryContainer = secondaryContainer,
        onSecondaryContainer = ink(secondaryContainer, text),
        tertiary = highlight,
        onTertiary = on(highlight),
        tertiaryContainer = tertiaryContainer,
        onTertiaryContainer = ink(tertiaryContainer, text),
        background = bg,
        onBackground = text,
        surface = bg,
        onSurface = text,
        surfaceVariant = raised,
        onSurfaceVariant = ink(lerp(raised, surface, 0.25f), muted),
        surfaceTint = accent,
        surfaceBright = if (dark) lerp(raised, Color.White, 0.08f) else lerp(bg, Color.White, 0.5f),
        surfaceDim = if (dark) lerp(bg, Color.Black, 0.3f) else lerp(raised, Color.Black, 0.04f),
        surfaceContainerLowest = lerp(bg, toward, 0.4f),
        surfaceContainerLow = step(0.5f),
        surfaceContainer = step(0.8f),
        surfaceContainerHigh = raised,
        surfaceContainerHighest = lerp(raised, surface, 0.25f),
        inverseSurface = text,
        inverseOnSurface = bg,
        error = danger,
        onError = on(danger),
        errorContainer = errorContainer,
        onErrorContainer = ink(errorContainer, text),
        outline = surface,
        outlineVariant = lerp(raised, surface, 0.4f),
        primaryFixed = primaryFixed,
        primaryFixedDim = primaryFixedDim,
        onPrimaryFixed = on(primaryFixed),
        onPrimaryFixedVariant = ink(primaryFixed, accentDeep),
        secondaryFixed = secondaryFixed,
        secondaryFixedDim = secondaryFixedDim,
        onSecondaryFixed = on(secondaryFixed),
        onSecondaryFixedVariant = ink(secondaryFixed, lerp(accentAlt, Color.Black, 0.5f)),
        tertiaryFixed = tertiaryFixed,
        tertiaryFixedDim = tertiaryFixedDim,
        onTertiaryFixed = on(tertiaryFixed),
        onTertiaryFixedVariant = ink(tertiaryFixed, highlightDark),
        scrim = Color.Black,
    )
}

/** How the app is drawn: Android's Material You, or the desktop app's own look. */
enum class UiStyle(val key: String) {
    MaterialYou("material"),
    Kopuz("kopuz"),
}

/** The style the tree under [KopuzTheme] draws in, for the components that have a Kopuz look of their own. */
val LocalUiStyle = staticCompositionLocalOf { UiStyle.MaterialYou }
val LocalReduceMotion = staticCompositionLocalOf { false }
val LocalShowRowImages = staticCompositionLocalOf { true }

/** Whether the desktop app's look applies here, in place of Material's components. */
@Composable
fun kopuzLook(): Boolean = LocalUiStyle.current == UiStyle.Kopuz

/** The chosen [UiStyle], kept on this device only: the desktop has no use for it. */
object UiStyles {
    private const val PREFS = "kopuz"
    private const val KEY = "ui_style"
    private const val MODE = "dark_mode"
    private const val COLORS = "material_colors"
    private val colorsState = MutableStateFlow(MaterialColors.Phone)
    val colors: StateFlow<MaterialColors> = colorsState
    private val state = MutableStateFlow(UiStyle.MaterialYou)
    val style: StateFlow<UiStyle> = state
    private val modeState = MutableStateFlow(DarkMode.System)
    val mode: StateFlow<DarkMode> = modeState

    fun load(context: Context) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        state.value = UiStyle.entries.firstOrNull { it.key == prefs.getString(KEY, null) } ?: UiStyle.MaterialYou
        colorsState.value = MaterialColors.entries.firstOrNull { it.key == prefs.getString(COLORS, null) } ?: MaterialColors.Phone
        modeState.value = DarkMode.entries.firstOrNull { it.key == prefs.getString(MODE, null) } ?: DarkMode.System
    }

    fun set(context: Context, style: UiStyle) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY, style.key) }
        state.value = style
    }

    fun setColors(context: Context, colors: MaterialColors) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(COLORS, colors.key) }
        colorsState.value = colors
    }

    fun setMode(context: Context, mode: DarkMode) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(MODE, mode.key) }
        modeState.value = mode
    }
}

enum class MaterialColors(val key: String, val label: String) {
    Phone("phone", "phone_colors"),
    Album("album", "album_colors"),
}

/** Whether Material You draws light or dark: with the system, or pinned to one. */
enum class DarkMode(val key: String, val label: String) {
    System("system", "theme_mode_system"),
    Light("light", "theme_group_light"),
    Dark("dark", "theme_group_dark"),
}

/** The desktop's corners: small and even, where Material You rounds generously. */
private val KopuzShapes = Shapes(
    extraSmall = androidx.compose.foundation.shape.RoundedCornerShape(2.dp),
    small = androidx.compose.foundation.shape.RoundedCornerShape(4.dp),
    medium = androidx.compose.foundation.shape.RoundedCornerShape(6.dp),
    large = androidx.compose.foundation.shape.RoundedCornerShape(8.dp),
    extraLarge = androidx.compose.foundation.shape.RoundedCornerShape(12.dp),
    largeIncreased = androidx.compose.foundation.shape.RoundedCornerShape(10.dp),
    extraLargeIncreased = androidx.compose.foundation.shape.RoundedCornerShape(14.dp),
    extraExtraLarge = androidx.compose.foundation.shape.RoundedCornerShape(20.dp),
)

/** Give surfaces a stronger share of the cover hue while keeping distinct Material tone steps. */
internal fun artworkColors(seed: Color, dark: Boolean): ColorScheme {
    val scheme = dynamicColorScheme(seedColor = seed, isDark = dark)
    val color = Hct.fromInt(seed.toArgb())
    val palette = TonalPalette.fromHueAndChroma(color.hue, color.chroma.coerceIn(24.0, 38.0))
    fun tone(night: Int, day: Int) = Color(palette.tone(if (dark) night else day))
    val surface = tone(8, 95)
    return scheme.copy(
        background = surface,
        surface = surface,
        surfaceDim = tone(6, 86),
        surfaceBright = tone(24, 98),
        surfaceContainerLowest = tone(4, 99),
        surfaceContainerLow = tone(11, 93),
        surfaceContainer = tone(14, 91),
        surfaceContainerHigh = tone(18, 88),
        surfaceContainerHighest = tone(22, 85),
        surfaceVariant = tone(26, 83),
    )
}

/** Only collect artwork in album mode. A track change cancels any in-flight palette work. */
@OptIn(ExperimentalCoroutinesApi::class)
@Composable
private fun albumScheme(viewModel: KopuzViewModel, dark: Boolean): ColorScheme? {
    val schemes = remember(viewModel, dark) {
        viewModel.player.map { player -> player?.takeIf { it.hasRow() }?.row?.key }
            .distinctUntilChanged()
            .mapLatest { key ->
                if (key.isNullOrBlank()) return@mapLatest null
                val cover = viewModel.cover(Art.Track(key), hq = false) ?: return@mapLatest null
                withContext(Dispatchers.Default) {
                    cover.themeColorOrNull(maxColors = 64, sampleArea = 128 * 128)?.let { artworkColors(it, dark) }
                }
            }
    }
    return schemes.collectAsStateWithLifecycle(initialValue = null).value
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun KopuzTheme(view: ConfigView?, style: UiStyle, viewModel: KopuzViewModel, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val mode by UiStyles.mode.collectAsState()
    val dark = when (mode) {
        DarkMode.System -> isSystemInDarkTheme()
        DarkMode.Light -> false
        DarkMode.Dark -> true
    }
    val choice = if (style == UiStyle.Kopuz) resolveTheme(view) else ThemeChoice.System
    val colors by UiStyles.colors.collectAsStateWithLifecycle()
    val album = if (style == UiStyle.MaterialYou && colors == MaterialColors.Album) albumScheme(viewModel, dark) else null
    val configuration = androidx.compose.ui.platform.LocalConfiguration.current
    val (scheme, extra) = remember(choice, dark, configuration, album) {
        when (choice) {
            is ThemeChoice.Fixed -> choice.palette.colorScheme() to KopuzColors(
                progress = Color(choice.palette.progress),
                highlight = Color(choice.palette.highlight),
                accentSoft = Color(choice.palette.accentSoft),
            )
            ThemeChoice.System -> {
                val scheme = album ?: if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
                scheme to KopuzColors(progress = scheme.primary, highlight = scheme.tertiary, accentSoft = scheme.inversePrimary)
            }
        }
    }
    val reduceMotion = view?.config?.reduceAnimations == true
    val rendered = if (style == UiStyle.MaterialYou && colors == MaterialColors.Album && !reduceMotion) {
        androidx.compose.runtime.key(dark) {
            animateColorScheme(scheme, animationSpec = { androidx.compose.animation.core.tween(320) })
        }
    } else scheme
    CompositionLocalProvider(
        LocalKopuzColors provides extra,
        LocalUiStyle provides style,
        LocalReduceMotion provides reduceMotion,
        LocalShowRowImages provides (view?.config?.showRowImages != false),
    ) {
        MaterialExpressiveTheme(
            colorScheme = rendered,
            motionScheme = if (style == UiStyle.Kopuz) MotionScheme.standard() else MotionScheme.expressive(),
            shapes = if (style == UiStyle.Kopuz) KopuzShapes else Shapes(),
            content = content,
        )
    }
}
