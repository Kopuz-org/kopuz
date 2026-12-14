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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField as MaterialTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.ListItemDefaults
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.foundation.clickable
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.Sleep
import moe.kopuz.kopuz.compose.externalDevices
import moe.kopuz.kopuz.compose.pairDevice
import moe.kopuz.kopuz.compose.selectDevice
import moe.kopuz.kopuz.compose.setSpeed
import moe.kopuz.kopuz.compose.stop

private enum class Sheet { Speed, Sleep, Devices, Panels }

private val SLEEP_MINUTES = listOf(5, 15, 30, 45, 60)

@Composable
internal fun SleepTimerButton(viewModel: KopuzViewModel) {
    val show by viewModel.showSleepTimer.enabled.collectAsStateWithLifecycle()
    val sleep by viewModel.sleep.collectAsStateWithLifecycle()
    var open by remember { mutableStateOf(false) }
    if (show || sleep != null) {
        val label = if (sleep == null) t("sleep_timer") else t("sleep_timer") + ", " + t("enabled")
        if (kopuzLook()) {
            QuietButton(Icons.Rounded.Bedtime, label, onClick = { open = true }, glyph = 20.dp, tone = Tone.Soft, lit = sleep != null)
        } else {
            FilledTonalIconButton(shapes = IconButtonDefaults.shapes(), onClick = { open = true }) {
                val tint = if (sleep != null) MaterialTheme.colorScheme.primary else LocalContentColor.current
                Icon(Icons.Rounded.Bedtime, label, tint = tint)
            }
        }
    }
    if (open) SleepTimerSheet(viewModel, sleep) { open = false }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SleepTimerSheet(viewModel: KopuzViewModel, sleep: Sleep?, onDismiss: () -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(bottom = 24.dp)) {
            SectionTitle(t("sleep_timer"))
            fun choose(minutes: Int?, endOfTrack: Boolean = false) {
                onDismiss()
                viewModel.setSleep(minutes, endOfTrack)
            }
            SleepChoice(t("sleep_timer_off"), sleep == null) { choose(null) }
            SLEEP_MINUTES.forEach { minutes ->
                SleepChoice(t("sleep_timer_minutes", "count" to minutes), false) { choose(minutes) }
            }
            SleepChoice(t("sleep_timer_end_of_track"), sleep is Sleep.EndOfTrack) { choose(null, endOfTrack = true) }
        }
    }
}

