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
import androidx.compose.material.icons.rounded.Check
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
    if (kopuzLook()) {
        val flat = ListItemDefaults.segmentedShapes(0, 1)
        KopuzCard(title, rows.mapIndexed { index, row -> @Composable { key(index) { row(flat) } } })
        return
    }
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

/**
 * One row of a [SettingsGroup]: Material's segmented item, or the Kopuz card's row. [selected] makes
 * it one of a set to pick from; [onClick] alone, a row that does something.
 */
@Composable
fun GroupItem(
    shapes: ListItemShapes,
    onClick: (() -> Unit)? = null,
    selected: Boolean? = null,
    enabled: Boolean = true,
    colors: ListItemColors = groupColors(),
    leadingContent: (@Composable () -> Unit)? = null,
    trailingContent: (@Composable () -> Unit)? = null,
    supportingContent: (@Composable () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    when {
        kopuzLook() -> KopuzRow(content, supportingContent, leadingContent, trailingContent, selected == true, enabled, onClick = onClick)
        selected != null -> SegmentedListItem(
            selected = selected, onClick = onClick ?: {}, shapes = shapes, enabled = enabled, colors = colors,
            leadingContent = leadingContent, trailingContent = trailingContent, supportingContent = supportingContent, content = content,
        )
        onClick != null -> SegmentedListItem(
            onClick = onClick, shapes = shapes, enabled = enabled, colors = colors,
            leadingContent = leadingContent, trailingContent = trailingContent, supportingContent = supportingContent, content = content,
        )
        else -> SegmentedListItem(
            shapes = shapes, enabled = enabled, colors = colors,
            leadingContent = leadingContent, trailingContent = trailingContent, supportingContent = supportingContent, content = content,
        )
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
    GroupItem(
        shapes, onClick = onClick, enabled = enabled,
        leadingContent = leading, trailingContent = trailing, supportingContent = detail?.let { { Text(it) } },
    ) { Text(title) }
}

/** A row that opens another page. */
fun SettingsRows.link(title: String, icon: ImageVector, onClick: () -> Unit) =
    entry(title, leading = { Icon(icon, null) }, trailing = { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) }, onClick = onClick)

/** A switch row; the whole row toggles. */
fun SettingsRows.toggle(title: String, checked: Boolean, detail: String? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) = row { shapes ->
    if (kopuzLook()) {
        KopuzRow(
            headline = { Text(title) },
            supporting = detail?.let { { Text(it) } },
            trailing = { KopuzSwitch(checked, enabled) },
            enabled = enabled,
            toggle = checked,
            onClick = { onChange(!checked) },
        )
        return@row
    }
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
    if (kopuzLook()) {
        KopuzRow(
            headline = { Text(title) },
            supporting = detail?.let { { Text(it) } },
            leading = leading,
            trailing = if (selected) { { Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary) } } else null,
            selected = selected,
            enabled = enabled,
            onClick = onPick,
        )
        return@row
    }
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
    if (kopuzLook()) {
        KopuzCell(content)
        return@row
    }
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shapes.shape)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        content = content,
    )
}
