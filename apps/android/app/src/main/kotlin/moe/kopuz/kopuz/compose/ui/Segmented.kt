@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItemColors
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ListItemShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp

/** The rows of one settings group, collected first so each can be drawn knowing its place. */
class SettingsRows internal constructor() {
    internal val rows = mutableListOf<@Composable (ListItemShapes) -> Unit>()

    /** A row drawn with the [ListItemShapes] its position in the group calls for. */
    fun row(content: @Composable (ListItemShapes) -> Unit) {
        rows += content
    }
}

/** Grouped rows on `surfaceContainer`, since the segmented default of `surface` vanishes on the page. */
@Composable
fun groupColors(): ListItemColors = ListItemDefaults.segmentedColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)

/** For switch rows: the switch shows the state, so the row keeps its container rather than lighting up. */
@Composable
fun toggleColors(): ListItemColors = MaterialTheme.colorScheme.surfaceContainer.let { container ->
    ListItemDefaults.segmentedColors(
        containerColor = container,
        selectedContainerColor = container,
        selectedContentColor = MaterialTheme.colorScheme.onSurface,
        selectedSupportingContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
        selectedTrailingContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/**
 * Material 3 Expressive's segmented list: rows split by thin gaps, the ends rounded and the middle
 * nearly square, each row morphing its corners as it is pressed or selected.
 */
@Composable
fun SettingsGroup(title: String? = null, build: SettingsRows.() -> Unit) {
    val rows = SettingsRows().apply(build).rows
    if (rows.isEmpty()) return
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
        title?.let {
            Text(
                it,
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(start = 16.dp, bottom = 8.dp, top = 8.dp),
            )
        }
        Column(verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
            rows.forEachIndexed { index, row ->
                key(index) { row(ListItemDefaults.segmentedShapes(index, rows.size)) }
            }
        }
    }
}

/** A plain row: tappable when [onClick] is given. */
fun SettingsRows.entry(
    title: String,
    detail: String? = null,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
    onClick: (() -> Unit)? = null,
) = row { shapes ->
    val supporting: (@Composable () -> Unit)? = detail?.let { { Text(it) } }
    if (onClick != null) {
        SegmentedListItem(
            onClick = onClick, shapes = shapes, enabled = enabled, colors = groupColors(),
            leadingContent = leading, trailingContent = trailing, supportingContent = supporting,
        ) { Text(title) }
    } else {
        SegmentedListItem(
            shapes = shapes, enabled = enabled, colors = groupColors(),
            leadingContent = leading, trailingContent = trailing, supportingContent = supporting,
        ) { Text(title) }
    }
}

/** A row that opens another page. */
fun SettingsRows.link(title: String, icon: ImageVector, onClick: () -> Unit) =
    entry(title, leading = { Icon(icon, null) }, trailing = { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) }, onClick = onClick)

/** A switch row; the whole row toggles. */
fun SettingsRows.toggle(title: String, checked: Boolean, detail: String? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) = row { shapes ->
    SegmentedListItem(
        checked = checked,
        onCheckedChange = onChange,
        shapes = shapes,
        enabled = enabled,
        colors = toggleColors(),
        supportingContent = detail?.let { { Text(it) } },
        trailingContent = { Switch(checked = checked, onCheckedChange = null, enabled = enabled) },
    ) { Text(title) }
}

/** One choice of several. */
fun SettingsRows.option(title: String, selected: Boolean, detail: String? = null, enabled: Boolean = true, leading: (@Composable () -> Unit)? = null, onPick: () -> Unit) = row { shapes ->
    SegmentedListItem(
        selected = selected,
        onClick = onPick,
        shapes = shapes,
        enabled = enabled,
        colors = groupColors(),
        supportingContent = detail?.let { { Text(it) } },
        leadingContent = leading ?: { RadioButton(selected = selected, onClick = null, enabled = enabled) },
        trailingContent = if (leading != null) { { RadioButton(selected = selected, onClick = null, enabled = enabled) } } else null,
    ) { Text(title) }
}

/** Free-form content in the group's container, for sliders and progress a list row cannot hold. */
fun SettingsRows.cell(content: @Composable ColumnScope.() -> Unit) = row { shapes ->
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shapes.shape)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        content = content,
    )
}
