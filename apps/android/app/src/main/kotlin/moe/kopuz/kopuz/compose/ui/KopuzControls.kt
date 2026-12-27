@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.ButtonColors
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ButtonShapes
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material3.AlertDialog as M3AlertDialog
import androidx.compose.material3.Button as M3Button
import androidx.compose.material3.DropdownMenu as M3DropdownMenu
import androidx.compose.material3.DropdownMenuItem as M3DropdownMenuItem
import androidx.compose.material3.FilledTonalButton as M3FilledTonalButton
import androidx.compose.material3.OutlinedButton as M3OutlinedButton
import androidx.compose.material3.OutlinedTextField as M3OutlinedTextField
import androidx.compose.material3.TextButton as M3TextButton

/** The desktop's button corner, `rounded-md`. */
private val Corner = RoundedCornerShape(6.dp)

/** How a desktop button is filled: the accent, a wash, a raised wash under a ring, or bare text. */
private enum class Fill { Accent, Soft, Raised, Text }

@Composable
private fun KopuzButton(fill: Fill, onClick: () -> Unit, modifier: Modifier, enabled: Boolean, ink: Color?, content: @Composable RowScope.() -> Unit) {
    val press = remember { MutableInteractionSource() }
    val pressed by press.collectIsPressedAsState()
    val accent = MaterialTheme.colorScheme.primary
    val (background, text) = when (fill) {
        Fill.Accent -> (if (pressed) accent.copy(alpha = 0.85f) else accent) to MaterialTheme.colorScheme.onPrimary
        Fill.Soft -> wash(if (pressed) Wash.ACTIVE else Wash.HOVER) to MaterialTheme.colorScheme.onSurface
        Fill.Raised -> wash(if (pressed) Wash.HOVER else Wash.RAISED) to MaterialTheme.colorScheme.onSurface
        Fill.Text -> (ink ?: accent).let { (if (pressed) it.copy(alpha = Wash.HOVER) else Color.Transparent) to it }
    }
    Row(
        modifier
            .heightIn(min = 36.dp)
            .clip(Corner)
            .background(background)
            .then(if (fill == Fill.Raised) Modifier.border(1.dp, wash(Wash.BORDER), Corner) else Modifier)
            .clickable(press, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        CompositionLocalProvider(
            LocalContentColor provides if (enabled) text else text.copy(alpha = 0.4f),
            LocalTextStyle provides MaterialTheme.typography.labelLarge.copy(fontSize = 14.sp, fontWeight = FontWeight.SemiBold),
        ) { content() }
    }
}

/** The filled action: Material's button, or the desktop's accent button. */
@Composable
fun Button(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    shapes: ButtonShapes = ButtonDefaults.shapes(),
    content: @Composable RowScope.() -> Unit,
) {
    if (kopuzLook()) KopuzButton(Fill.Accent, onClick, modifier, enabled, null, content)
    else M3Button(onClick = onClick, shapes = shapes, modifier = modifier, enabled = enabled, content = content)
}

/** The secondary action: Material's tonal button, or the desktop's soft wash. */
@Composable
fun FilledTonalButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    shapes: ButtonShapes = ButtonDefaults.shapes(),
    content: @Composable RowScope.() -> Unit,
) {
    if (kopuzLook()) KopuzButton(Fill.Soft, onClick, modifier, enabled, null, content)
    else M3FilledTonalButton(onClick = onClick, shapes = shapes, modifier = modifier, enabled = enabled, content = content)
}

/** A lesser action: Material's outlined button, or the desktop's raised wash under a ring. */
@Composable
fun OutlinedButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    shapes: ButtonShapes = ButtonDefaults.shapes(),
    content: @Composable RowScope.() -> Unit,
) {
    if (kopuzLook()) KopuzButton(Fill.Raised, onClick, modifier, enabled, null, content)
    else M3OutlinedButton(onClick = onClick, shapes = shapes, modifier = modifier, enabled = enabled, content = content)
}

/** A text action: Material's text button, or the desktop's accent text that washes when pressed. */
@Composable
fun TextButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    shapes: ButtonShapes = ButtonDefaults.shapes(),
    colors: ButtonColors = ButtonDefaults.textButtonColors(),
    content: @Composable RowScope.() -> Unit,
) {
    if (kopuzLook()) KopuzButton(Fill.Text, onClick, modifier, enabled, colors.contentColor, content)
    else M3TextButton(onClick = onClick, shapes = shapes, modifier = modifier, enabled = enabled, colors = colors, content = content)
}

