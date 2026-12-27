package moe.kopuz.kopuz.compose.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.TopAppBarScrollBehavior
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The desktop app's washes: its text color laid over the page at these strengths, in place of tonal surfaces. */
object Wash {
    const val RAISED = 0.05f
    const val HOVER = 0.10f
    const val ACTIVE = 0.20f
    const val BORDER = 0.10f
    const val BORDER_SOFT = 0.05f
    const val SCRIM = 0.40f
    const val SELECTION = 0.14f
    const val PILL = 0.18f
    const val SUBTLE = 0.45f
}

@Composable
fun wash(alpha: Float): Color = MaterialTheme.colorScheme.onSurface.copy(alpha = alpha)

@Composable
fun shade(alpha: Float): Color = MaterialTheme.colorScheme.background.copy(alpha = alpha)

/** A hairline along the top or bottom edge, as the desktop's `border_t_1` / `border_b_1` draw. */
fun Modifier.hairline(color: Color, top: Boolean): Modifier = drawBehind {
    val y = if (top) 0f else size.height - 1.dp.toPx() / 2
    drawLine(color, Offset(0f, y), Offset(size.width, y), 1.dp.toPx())
}

/** A hairline down the right edge, where the rail meets the page. */
fun Modifier.edge(color: Color): Modifier = drawBehind {
    val x = size.width - 1.dp.toPx() / 2
    drawLine(color, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx())
}

/** How a [QuietButton] is filled: bare, the scrim that sits over covers, or the soft wash beside a hero title. */
enum class Tone { Quiet, Scrim, Soft }

/**
 * The desktop's icon button: no fill until pressed, a muted glyph that turns accent while lit, and
 * a dot under a lit toggle so the state never rests on color alone.
 */
@Composable
fun QuietButton(
    icon: ImageVector,
    description: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 48.dp,
    glyph: Dp = 24.dp,
    lit: Boolean = false,
    dot: Boolean = lit,
    tone: Tone = Tone.Quiet,
    ink: Color? = null,
    enabled: Boolean = true,
    toggleable: Boolean = false,
) {
    val press = remember { MutableInteractionSource() }
    val pressed by press.collectIsPressedAsState()
    val accent = MaterialTheme.colorScheme.primary
    val rest = ink ?: when (tone) {
        Tone.Quiet -> MaterialTheme.colorScheme.onSurfaceVariant
        Tone.Scrim -> wash(0.9f)
        Tone.Soft -> wash(0.7f)
    }
    val glyphInk by animateColorAsState(
        when {
            lit -> accent
            pressed -> MaterialTheme.colorScheme.onSurface
            else -> rest
        },
        label = "glyph",
    )
    val fill = when (tone) {
        Tone.Quiet -> if (pressed) wash(Wash.HOVER) else Color.Transparent
        Tone.Scrim -> shade(if (pressed) 0.6f else 0.4f)
        Tone.Soft -> wash(if (pressed) 0.15f else Wash.HOVER)
    }
    val shape = RoundedCornerShape(size / 4)
    val action = if (toggleable) {
        Modifier.toggleable(
            value = lit,
            interactionSource = press,
            indication = null,
            enabled = enabled,
            role = Role.Switch,
            onValueChange = { onClick() },
        )
    } else {
        Modifier.clickable(press, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
    }
    Box(
        modifier
            .size(size)
            .clip(shape)
            .background(fill)
            .then(if (tone == Tone.Scrim) Modifier.border(1.dp, wash(Wash.BORDER), shape) else Modifier)
            .then(action),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, description, Modifier.size(glyph), tint = if (enabled) glyphInk else glyphInk.copy(alpha = 0.4f))
        if (lit && dot) {
            Box(Modifier.align(Alignment.BottomCenter).offset(y = (-3).dp).size(4.dp).clip(CircleShape).background(glyphInk))
        }
    }
}

/** One destination of the tab bar or rail. */
class NavEntry(val label: String, val icon: ImageVector, val selected: Boolean, val onClick: () -> Unit)

/** The pill behind a destination's glyph: tinted with the accent while it is the page showing. */
@Composable
private fun TabPill(entry: NavEntry, press: MutableInteractionSource) {
    val pressed by press.collectIsPressedAsState()
    val accent = MaterialTheme.colorScheme.primary
    val fill = when {
        entry.selected && pressed -> accent.copy(alpha = 0.3f)
        entry.selected -> accent.copy(alpha = Wash.PILL)
        pressed -> wash(Wash.HOVER)
        else -> Color.Transparent
    }
    Box(Modifier.size(56.dp, 28.dp).clip(CircleShape).background(fill), contentAlignment = Alignment.Center) {
        Icon(entry.icon, null, Modifier.size(22.dp), tint = if (entry.selected) accent else wash(Wash.SUBTLE))
    }
}

