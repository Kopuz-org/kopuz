@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.catalogPage

internal fun K.SourceCapabilities.podcastPages() = pagesList.filter {
    it.label.value in setOf("catalog_page_podcasts", "catalog_page_library_podcasts")
}.sortedByDescending { it.label.value == "catalog_page_library_podcasts" }

@Composable
internal fun Podcasts(
    model: KopuzViewModel, padding: PaddingValues, actions: TrackActions, current: String?, favorites: Set<String>,
    back: () -> Unit, open: (K.CatalogItem) -> Unit,
) {
    val caps by model.capabilities.collectAsStateWithLifecycle()
    val pages = remember(caps) { caps.podcastPages() }
    var selected by rememberSaveable { mutableStateOf<String?>(null) }
    val page = pages.find { it.id == selected } ?: pages.firstOrNull()
    val sources by model.sources.collectAsStateWithLifecycle()
    key(page?.id, sources.find { it.active }?.id) {
        var query by rememberSaveable { mutableStateOf("") }
        var detail by remember { mutableStateOf<K.CatalogDetail?>(null) }
        var failed by remember { mutableStateOf(false) }
        var failure by remember { mutableStateOf("") }
        suspend fun load(cursor: String?) {
            if (page == null) return
            val kind = K.CatalogItemKind.CATALOG_ITEM_PAGE
            val result = if (cursor == null) model.attempt { catalogDetail(kind, page.id) }
            else model.attempt { catalogPage(kind, page.id, cursor) }
            val loaded = result.getOrElse {
                failed = true
                failure = it.message.orEmpty()
                return
            }
            failed = false
            detail = if (cursor == null) loaded else detail?.toBuilder()
                ?.addAllTracks(loaded.tracksList)?.addAllShelves(loaded.shelvesList)?.apply {
                    if (loaded.hasContinuation() && loaded.continuation != cursor) setContinuation(loaded.continuation)
                    else clearContinuation()
                }?.build()
        }
        LaunchedEffect(page) { load(null) }
        val tracks = remember(detail, query) {
            detail?.tracksList.orEmpty().filter {
                it.title.contains(query, true) || it.artist.contains(query, true)
            }
        }
        ListPage(t("catalog_page_podcasts"), padding, back) {
            if (pages.size > 1) item {
                Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    pages.forEach { option ->
                        FilterChip(page == option, { selected = option.id }, label = { Text(I18n.text(option.label)) })
                    }
                }
            }
            item {
                SearchField(query, { query = it }, t("library_filter_placeholder"), Modifier.fillMaxWidth().padding(16.dp))
            }
            val data = detail
            if (failed || page == null) item {
                Text(
                    t("discover_failed", "error" to failure.ifBlank { t("retry_failed") }),
                    Modifier.padding(16.dp),
                )
            }
            else if (data == null) item { LoadingIndicator() }
            if (data != null) {
                itemsIndexed(tracks) { index, row ->
                    TrackRow(tracks, index, row.key == current, row.key in favorites, model::cover, actions)
                }
                data.shelvesList.forEachIndexed { index, shelf ->
                    val matches = shelf.itemsList.filter { it.title.contains(query, true) || it.subtitle.contains(query, true) }
                    if (matches.isNotEmpty()) catalogShelf("podcast$index", shelf.title, matches, model, open)
                }
                if (!failed && data.hasContinuation()) item {
                    LaunchedEffect(data.continuation) { load(data.continuation) }
                    LoadingIndicator()
                }
                if (tracks.isEmpty() && data.shelvesCount == 0 && !data.hasContinuation()) {
                    item { Text(t("library_no_matches"), Modifier.padding(16.dp)) }
                }
            }
        }
    }
}
