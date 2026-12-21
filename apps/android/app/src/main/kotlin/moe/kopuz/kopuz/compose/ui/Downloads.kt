@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.clearDownloaderHistory
import moe.kopuz.kopuz.compose.clearOfflineCache
import moe.kopuz.kopuz.compose.downloadFormats
import moe.kopuz.kopuz.compose.downloadUrl
import moe.kopuz.kopuz.compose.downloadedKeys
import moe.kopuz.kopuz.compose.downloaderHistory
import moe.kopuz.kopuz.compose.downloaderSettings
import moe.kopuz.kopuz.compose.offlineCache
import moe.kopuz.kopuz.compose.searchDownloads
import moe.kopuz.kopuz.compose.setDownloaderSettings

/** Downloaded tracks, the offline cache, and the downloader: fetch by link or search, its history and settings. */
@Composable
fun DownloadsScreen(
    viewModel: KopuzViewModel,
    current: String?,
    favorites: Set<String>,
    actions: TrackActions,
    padding: PaddingValues,
    nav: Navigate,
    onSettings: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val jobs by viewModel.jobs.collectAsStateWithLifecycle()
    var revision by remember { mutableIntStateOf(0) }
    val tracks by produceState(emptyList<K.TrackInfo>(), revision, jobs.size) {
        value = viewModel.fetch { tracksByKeys(downloadedKeys()) }.orEmpty()
    }
    val cache by produceState<K.OfflineCacheStatus?>(null, revision) { value = viewModel.fetch { offlineCache() } }
    val formats by produceState(emptyList<K.ChoiceOption>()) { value = viewModel.fetch { downloadFormats() }.orEmpty() }
    val history by produceState(emptyList<K.DownloadHistoryEntry>(), revision, jobs.size) { value = viewModel.fetch { downloaderHistory() }.orEmpty() }
    var format by rememberSaveable { mutableStateOf<String?>(null) }
    var query by rememberSaveable { mutableStateOf("") }
    var candidates by remember { mutableStateOf<List<K.DownloadCandidate>>(emptyList()) }
    val availableFormats = formats.filter { it.unavailable.value.isEmpty() }
    val chosen = format?.takeIf { value -> availableFormats.any { it.value == value } }
        ?: availableFormats.firstOrNull()?.value.orEmpty()

    fun fetch(url: String) = viewModel.command {
        downloadUrl(url, chosen)
        revision++
    }

    ListPage(t("downloads"), padding, nav.back, actions = {
        IconButton(shapes = IconButtonDefaults.shapes(), onClick = onSettings) { Icon(Icons.Rounded.Settings, t("settings")) }
    }) {
        cache?.let { status ->
            item(key = "cache") {
                Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(t("offline_cache"), style = MaterialTheme.typography.titleMedium)
                        val used = Formatter.formatShortFileSize(context, status.usedBytes)
                        val max = Formatter.formatShortFileSize(context, status.maxBytes)
                        Text(t("offline_cache_used", "used" to used, "max" to max), style = MaterialTheme.typography.bodyMedium)
                        if (status.maxBytes > 0) {
                            LinearProgressIndicator(progress = { (status.usedBytes.toFloat() / status.maxBytes).coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                        }
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                            TextButton(onClick = {
                                scope.launch {
                                    viewModel.attempt { clearOfflineCache() }.onFailure(viewModel::failed)
                                    revision++
                                }
                            }) { Text(t("clear")) }
                        }
                    }
                }
            }
        }
        item(key = "fetch") {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionTitle(t("downloader"))
                if (formats.isNotEmpty()) {
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(formats, key = { it.value }) { option ->
                            FilterChip(
                                selected = chosen == option.value,
                                enabled = option.unavailable.value.isEmpty(),
                                onClick = { format = option.value },
                                label = { Text(I18n.text(option.label)) },
                            )
                        }
                    }
                }
                val typed = query.trim()
                val isUrl = typed.startsWith("http://", ignoreCase = true) || typed.startsWith("https://", ignoreCase = true)
                OutlinedTextField(
                    query, { query = it },
                    label = { Text(t("downloader_url_placeholder")) },
                    singleLine = true, modifier = Modifier.fillMaxWidth(),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(shapes = ButtonDefaults.shapes(), enabled = typed.isNotBlank() && (!isUrl || chosen.isNotBlank()), onClick = {
                        if (isUrl) {
                            // The daemon parses lowercase schemes only; the rest keeps its case for video ids.
                            val scheme = typed.substringBefore(':')
                            fetch(scheme.lowercase() + typed.substring(scheme.length))
                            query = ""
                        } else {
                            scope.launch { candidates = viewModel.fetch { searchDownloads(typed) }.orEmpty() }
                        }
                    }) { Text(t(if (isUrl) "downloader_download" else "search")) }
                }
            }
        }
        items(candidates, key = { "candidate:" + it.url }) { candidate ->
            ListItem(
                headlineContent = { Text(candidate.title) },
                supportingContent = { Text(listOf(candidate.artist, candidate.album).filter { it.isNotBlank() }.joinToString(" · ")) },
                trailingContent = {
                    IconButton(shapes = IconButtonDefaults.shapes(), onClick = { fetch(candidate.url) }) { Icon(Icons.Rounded.Download, t("downloader_download")) }
                },
            )
        }
        item(key = "downloaded") { SectionTitle(t("library_chip_downloaded")) }
        if (tracks.isEmpty()) item(key = "none") { Message(t("downloads_idle"), null) }
        itemsIndexed(tracks, key = { _, it -> "track:" + it.key }) { index, track ->
            TrackRow(tracks, index, track.key == current, track.key in favorites, viewModel::cover, actions)
        }
        if (history.isNotEmpty()) {
            item(key = "history") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) { SectionTitle(t("downloader_history")) }
                    TextButton(onClick = {
                        scope.launch {
                            viewModel.attempt { clearDownloaderHistory() }.onFailure(viewModel::failed)
                            revision++
                        }
                    }, modifier = Modifier.padding(end = 8.dp)) { Text(t("clear")) }
                }
            }
            itemsIndexed(history, key = { i, entry -> "history:$i:${entry.url}:${entry.format}" }) { _, entry ->
                val failed = entry.state == K.DownloadState.DOWNLOAD_STATE_FAILED
                ListItem(
                    headlineContent = { Text(entry.title.ifBlank { entry.url }) },
                    supportingContent = { Text(if (failed && entry.hasError()) entry.error else entry.format) },
                    leadingContent = {
                        Icon(
                            if (failed) Icons.Rounded.ErrorOutline else Icons.Rounded.CheckCircle, null,
                            tint = if (failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                        )
                    },
                )
            }
        }
    }
}

/** The downloader's own settings, as the daemon describes them. */
@Composable
fun DownloaderSettingsScreen(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    FieldsPage(
        t("downloader_options"), padding, onBack,
        load = { viewModel.fetch { downloaderSettings() } },
        save = { values -> viewModel.attempt { setDownloaderSettings(values) }.onFailure(viewModel::failed).getOrNull() },
    )
}