@Composable
private fun TabLabel(entry: NavEntry, modifier: Modifier = Modifier, size: Int = 12) {
    Text(
        entry.label,
        modifier = modifier,
        fontSize = size.sp,
        fontWeight = if (entry.selected) FontWeight.SemiBold else FontWeight.Normal,
        color = if (entry.selected) MaterialTheme.colorScheme.onSurface else wash(Wash.SUBTLE),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** The phone's tab bar: a scrim over the page under a hairline, each tab a pill over its label. */
@Composable
fun KopuzTabBar(entries: List<NavEntry>) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.background)
            .hairline(wash(Wash.BORDER_SOFT), top = true)
            .windowInsetsPadding(WindowInsets.navigationBars)
            .height(64.dp),
    ) {
        entries.forEach { entry ->
            val press = remember { MutableInteractionSource() }
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .semantics { selected = entry.selected }
                    .clickable(press, indication = null, role = Role.Tab, onClick = entry.onClick),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
            ) {
                TabPill(entry, press)
                TabLabel(entry)
            }
        }
    }
}

/** The tablet's rail: the tab bar's pills stacked, their labels beside them once there is room. */
@Composable
fun KopuzRail(entries: List<NavEntry>, wide: Boolean) {
    Column(
        Modifier
            .fillMaxHeight()
            .width(if (wide) 220.dp else 80.dp)
            .background(MaterialTheme.colorScheme.background)
            .edge(wash(Wash.BORDER_SOFT))
            .windowInsetsPadding(WindowInsets.statusBars)
            .padding(vertical = 8.dp),
    ) {
        entries.forEach { entry ->
            val press = remember { MutableInteractionSource() }
            if (wide) {
                val pressed by press.collectIsPressedAsState()
                Row(
                    Modifier
                        .fillMaxWidth()
                        .height(56.dp)
                        .padding(horizontal = 8.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(if (pressed) wash(Wash.HOVER) else Color.Transparent)
                        .semantics { selected = entry.selected }
                        .clickable(press, indication = null, role = Role.Tab, onClick = entry.onClick)
                        .padding(horizontal = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    TabPill(entry, press)
                    TabLabel(entry, Modifier.weight(1f), size = 14)
                }
            } else {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .height(72.dp)
                        .semantics { selected = entry.selected }
                        .clickable(press, indication = null, role = Role.Tab, onClick = entry.onClick),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
                ) {
                    TabPill(entry, press)
                    TabLabel(entry)
                }
            }
        }
    }
}

/** The desktop's page header: a slim bar under a hairline, its title bold rather than large. */
@Composable
fun KopuzHeader(
    title: @Composable () -> Unit,
    subtitle: (@Composable () -> Unit)? = null,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.background)
            .hairline(wash(Wash.BORDER_SOFT), top = false)
            .windowInsetsPadding(WindowInsets.statusBars)
            .heightIn(min = 52.dp)
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
            navigationIcon()
            Column(Modifier.weight(1f).padding(start = 12.dp, end = 4.dp)) {
                CompositionLocalProvider(
                    LocalContentColor provides MaterialTheme.colorScheme.onSurface,
                ) {
                    CompositionLocalProvider(
                        LocalTextStyle provides MaterialTheme.typography.titleMedium.copy(fontSize = 18.sp, fontWeight = FontWeight.SemiBold),
                    ) { title() }
                }
                subtitle?.let {
                    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurfaceVariant) {
                        CompositionLocalProvider(LocalTextStyle provides LocalTextStyle.current.merge(MaterialTheme.typography.bodySmall)) { it() }
                    }
                }
            }
            CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurfaceVariant) {
                Row(verticalAlignment = Alignment.CenterVertically, content = actions)
            }
        }
    }
}

/** The desktop's switch: a 40 by 24 track, the accent when on, and an 18dp thumb sliding across it. */
@Composable
fun KopuzSwitch(checked: Boolean, enabled: Boolean = true) {
    val thumb by animateDpAsState(if (checked) 19.dp else 3.dp, label = "thumb")
    val track by animateColorAsState(if (checked) MaterialTheme.colorScheme.primary else wash(Wash.ACTIVE), label = "track")
    Box(
        Modifier
            .size(40.dp, 24.dp)
            .clip(CircleShape)
            .background(if (enabled) track else track.copy(alpha = track.alpha * 0.5f))
            .border(1.dp, wash(Wash.BORDER_SOFT), CircleShape),
    ) {
        Box(
            Modifier
                .align(Alignment.CenterStart)
                .offset(x = thumb)
                .size(18.dp)
                .clip(CircleShape)
                .background(if (checked) MaterialTheme.colorScheme.onPrimary else Color.White),
        )
    }
}

