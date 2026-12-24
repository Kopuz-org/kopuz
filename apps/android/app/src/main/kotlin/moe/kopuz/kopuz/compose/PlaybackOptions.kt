package moe.kopuz.kopuz.compose

import android.content.Context
import androidx.core.content.edit
import kopuz.v1.KopuzOuterClass as K
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged

class PhoneOption(context: Context, private val key: String, default: Boolean = false) {
    private val prefs = context.getSharedPreferences("kopuz", Context.MODE_PRIVATE)
    private val state = MutableStateFlow(prefs.getBoolean(key, default))
    val enabled = state.asStateFlow()

    fun set(value: Boolean) {
        prefs.edit { putBoolean(key, value) }
        state.value = value
    }
}

// Only explicit disclosures in metadata. An artist's name alone is not a classification.
private val generated = Regex(
    """(?i)\b(?:ai[- ](?:generated|cover|version|vocals?)|generated (?:by|with) (?:ai|suno|udio)|made with (?:suno|udio))\b""",
)

internal fun markedGenerated(title: String) = generated.containsMatchIn(title)

internal fun K.CatalogShelf.filtered(): K.CatalogShelf = toBuilder().clearItems()
    .addAllItems(itemsList.filterNot { markedGenerated(it.title) || markedGenerated(it.subtitle) }).build()

internal fun K.SearchResults.filtered(): K.SearchResults = toBuilder()
    .clearTracks().addAllTracks(tracksList.filterNot { markedGenerated(it.title) })
    .clearAlbums().addAllAlbums(albumsList.filterNot { markedGenerated(it.title) })
    .clearShelves().addAllShelves(shelvesList.map { it.filtered() }.filter { it.itemsCount > 0 }).build()

internal fun K.SponsorSegments.Segment.shouldSkip(position: Long, duration: Long): Boolean =
    duration > 0 && position >= startMs && position + 150 < endMs && endMs <= duration + 500

internal suspend fun KopuzViewModel.followSponsors() {
    combine(sponsorBlock.enabled, player) { enabled, state ->
        state?.row?.takeIf { enabled && state.hasRow() && it.seekable && !state.hasExternal() }?.key
    }.distinctUntilChanged().collectLatest { key ->
        if (key == null) return@collectLatest
        val ranges = fetch { stub.getSponsorSegments(K.TrackRef.newBuilder().setKey(key).build()).itemsList }
            .orEmpty().toMutableList()
        while (ranges.isNotEmpty()) {
            val head = playhead.value
            val state = player.value
            if (state?.row?.key != key || !sponsorBlock.enabled.value) break
            if (head.playing) {
                val now = head.now()
                val range = ranges.firstOrNull { it.shouldSkip(now, state.row.durationMs) }
                if (range != null) {
                    // Let the listener seek back into a skipped segment on purpose.
                    ranges.remove(range)
                    seek(range.endMs.coerceAtMost(state.row.durationMs))
                }
            }
            delay(if (head.playing) 300 else 1000)
        }
    }
}
