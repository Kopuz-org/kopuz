@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.actOnIntegration
import moe.kopuz.kopuz.compose.renderPanel
import moe.kopuz.kopuz.compose.runPluginAction

/** The installed plugins' actions for [place], as menu entries; one that asks for input asks first. */
@Composable
fun PluginActionItems(
    viewModel: KopuzViewModel,
    place: K.ActionPlace,
    close: () -> Unit,
    target: (K.RunPluginActionRequest.Builder) -> K.RunPluginActionRequest.Builder,
) {
    val actions by produceState(emptyList<K.PluginAction>()) { value = viewModel.pluginActions() }
    var asking by remember { mutableStateOf<K.PluginAction?>(null) }
    actions.filter { place in it.placesList }.forEach { action ->
        DropdownMenuItem(text = { Text(action.label) }, onClick = {
            if (action.hasAsk()) {
                asking = action
            } else {
                close()
                viewModel.runPluginAction(target(request(action)).build())
            }
        })
    }
    asking?.let { action ->
        var input by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text(action.label) },
            text = { OutlinedTextField(input, { input = it }, label = { Text(action.ask) }, singleLine = true) },
            confirmButton = {
                TextButton(onClick = {
                    asking = null
                    close()
                    viewModel.runPluginAction(target(request(action).setInput(input)).build())
                }) { Text(t("continue")) }
            },
            dismissButton = { TextButton(onClick = { asking = null }) { Text(t("cancel")) } },
        )
    }
}

private fun request(action: K.PluginAction) = K.RunPluginActionRequest.newBuilder().setPlugin(action.plugin).setId(action.id)

/** Every plugin panel placed at [place], rendered for [target]. */
@Composable
fun PluginPanels(
    viewModel: KopuzViewModel,
    place: K.PanelPlace,
    actions: TrackActions,
    target: (K.RenderPluginPanelRequest.Builder) -> K.RenderPluginPanelRequest.Builder,
) {
    val panels by produceState(emptyList<K.PluginPanel>()) { value = viewModel.pluginPanels().filter { place in it.placesList } }
    Column {
        panels.forEach { panel ->
            var revision by remember(panel.id) { mutableIntStateOf(0) }
            val blocks by produceState(emptyList<K.PanelBlock>(), panel.id, revision) {
                value = viewModel.fetch { renderPanel(target(K.RenderPluginPanelRequest.newBuilder().setPlugin(panel.plugin).setId(panel.id)).build()) }.orEmpty()
            }
            if (blocks.isNotEmpty()) {
                SectionTitle(panel.title)
                blocks.forEach { block -> PanelBlockView(block, panel, viewModel, actions) { revision++ } }
            }
        }
    }
}

@Composable
private fun PanelBlockView(block: K.PanelBlock, panel: K.PluginPanel, viewModel: KopuzViewModel, actions: TrackActions, onRan: () -> Unit) {
    val scope = rememberCoroutineScope()
    when (block.kindCase) {
        K.PanelBlock.KindCase.HEADING -> Text(
            block.heading, style = MaterialTheme.typography.titleSmall,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
        )
        K.PanelBlock.KindCase.TEXT -> Text(
            block.text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        )
        K.PanelBlock.KindCase.TRACKS -> {
            val tracks by produceState(emptyList<K.TrackInfo>(), block.tracks.keysList) {
                value = viewModel.fetch { tracksByKeys(block.tracks.keysList) }.orEmpty()
            }
            tracks.indices.forEach { index -> TrackRow(tracks, index, false, false, viewModel::cover, actions) }
        }
        K.PanelBlock.KindCase.ACTION -> FilledTonalButton(shapes = ButtonDefaults.shapes(), 
            onClick = {
                scope.launch {
                    viewModel.attempt {
                        runPluginAction(K.RunPluginActionRequest.newBuilder().setPlugin(panel.plugin).setId(block.action.action).build())
                    }.onSuccess { message -> message?.let(viewModel::notify) }.onFailure(viewModel::failed)
                    onRan()
                }
            },
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        ) { Text(block.action.label) }
        else -> Unit
    }
}

/** An integration's live panel: status lines, meters, and the buttons, toggles, sliders and choices it offers. */
@Composable
fun IntegrationPanelView(panel: K.IntegrationPanel, viewModel: KopuzViewModel, onActed: () -> Unit) {
    val scope = rememberCoroutineScope()
    fun act(section: String, control: String, value: Float, text: String = "") {
        scope.launch {
            viewModel.attempt { actOnIntegration(panel.id, section, control, value, text) }.onFailure(viewModel::failed)
            onActed()
        }
    }
    Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(I18n.text(panel.name), style = MaterialTheme.typography.titleMedium)
            panel.sectionsList.forEach { section ->
                if (section.title.isNotBlank()) Text(section.title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                section.controlsList.forEach { control ->
                    when (control.kind.tag) {
                        K.PanelControlTag.PANEL_CONTROL_TAG_STATUS -> Row {
                            Text(control.label, Modifier.weight(1f))
                            Text(control.text, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        K.PanelControlTag.PANEL_CONTROL_TAG_METER -> Column {
                            Text(control.label, style = MaterialTheme.typography.bodySmall)
                            val span = (control.kind.max - control.kind.min).takeIf { it > 0f } ?: 1f
                            LinearProgressIndicator(progress = { ((control.value - control.kind.min) / span).coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                        }
                        K.PanelControlTag.PANEL_CONTROL_TAG_BUTTON -> FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = { act(section.key, control.key, 1f) }) { Text(control.label) }
                        K.PanelControlTag.PANEL_CONTROL_TAG_TOGGLE -> Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(control.label, Modifier.weight(1f))
                            Switch(checked = control.value > 0.5f, onCheckedChange = { act(section.key, control.key, if (it) 1f else 0f) })
                        }
                        K.PanelControlTag.PANEL_CONTROL_TAG_SLIDER -> Column {
                            var value by remember(control.value) { mutableFloatStateOf(control.value) }
                            Text("${control.label}: ${"%.1f".format(value)}", style = MaterialTheme.typography.bodySmall)
                            val range = control.kind.min..control.kind.max.coerceAtLeast(control.kind.min + 0.001f)
                            val steps = if (control.kind.step > 0f) ((range.endInclusive - range.start) / control.kind.step).toInt() - 1 else 0
                            Slider(
                                value = value.coerceIn(range), onValueChange = { value = it }, valueRange = range,
                                steps = steps.coerceIn(0, 200),
                                onValueChangeFinished = { act(section.key, control.key, value) },
                            )
                        }
                        K.PanelControlTag.PANEL_CONTROL_TAG_CHOICE -> Column {
                            Text(control.label, style = MaterialTheme.typography.bodySmall)
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                control.kind.optionsList.forEach { option ->
                                    FilterChip(
                                        selected = control.text == option.value,
                                        onClick = { act(section.key, control.key, 0f, option.value) },
                                        label = { Text(I18n.text(option.label)) },
                                    )
                                }
                            }
                        }
                        else -> Unit
                    }
                }
            }
        }
    }
}