/** A settings card: a hairline-bordered panel with a quiet heading band and striped, divided rows. */
@Composable
fun KopuzCard(title: String?, rows: List<@Composable () -> Unit>) {
    val shape = RoundedCornerShape(12.dp)
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(shape)
                .background(MaterialTheme.colorScheme.surfaceContainerLow)
                .border(1.dp, wash(0.11f), shape),
        ) {
            title?.let {
                Text(
                    it,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = wash(0.65f),
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(shade(0.58f))
                        .hairline(wash(0.07f), top = false)
                        .padding(horizontal = 20.dp, vertical = 12.dp),
                )
            }
            val divider = wash(0.07f)
            val stripe = wash(0.025f)
            rows.forEachIndexed { index, row ->
                Box(
                    Modifier
                        .fillMaxWidth()
                        .background(if (index % 2 == 1) stripe else Color.Transparent)
                        .then(if (index < rows.lastIndex) Modifier.hairline(divider, top = false) else Modifier),
                ) { row() }
            }
        }
    }
}

/** A settings row in the card: headline and supporting text on the left, the control on the right. */
@Composable
fun KopuzRow(
    headline: @Composable () -> Unit,
    supporting: (@Composable () -> Unit)? = null,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    selected: Boolean = false,
    enabled: Boolean = true,
    toggle: Boolean? = null,
    onClick: (() -> Unit)? = null,
) {
    val press = remember { MutableInteractionSource() }
    val pressed by press.collectIsPressedAsState()
    val fill = when {
        pressed -> wash(Wash.HOVER)
        selected -> MaterialTheme.colorScheme.primary.copy(alpha = Wash.SELECTION)
        else -> Color.Transparent
    }
    val alpha = if (enabled) 1f else 0.5f
    val muted = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = alpha)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .background(fill)
            .then(
                if (onClick == null) {
                    Modifier
                } else if (toggle != null) {
                    Modifier.toggleable(
                        value = toggle,
                        interactionSource = press,
                        indication = null,
                        enabled = enabled,
                        role = Role.Switch,
                        onValueChange = { onClick() },
                    )
                } else {
                    Modifier.clickable(press, indication = null, enabled = enabled, onClick = onClick)
                },
            )
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        leading?.let { CompositionLocalProvider(LocalContentColor provides muted) { it() } }
        Column(Modifier.weight(1f)) {
            CompositionLocalProvider(
                LocalContentColor provides (if (selected) MaterialTheme.colorScheme.primary else wash(0.9f)).copy(alpha = alpha),
            ) {
                CompositionLocalProvider(LocalTextStyle provides LocalTextStyle.current.merge(MaterialTheme.typography.bodyMedium.copy(fontSize = 14.sp, fontWeight = FontWeight.Medium))) { headline() }
            }
            supporting?.let {
                CompositionLocalProvider(LocalContentColor provides muted) {
                    CompositionLocalProvider(LocalTextStyle provides LocalTextStyle.current.merge(MaterialTheme.typography.bodySmall.copy(fontSize = 12.sp))) { it() }
                }
            }
        }
        trailing?.let { CompositionLocalProvider(LocalContentColor provides muted) { it() } }
    }
}

/** Free-form content in a card, padded as a row is. */
@Composable
fun KopuzCell(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), content = content)
}

/** Scroll behavior for a page with a [PageBar]: collapsing in Material You, none for Kopuz's fixed header. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun pageScrollBehavior(): TopAppBarScrollBehavior? =
    if (kopuzLook()) null else TopAppBarDefaults.exitUntilCollapsedScrollBehavior()

/** Attaches [scrollBehavior]'s nested scroll connection when present; no-op for fixed headers. */
@OptIn(ExperimentalMaterial3Api::class)
fun Modifier.pageNestedScroll(scrollBehavior: TopAppBarScrollBehavior?): Modifier =
    if (scrollBehavior != null) nestedScroll(scrollBehavior.nestedScrollConnection) else this

/** A page's top bar: Material's large flexible bar, or the desktop's slim header in the Kopuz style. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
fun PageBar(
    title: @Composable () -> Unit,
    subtitle: (@Composable () -> Unit)? = null,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    scrollBehavior: TopAppBarScrollBehavior? = null,
    large: Boolean = true,
) {
    when {
        kopuzLook() -> {
            // A TopAppBarState starts with heightOffsetLimit = -Float.MAX_VALUE until a Material top bar
            // measures itself; zeroing it here ensures a caller-supplied scrollBehavior never swallows scrolls.
            if (scrollBehavior != null) {
                SideEffect {
                    scrollBehavior.state.heightOffsetLimit = 0f
                    scrollBehavior.state.heightOffset = 0f
                }
            }
            KopuzHeader(title, subtitle, navigationIcon, actions)
        }
        large -> LargeFlexibleTopAppBar(
            title = title, subtitle = subtitle, navigationIcon = navigationIcon, actions = actions, scrollBehavior = scrollBehavior,
        )
        else -> TopAppBar(title = title, navigationIcon = navigationIcon, actions = actions, scrollBehavior = scrollBehavior)
    }
}
