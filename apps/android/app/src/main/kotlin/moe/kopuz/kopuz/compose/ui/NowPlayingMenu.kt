@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.foundation.clickable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.externalDevices
import moe.kopuz.kopuz.compose.selectDevice
import moe.kopuz.kopuz.compose.setSpeed
import moe.kopuz.kopuz.compose.setVersion
import moe.kopuz.kopuz.compose.stop

private enum class Sheet { Speed, Devices, Panels }

/** Now Playing's overflow: speed, output device, song or video, stop, plugin panels, and the track's own menu. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NowPlayingMenu(viewModel: KopuzViewModel, track: K.TrackInfo, player: K.PlayerState?, actions: TrackActions?) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val source = sources.firstOrNull { it.active }
    var menu by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<Sheet?>(null) }
    val panels by produceState(emptyList<K.PluginPanel>()) {
        value = viewModel.pluginPanels().filter { K.PanelPlace.PANEL_PLACE_NOW_PLAYING in it.placesList }
    }
    Box {
        if (kopuzLook()) {
            QuietButton(Icons.Rounded.MoreVert, t("more_options"), onClick = { menu = true }, tone = Tone.Scrim)
        } else {
            FilledTonalIconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            val close = { menu = false }
            DropdownMenuItem(text = { Text(t("playback_speed")) }, leadingIcon = { Icon(Icons.Rounded.Speed, null) }, onClick = {
                close()
                sheet = Sheet.Speed
            })
            if (capabilities.externalDevices && source != null) {
                DropdownMenuItem(text = { Text(t("output_device")) }, leadingIcon = { Icon(Icons.Rounded.Cast, null) }, onClick = {
                    close()
                    sheet = Sheet.Devices
                })
            }
            if (track.hasCounterpart()) {
                val target = track.counterpart.version
                DropdownMenuItem(
                    text = { Text(t(if (target == K.TrackVersion.TRACK_VERSION_VIDEO) "track_version_video" else "track_version_song")) },
                    leadingIcon = { Icon(Icons.Rounded.SwapHoriz, null) },
                    onClick = {
                        close()
                        viewModel.command { setVersion(target) }
                    },
                )
            }
            if (panels.isNotEmpty()) {
                DropdownMenuItem(text = { Text(t("plugins")) }, leadingIcon = { Icon(Icons.Rounded.Extension, null) }, onClick = {
                    close()
                    sheet = Sheet.Panels
                })
            }
            DropdownMenuItem(text = { Text(t("stop")) }, leadingIcon = { Icon(Icons.Rounded.Stop, null) }, onClick = {
                close()
                viewModel.command { stop() }
            })
            actions?.more?.invoke(track, close)
        }
    }
    when (sheet) {
        Sheet.Speed -> SpeedDialog(player?.speed?.takeIf { it > 0f } ?: 1f, onDismiss = { sheet = null }) { speed ->
            viewModel.command { setSpeed(speed) }
        }
        Sheet.Devices -> ModalBottomSheet(onDismissRequest = { sheet = null }) {
            val id = source?.id.orEmpty()
            val devices by produceState(emptyList<K.ExternalDevice>(), id) { value = viewModel.fetch { externalDevices(id) }.orEmpty() }
            Column(Modifier.padding(bottom = 24.dp)) {
                SectionTitle(t("output_device"))
                ListItem(
                    modifier = Modifier.clickable {
                        sheet = null
                        viewModel.command { selectDevice(id, null) }
                    },
                    headlineContent = { Text(t("source_on_this_device")) },
                    leadingContent = { Icon(Icons.Rounded.Speaker, null) },
                    trailingContent = { if (devices.none { it.active }) Icon(Icons.Rounded.Check, null) },
                )
                devices.forEach { device ->
                    ListItem(
                        modifier = Modifier.clickable {
                            sheet = null
                            viewModel.command { selectDevice(id, device.id) }
                        },
                        headlineContent = { Text(device.name) },
                        supportingContent = { Text(device.kind) },
                        leadingContent = { Icon(Icons.Rounded.Cast, null) },
                        trailingContent = { if (device.active) Icon(Icons.Rounded.Check, null) },
                    )
                }
            }
        }
        Sheet.Panels -> ModalBottomSheet(onDismissRequest = { sheet = null }) {
            LazyColumn(Modifier.padding(bottom = 24.dp)) {
                item {
                    PluginPanels(viewModel, K.PanelPlace.PANEL_PLACE_NOW_PLAYING, actions ?: return@item) { it.setTrackKey(track.key) }
                }
            }
        }
        null -> Unit
    }
}

@Composable
private fun SpeedDialog(initial: Float, onDismiss: () -> Unit, onSet: (Float) -> Unit) {
    var speed by remember { mutableFloatStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("playback_speed")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("%.2f×".format(speed), style = MaterialTheme.typography.headlineSmall)
                Slider(value = speed, onValueChange = { speed = (it * 20).toInt() / 20f }, valueRange = 0.5f..2f, steps = 29, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                onSet(speed)
            }) { Text(t("save")) }
        },
        dismissButton = {
            TextButton(onClick = {
                onDismiss()
                onSet(1f)
            }) { Text(t("reset_home")) }
        },
    )
}