/** A dialog: the desktop's popover is a small-cornered panel under a hairline ring, flat rather than tinted. */
@Composable
fun AlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    dismissButton: (@Composable () -> Unit)? = null,
    title: (@Composable () -> Unit)? = null,
    text: (@Composable () -> Unit)? = null,
) {
    if (!kopuzLook()) {
        M3AlertDialog(onDismissRequest, confirmButton, modifier, dismissButton, title = title, text = text)
        return
    }
    val shape = RoundedCornerShape(12.dp)
    M3AlertDialog(
        onDismissRequest = onDismissRequest,
        confirmButton = confirmButton,
        modifier = modifier.border(1.dp, wash(0.11f), shape),
        dismissButton = dismissButton,
        title = title?.let {
            { CompositionLocalProvider(LocalTextStyle provides MaterialTheme.typography.titleMedium.copy(fontSize = 17.sp, fontWeight = FontWeight.SemiBold)) { it() } }
        },
        text = text,
        shape = shape,
        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        titleContentColor = MaterialTheme.colorScheme.onSurface,
        textContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
        tonalElevation = 0.dp,
    )
}

/** A menu: the desktop's popover, small-cornered under a hairline ring. */
@Composable
fun DropdownMenu(expanded: Boolean, onDismissRequest: () -> Unit, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    if (!kopuzLook()) {
        M3DropdownMenu(expanded = expanded, onDismissRequest = onDismissRequest, modifier = modifier, content = content)
        return
    }
    M3DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismissRequest,
        modifier = modifier,
        shape = RoundedCornerShape(8.dp),
        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 0.dp,
        border = androidx.compose.foundation.BorderStroke(1.dp, wash(Wash.BORDER)),
        content = content,
    )
}

/** One entry of a menu, in the desktop's smaller type with muted glyphs. */
@Composable
fun DropdownMenuItem(
    text: @Composable () -> Unit,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    leadingIcon: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
) {
    if (!kopuzLook()) {
        M3DropdownMenuItem(text = text, onClick = onClick, modifier = modifier, leadingIcon = leadingIcon, trailingIcon = trailingIcon, enabled = enabled)
        return
    }
    M3DropdownMenuItem(
        text = { CompositionLocalProvider(LocalTextStyle provides MaterialTheme.typography.bodyMedium.copy(fontSize = 14.sp)) { text() } },
        onClick = onClick,
        modifier = modifier,
        leadingIcon = leadingIcon,
        trailingIcon = trailingIcon,
        enabled = enabled,
        colors = MenuDefaults.itemColors(
            textColor = MaterialTheme.colorScheme.onSurface,
            leadingIconColor = MaterialTheme.colorScheme.onSurfaceVariant,
            trailingIconColor = MaterialTheme.colorScheme.onSurfaceVariant,
        ),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 14.dp),
    )
}

/** A text field: Material's outlined field, or the desktop's input, a faint wash under a hairline that the accent lights on focus. */
@Composable
fun OutlinedTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    readOnly: Boolean = false,
    label: (@Composable () -> Unit)? = null,
    placeholder: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
    supportingText: (@Composable () -> Unit)? = null,
    isError: Boolean = false,
    enabled: Boolean = true,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    singleLine: Boolean = false,
    minLines: Int = 1,
) {
    val kopuz = kopuzLook()
    M3OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier,
        enabled = enabled,
        readOnly = readOnly,
        label = label,
        placeholder = placeholder,
        trailingIcon = trailingIcon,
        supportingText = supportingText,
        isError = isError,
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
        singleLine = singleLine,
        minLines = minLines,
        shape = if (kopuz) Corner else OutlinedTextFieldDefaults.shape,
        colors = if (kopuz) {
            OutlinedTextFieldDefaults.colors(
                unfocusedContainerColor = wash(Wash.RAISED),
                focusedContainerColor = wash(Wash.RAISED),
                unfocusedBorderColor = wash(Wash.BORDER),
                focusedBorderColor = MaterialTheme.colorScheme.primary,
            )
        } else {
            OutlinedTextFieldDefaults.colors()
        },
    )
}

