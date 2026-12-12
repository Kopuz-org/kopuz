@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kopuz.v1.KopuzOuterClass.Lyrics
import moe.kopuz.kopuz.compose.Playhead
import kotlinx.coroutines.flow.StateFlow

/** Loading, then the lyrics the daemon found for the track, or a line saying there are none. */
private sealed interface LyricsLoad {
    data object Loading : LyricsLoad
    data class Ready(val lyrics: Lyrics?) : LyricsLoad
}

/** Synced lines follow the playhead and seek on a tap; plain lyrics just scroll. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LyricsView(
    trackKey: String,
    playhead: StateFlow<Playhead>,
    load: suspend (String) -> Lyrics?,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val state by androidx.compose.runtime.key(trackKey) {
        produceState<LyricsLoad>(LyricsLoad.Loading) { value = LyricsLoad.Ready(load(trackKey)) }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        when (val current = state) {
            LyricsLoad.Loading -> LoadingIndicator()
            is LyricsLoad.Ready -> {
                val lyrics = current.lyrics
                when {
                    lyrics != null && lyrics.syncedCount > 0 -> SyncedLyrics(lyrics, playhead, onSeek)
                    lyrics != null && lyrics.hasPlain() && lyrics.plain.isNotBlank() -> Text(
                        lyrics.plain,
                        style = MaterialTheme.typography.titleLarge,
                        modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 16.dp),
                    )
                    else -> Text(t("lyrics_not_found"), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

@Composable
private fun SyncedLyrics(lyrics: Lyrics, playhead: StateFlow<Playhead>, onSeek: (Long) -> Unit) {
    val lines = remember(lyrics) { lyrics.syncedList.filter { !it.background } }
    val position by rememberPosition(playhead)
    val active by remember(lines) {
        derivedStateOf { lines.indexOfLast { it.startMs <= position }.coerceAtLeast(0) }
    }
    val list = rememberLazyListState()
    val reduceMotion = LocalReduceMotion.current
    LaunchedEffect(active, lines, reduceMotion) {
        val target = (active - 2).coerceAtLeast(0)
        if (reduceMotion) list.scrollToItem(target) else list.animateScrollToItem(target)
    }
    LazyColumn(state = list, modifier = Modifier.fillMaxWidth(), contentPadding = PaddingValues(vertical = 24.dp)) {
        itemsIndexed(lines) { index, line ->
            val color by animateColorAsState(
                if (index == active) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
                MaterialTheme.motionScheme.fastEffectsSpec(),
                label = "lyric",
            )
            Text(
                line.text.ifBlank { "♪" },
                style = if (index == active) MaterialTheme.typography.headlineSmallEmphasized else MaterialTheme.typography.headlineSmall,
                color = color,
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { onSeek(line.startMs) }
                    .padding(vertical = 10.dp),
            )
        }
    }
}
