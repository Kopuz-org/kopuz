@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.ui.platform.LocalConfiguration
import kopuz.v1.KopuzOuterClass as K
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import moe.kopuz.kopuz.compose.KopuzViewModel

@Composable
fun LyricsView(track: K.TrackInfo, player: K.PlayerState?, viewModel: KopuzViewModel, modifier: Modifier) {
    val config by viewModel.config.collectAsStateWithLifecycle()
    val prefs = LocalContext.current.getSharedPreferences("lyrics", 0)
    val offset = if (config?.config?.lyricsOffsetAuto == true) player?.outputLatencyMs ?: 0L
        else config?.config?.lyricsOffsetMs?.toLong() ?: 0L
    key(track.key) {
        var revision by remember { mutableIntStateOf(0) }
        val lyrics by produceState<K.Lyrics?>(null, revision, viewModel.lyricsRevision.intValue, config?.config?.romanizeLyrics, config?.config?.preferWordSyncedLyrics) {
            val local = withContext(Dispatchers.IO) { prefs.getString(track.key, null)?.let(::parseLyrics) }
            value = local ?: viewModel.lyrics(track.key) ?: K.Lyrics.getDefaultInstance()
        }
        val data = lyrics
        if (data == null) {
            Box(modifier, contentAlignment = Alignment.Center) { LoadingIndicator() }
        } else {
            LyricPanel(track, viewModel, data, offset, modifier) { text ->
                prefs.edit {
                    if (text.isBlank()) remove(track.key) else putString(track.key, text)
                }
                revision++
            }
        }
    }
}

@Composable
private fun LyricPanel(
    track: K.TrackInfo, viewModel: KopuzViewModel, lyrics: K.Lyrics, offset: Long,
    modifier: Modifier, save: (String) -> Unit,
) {
    val lines = remember(lyrics) { lyrics.rows() }
    val timed = lyrics.syncedCount > 0
    var edit by remember { mutableStateOf(false) }
    var share by remember { mutableStateOf<String?>(null) }
    var prompt by remember { mutableStateOf(false) }
    var translate by remember(lyrics) { mutableStateOf(false) }
    var translated by remember(lyrics) { mutableStateOf<Map<String, String>?>(null) }
    val locale = LocalConfiguration.current.locales[0]
    val position = rememberPosition(viewModel.playhead)
    val active by remember(lines, offset, position) {
        derivedStateOf { if (!timed) -1 else lines.indexOfLast { it.startMs <= position.value - offset } }
    }
    val list = rememberLazyListState()
    val reduced = LocalReduceMotion.current
    LaunchedEffect(lines, active, reduced) {
        if (active < 0 || list.isScrollInProgress) return@LaunchedEffect
        val target = (active - 2).coerceAtLeast(0)
        if (reduced) list.scrollToItem(target) else list.animateScrollToItem(target)
    }
    LaunchedEffect(translate, lines, locale) {
        if (translate && translated == null) {
            try {
                translated = translateLines(lines, locale.toLanguageTag())
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                translate = false
                viewModel.notify(t("lyric_translation_failed"))
            }
        }
    }
    Column(modifier) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(t("lyrics"), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
            if (lines.isNotEmpty()) {
                if (translationAvailable) {
                    IconButton(onClick = {
                        if (translate || translated != null) translate = !translate else prompt = true
                    }) {
                        if (translate && translated == null) LoadingIndicator(Modifier.size(24.dp))
                        else Icon(Icons.Rounded.Translate, t("lyric_translate"),
                            tint = if (translate) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
                    }
                }
                IconButton(onClick = {
                    share = lines.getOrNull(active)?.text?.takeIf { it.isNotBlank() } ?: lines.firstOrNull { it.text.isNotBlank() }?.text
                }) { Icon(Icons.Rounded.Share, t("share")) }
            }
            IconButton(onClick = { edit = true }) { Icon(Icons.Rounded.Edit, t("edit")) }
        }
        if (lines.isEmpty()) Text(t("lyrics_not_found"), color = MaterialTheme.colorScheme.onSurfaceVariant)
        LazyColumn(state = list, modifier = Modifier.fillMaxWidth().weight(1f), contentPadding = PaddingValues(vertical = 12.dp)) {
            itemsIndexed(lines) { index, line ->
                val current = index == active
                val ends = remember(line) { line.chunkEnds() }
                val played by remember(line, current, offset, position) {
                    derivedStateOf {
                        if (!current) -1 else line.chunksList.indexOfLast { it.startMs <= position.value - offset }
                    }
                }
                val colors = MaterialTheme.colorScheme
                val color = when {
                    !timed -> colors.onSurface
                    !current -> colors.onSurfaceVariant.copy(alpha = 0.72f)
                    ends.isEmpty() -> colors.primary
                    else -> colors.onSurface
                }
                Column(
                    Modifier.fillMaxWidth().combinedClickable(
                        onLongClickLabel = t("share"), onLongClick = { share = line.text.takeIf { it.isNotBlank() } },
                        onClick = { if (timed) viewModel.seek(line.startMs) else share = line.text },
                    ).padding(vertical = 10.dp),
                ) {
                    Text(
                        buildAnnotatedString {
                            append(line.text.ifBlank { "♪" })
                            ends.getOrNull(played)?.let { addStyle(SpanStyle(color = colors.primary), 0, it) }
                        },
                        style = if (current) MaterialTheme.typography.headlineSmallEmphasized else MaterialTheme.typography.headlineSmall,
                        color = color,
                    )
                    if (line.romanized.isNotBlank()) Text(line.romanized, color = color, style = MaterialTheme.typography.bodyLarge)
                    if (translate) translated?.get(line.text)?.let { Text(it, color = color, style = MaterialTheme.typography.titleMedium) }
                }
            }
        }
    }
    share?.let { ShareLyric(viewModel, track, it) { share = null } }
    if (prompt) ConfirmDialog(t("lyric_translate"), t("lyric_translation_download", "language" to locale.displayLanguage),
        t("lyric_translate"), { prompt = false }) { prompt = false; translate = true }
    if (edit) {
        var text by remember { mutableStateOf(lyrics.editText()) }
        val valid = remember(text) { parseLyrics(text) != null }
        AlertDialog(
            onDismissRequest = { edit = false },
            title = { Text(t("lyrics")) },
            text = {
                OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth().heightIn(max = 350.dp),
                    minLines = 4, isError = !valid, supportingText = { Text(t("lyric_edit_hint")) })
            },
            confirmButton = {
                TextButton(enabled = valid, onClick = { save(text); edit = false }) { Text(t("save")) }
            },
            dismissButton = { TextButton(onClick = { edit = false }) { Text(t("cancel")) } },
        )
    }
}