/** Now Playing's overflow: track actions, speed, sleep timer, output device, stop, plugin panels, and the track's own menu. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NowPlayingMenu(
    viewModel: KopuzViewModel,
    track: K.TrackInfo,
    player: K.PlayerState?,
    actions: TrackActions?,
    onClose: () -> Unit = {},
) {
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val source = sources.firstOrNull { it.active }
    var menu by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<Sheet?>(null) }
    val context = androidx.compose.ui.platform.LocalContext.current
    val sleep by viewModel.sleep.collectAsStateWithLifecycle()
    val panels by produceState(emptyList<K.PluginPanel>()) {
        value = viewModel.pluginPanels().filter { K.PanelPlace.PANEL_PLACE_NOW_PLAYING in it.placesList }
    }
    val artists = remember(track) { creditedArtists(track) }
    Box {
        if (kopuzLook()) {
            QuietButton(Icons.Rounded.MoreVert, t("more_options"), onClick = { menu = true }, tone = Tone.Scrim)
        } else {
            FilledTonalIconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("more_options")) }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            val close = { menu = false }
            val hasTopActions = actions != null && (
                actions.addToPlaylist != null ||
                    actions.startRadio != null ||
                    (actions.download != null && !track.offline) ||
                    (actions.openAlbum != null && track.albumId.isNotBlank()) ||
                    (actions.openArtist != null && artists.isNotEmpty())
                )
            actions?.addToPlaylist?.let { add ->
                DropdownMenuItem(text = { Text(t("add_to_playlist")) }, leadingIcon = { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null) }, onClick = {
                    close()
                    add(track)
                })
            }
            actions?.startRadio?.let { radio ->
                DropdownMenuItem(text = { Text(t("start_radio")) }, leadingIcon = { Icon(Icons.Rounded.Radio, null) }, onClick = {
                    close()
                    radio(track)
                })
            }
            actions?.download?.takeIf { !track.offline }?.let { download ->
                DropdownMenuItem(text = { Text(t("download_offline")) }, leadingIcon = { Icon(Icons.Rounded.Download, null) }, onClick = {
                    close()
                    download(track)
                })
            }
            if (actions?.openAlbum != null && track.albumId.isNotBlank()) {
                DropdownMenuItem(text = { Text(t("go_to_album")) }, leadingIcon = { Icon(Icons.Rounded.Album, null) }, onClick = {
                    close()
                    onClose()
                    actions.openAlbum.invoke(track)
                })
            }
            if (actions?.openArtist != null && artists.isNotEmpty()) {
                DropdownMenuItem(text = { Text(t("go_to_artist")) }, leadingIcon = { Icon(Icons.Rounded.Person, null) }, onClick = {
                    close()
                    if (artists.size == 1) onClose()
                    actions.openArtist.invoke(track)
                })
            }
            if (hasTopActions) HorizontalDivider()
            DropdownMenuItem(text = { Text(t("playback_speed")) }, leadingIcon = { Icon(Icons.Rounded.Speed, null) }, onClick = {
                close()
                sheet = Sheet.Speed
            })
            DropdownMenuItem(
                text = { Text(sleepLabel(sleep)) },
                leadingIcon = { Icon(Icons.Rounded.Bedtime, null) },
                trailingIcon = { if (sleep != null) Icon(Icons.Rounded.Check, null) },
                onClick = {
                    close()
                    sheet = Sheet.Sleep
                },
            )
            if (android.os.Build.VERSION.SDK_INT >= 34) {
                DropdownMenuItem(text = { Text(t("system_output")) }, leadingIcon = { Icon(Icons.Rounded.Cast, null) }, onClick = {
                    close()
                    if (!android.media.MediaRouter2.getInstance(context).showSystemOutputSwitcher()) {
                        viewModel.notify(t("system_output_unavailable"))
                    }
                })
            }
            if (source != null) {
                DropdownMenuItem(text = { Text(t("output_device")) }, leadingIcon = { Icon(Icons.Rounded.Cast, null) }, onClick = {
                    close()
                    sheet = Sheet.Devices
                })
            }
            ArtworkMenu(track, viewModel, close)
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
            if (actions?.more != null) {
                HorizontalDivider()
                actions.more.invoke(track, close)
            }
        }
    }
    when (sheet) {
        Sheet.Speed -> SpeedDialog(player?.speed?.takeIf { it > 0f } ?: 1f, onDismiss = { sheet = null }) { speed ->
            viewModel.command { setSpeed(speed) }
        }
        Sheet.Sleep -> SleepTimerSheet(viewModel, sleep) { sheet = null }
        Sheet.Devices -> ModalBottomSheet(onDismissRequest = { sheet = null }) {
            val id = source?.id.orEmpty()
            var pairing by remember(id) { mutableStateOf<K.ExternalDevice?>(null) }
            val devices by produceState(emptyList<K.ExternalDevice>(), id) {
                value = emptyList()
                value = viewModel.fetch { externalDevices(id) }.orEmpty()
            }
            fun select(device: String?) {
                sheet = null
                viewModel.command { selectDevice(id, device) }
            }
            pairing?.let { device ->
                key(id, device.id) {
                    PairDeviceDialog(viewModel, device, onDismiss = { pairing = null }) {
                        if (pairing?.id == device.id) select(device.id)
                    }
                }
            }
            Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
                SectionTitle(t("output_device"))
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { select(null) },
                    headlineContent = { Text(t("source_on_this_device")) },
                    leadingContent = { Icon(Icons.Rounded.Speaker, null) },
                    trailingContent = { if (devices.none { it.active }) Icon(Icons.Rounded.Check, null) },
                )
                devices.forEach { device ->
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.clickable {
                            if (device.pairing) pairing = device else select(device.id)
                        },
                        headlineContent = { Text(device.name) },
                        supportingContent = { Text(if (device.pairing) t("output_pair_required") else device.kind) },
                        leadingContent = { Icon(Icons.Rounded.Cast, null) },
                        trailingContent = { if (device.active) Icon(Icons.Rounded.Check, null) },
                    )
                }
            }
        }
        Sheet.Panels -> ModalBottomSheet(onDismissRequest = { sheet = null }) {
            LazyColumn(Modifier.padding(bottom = 24.dp)) {
                item {
                    PluginPanels(viewModel, K.PanelPlace.PANEL_PLACE_NOW_PLAYING, actions ?: return@item, targetKey = track.key) { it.setTrackKey(track.key) }
                }
            }
        }
        null -> Unit
    }
}

@Composable
private fun PairDeviceDialog(viewModel: KopuzViewModel, device: K.ExternalDevice, onDismiss: () -> Unit, onPaired: () -> Unit) {
    var code by remember { mutableStateOf("") }
    var pending by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    val prompt = t("output_pair_prompt", "device" to device.name)
    val focus = remember { FocusRequester() }
    val canSubmit = !pending && (error != null || code.isNotEmpty())
    fun submit() {
        if (!canSubmit) return
        error = null
        pending = true
    }
    LaunchedEffect(pending) {
        if (!pending) return@LaunchedEffect
        val answer = code.takeIf { it.isNotEmpty() }
        viewModel.attempt { pairDevice(device.id, answer) }
            .onSuccess {
                if (answer == null) pending = false else onPaired()
            }
            .onFailure {
                code = ""
                error = it.message ?: t("daemon_unreachable")
                pending = false
            }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("output_pair_required")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(prompt)
                val failure = error
                when {
                    pending -> CircularProgressIndicator()
                    failure != null -> Text(
                        failure,
                        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                        color = MaterialTheme.colorScheme.error,
                    )
                    else -> {
                        MaterialTextField(
                            value = code,
                            onValueChange = { code = it.filter { digit -> digit in '0'..'9' } },
                            modifier = Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = prompt },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                        )
                        LaunchedEffect(Unit) { focus.requestFocus() }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = ::submit, enabled = canSubmit) {
                Text(if (error == null) t("output_pair") else t("output_pair_new_code"))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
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

@Composable
private fun SleepChoice(label: String, chosen: Boolean, onClick: () -> Unit) {
    ListItem(
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClick = onClick),
        headlineContent = { Text(label) },
        trailingContent = { if (chosen) Icon(Icons.Rounded.Check, null) },
    )
}

/** The menu's sleep entry: what is armed, and for a deadline, the minutes left as the menu opens. */
private fun sleepLabel(sleep: Sleep?): String = when (sleep) {
    null -> t("sleep_timer")
    is Sleep.EndOfTrack -> t("sleep_timer_end_of_track")
    is Sleep.At -> {
        val left = (sleep.deadline - android.os.SystemClock.elapsedRealtime()).coerceAtLeast(0)
        t("sleep_timer_left", "minutes" to ((left + 59_999) / 60_000))
    }
}
