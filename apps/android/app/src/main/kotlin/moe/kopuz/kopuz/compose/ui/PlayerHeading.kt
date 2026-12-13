@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass.TrackInfo
import kopuz.v1.KopuzOuterClass.TrackVersion
import kotlinx.coroutines.launch
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.setVersion

@Composable
internal fun RowScope.PlayerHeading(
    track: TrackInfo,
    model: KopuzViewModel,
    playingFrom: String?,
    openSource: (() -> Unit)?,
    showMedia: () -> Unit,
) {
    val caps by model.capabilities.collectAsStateWithLifecycle()
    val showSwitch = track.hasCounterpart() || caps.musicVideos
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()
    var switching by remember(track.key) { mutableStateOf(false) }
    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
        if (showSwitch) {
            Row(
                Modifier.widthIn(max = 240.dp).fillMaxWidth().selectableGroup(),
                horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
            ) {
                for (video in listOf(false, true)) {
                    val active = video == track.isVideo
                    val target = if (video) TrackVersion.TRACK_VERSION_VIDEO else TrackVersion.TRACK_VERSION_SONG
                    ToggleButton(
                        checked = active,
                        enabled = active || (!switching && track.hasCounterpart() && track.counterpart.version == target),
                        modifier = Modifier.weight(1f).semantics { role = Role.RadioButton },
                        shapes = if (video) ButtonGroupDefaults.connectedTrailingButtonShapes()
                            else ButtonGroupDefaults.connectedLeadingButtonShapes(),
                        contentPadding = PaddingValues(horizontal = 8.dp),
                        onCheckedChange = {
                            showMedia()
                            if (!active && !switching) {
                                haptics.tick()
                                switching = true
                                scope.launch {
                                    try {
                                        model.attempt { setVersion(target) }.onFailure(model::failed)
                                    } finally {
                                        switching = false
                                    }
                                }
                            }
                        },
                    ) { Text(t(if (video) "track_version_video" else "track_version_song"), maxLines = 1, overflow = TextOverflow.Ellipsis) }
                }
            }
        } else {
            Text(t(if (playingFrom == null) "now_playing" else "playing_from"),
                style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (playingFrom != null) {
            Text(
                playingFrom,
                modifier = if (openSource != null) Modifier.clickable(onClick = openSource) else Modifier,
                style = if (showSwitch) MaterialTheme.typography.labelMedium else MaterialTheme.typography.labelLarge,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
