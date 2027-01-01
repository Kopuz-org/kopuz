package moe.kopuz.kopuz.compose

import android.content.Context
import androidx.core.content.edit
import kopuz.v1.KopuzOuterClass as K
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

class PhoneOption(context: Context, private val key: String, default: Boolean = false) {
    private val prefs = context.getSharedPreferences("kopuz", Context.MODE_PRIVATE)
    private val state = MutableStateFlow(prefs.getBoolean(key, default))
    val enabled = state.asStateFlow()

    fun set(value: Boolean) {
        prefs.edit { putBoolean(key, value) }
        state.value = value
    }
}

class PhoneChoice(context: Context, private val key: String, default: String) {
    private val prefs = context.getSharedPreferences("kopuz", Context.MODE_PRIVATE)
    private val state = MutableStateFlow(prefs.getString(key, default) ?: default)
    val value = state.asStateFlow()

    fun set(next: String) {
        prefs.edit { putString(key, next) }
        state.value = next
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