@Composable
private fun KopuzChip(selected: Boolean, onClick: () -> Unit, enabled: Boolean, leading: (@Composable () -> Unit)?, label: @Composable () -> Unit, selectable: Boolean = false) {
    val press = remember { MutableInteractionSource() }
    val pressed by press.collectIsPressedAsState()
    val fill = when {
        selected -> wash(0.15f)
        pressed -> wash(Wash.RAISED)
        else -> Color.Transparent
    }
    Row(
        Modifier
            .heightIn(min = 32.dp)
            .clip(Corner)
            .background(fill)
            .border(1.dp, wash(if (selected) Wash.ACTIVE else Wash.BORDER), Corner)
            .then(if (selectable) Modifier.semantics { this.selected = selected } else Modifier)
            .clickable(press, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        val ink = if (selected) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant
        CompositionLocalProvider(
            LocalContentColor provides if (enabled) ink else ink.copy(alpha = 0.4f),
            LocalTextStyle provides MaterialTheme.typography.labelLarge.copy(fontSize = 13.sp, fontWeight = FontWeight.Medium),
        ) {
            leading?.let { androidx.compose.foundation.layout.Box(Modifier.size(16.dp), contentAlignment = Alignment.Center) { it() } }
            label()
        }
    }
}

/** A filter: Material's filter chip, or the desktop's pick button, washed while picked. */
@Composable
fun FilterChip(selected: Boolean, onClick: () -> Unit, label: @Composable () -> Unit, enabled: Boolean = true) {
    if (kopuzLook()) KopuzChip(selected, onClick, enabled, null, label, selectable = true)
    else androidx.compose.material3.FilterChip(selected = selected, onClick = onClick, label = label, enabled = enabled)
}

/** A shortcut: Material's assist chip, or the desktop's ringed pick button. */
@Composable
fun AssistChip(onClick: () -> Unit, label: @Composable () -> Unit, leadingIcon: (@Composable () -> Unit)? = null, enabled: Boolean = true) {
    if (kopuzLook()) KopuzChip(false, onClick, enabled, leadingIcon, label)
    else androidx.compose.material3.AssistChip(onClick = onClick, label = label, leadingIcon = leadingIcon, enabled = enabled)
}

/** A panel: Material's tonal card, or the desktop's hairline-ringed panel. */
@Composable
fun Card(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    if (!kopuzLook()) {
        androidx.compose.material3.Card(modifier, content = content)
        return
    }
    val shape = RoundedCornerShape(12.dp)
    androidx.compose.foundation.layout.Column(
        modifier.clip(shape).background(MaterialTheme.colorScheme.surfaceContainerLow).border(1.dp, wash(0.11f), shape),
        content = content,
    )
}

/** A search field: Material's search input, or the desktop's slim input with its glyph inside. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun SearchField(
    query: String,
    onQueryChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
) {
    if (!kopuzLook()) {
        // InputField on its own: the state-based SearchBar wrapper disables the soft keyboard
        // while collapsed, so a field that never expands could not type.
        var expanded by remember { mutableStateOf(false) }
        androidx.compose.material3.SearchBarDefaults.InputField(
            query = query,
            onQueryChange = onQueryChange,
            onSearch = { },
            expanded = expanded,
            onExpandedChange = { expanded = it },
            placeholder = { androidx.compose.material3.Text(placeholder) },
            leadingIcon = { androidx.compose.material3.Icon(Icons.Rounded.Search, null) },
            modifier = (if (focusRequester != null) modifier.focusRequester(focusRequester) else modifier)
                .onFocusChanged { if (!it.isFocused) expanded = false },
        )
        return
    }
    val shape = RoundedCornerShape(8.dp)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        modifier
            .heightIn(min = 44.dp)
            .clip(shape)
            .background(wash(Wash.RAISED))
            .border(1.dp, wash(Wash.BORDER), shape)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        androidx.compose.material3.Icon(Icons.Rounded.Search, null, Modifier.size(18.dp), tint = muted)
        val style = MaterialTheme.typography.bodyMedium.copy(fontSize = 14.sp, color = MaterialTheme.colorScheme.onSurface)
        androidx.compose.foundation.text.BasicTextField(
            value = query,
            onValueChange = onQueryChange,
            singleLine = true,
            textStyle = style,
            cursorBrush = androidx.compose.ui.graphics.SolidColor(MaterialTheme.colorScheme.primary),
            modifier = Modifier.weight(1f).then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier),
            decorationBox = { field ->
                androidx.compose.foundation.layout.Box(contentAlignment = Alignment.CenterStart) {
                    if (query.isEmpty()) androidx.compose.material3.Text(placeholder, style = style.copy(color = muted))
                    field()
                }
            },
        )
        if (query.isNotEmpty()) {
            QuietButton(Icons.Rounded.Close, t("clear"), onClick = { onQueryChange("") }, size = 32.dp, glyph = 18.dp)
        }
    }
}
