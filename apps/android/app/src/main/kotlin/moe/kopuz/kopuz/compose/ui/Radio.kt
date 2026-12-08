@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.rememberSearchBarState
import androidx.compose.material3.SearchBar
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass.ArtworkTarget
import kopuz.v1.KopuzOuterClass.RadioStationInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel

/** Pinned and popular stations, or what a search over the registry finds. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun RadioScreen(viewModel: KopuzViewModel, padding: PaddingValues) {
    var query by rememberSaveable { mutableStateOf("") }
    var stations by remember { mutableStateOf<List<RadioStationInfo>?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    LaunchedEffect(query, reload) {
        if (query.isBlank()) {
            stations = viewModel.radioStations()
        } else {
            delay(300)
            stations = viewModel.searchRadio(query)
        }
    }
    Column(Modifier.fillMaxSize().padding(bottom = padding.calculateBottomPadding())) {
        SearchBar(
            state = rememberSearchBarState(),
            inputField = {
                    SearchBarDefaults.InputField(
                    query = query,
                    onQueryChange = { query = it },
                    onSearch = { },
                    expanded = false,
                    onExpandedChange = { },
                    placeholder = { Text(t("radio_search_stations")) },
                    leadingIcon = { Icon(Icons.Rounded.Search, null) },
                )
            },
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = padding.calculateTopPadding())
                .padding(horizontal = 16.dp, vertical = 12.dp),
        )
        val list = stations
        when {
            list == null -> Centered(PaddingValues()) { LoadingIndicator() }
            list.isEmpty() -> Centered(PaddingValues()) {
                Message(t(if (query.isBlank()) "radio_loading_stations" else "radio_no_stations_match"), null)
            }
            else -> LazyColumn {
                if (query.isBlank()) {
                    val pinned = list.filter { it.pinned }
                    if (pinned.isNotEmpty()) {
                        item(key = "h:pinned") { Header(t("radio_selected")) }
                        items(pinned, key = { "p:${it.id}" }) { StationRow(it, viewModel) { reload++ } }
                    }
                    item(key = "h:top") { Header(t("radio_top_stations")) }
                    items(list.filter { !it.pinned }, key = { "s:${it.id}" }) { StationRow(it, viewModel) { reload++ } }
                } else {
                    items(list, key = { "r:${it.id}" }) { StationRow(it, viewModel) { reload++ } }
                }
            }
        }
    }
}

@Composable
private fun Header(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleMedium,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
    )
}

@Composable
private fun StationRow(station: RadioStationInfo, viewModel: KopuzViewModel, onPinned: () -> Unit) {
    val scope = rememberCoroutineScope()
    ListItem(
        modifier = Modifier.clickable { viewModel.playStation(station) },
        headlineContent = { Text(station.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = {
            val line = station.description.ifBlank { station.tagsList.take(3).joinToString(" · ") }
            if (line.isNotBlank()) Text(line, maxLines = 1, overflow = TextOverflow.Ellipsis)
        },
        leadingContent = {
            val art = if (station.hasArtwork()) station.artwork.art() else Art.Target(ArtworkTarget.newBuilder().setStation(station.id).build())
            Cover(art, false, viewModel::cover, MaterialTheme.shapes.medium, Modifier.size(56.dp), Icons.Rounded.Radio)
        },
        trailingContent = {
            if (!station.fromSource) {
                IconToggleButton(shapes = IconButtonDefaults.toggleableShapes(), 
                    checked = station.pinned,
                    onCheckedChange = { pinned ->
                        scope.launch {
                            viewModel.pinStation(station, pinned)
                            onPinned()
                        }
                    },
                ) {
                    Icon(
                        if (station.pinned) Icons.Rounded.Star else Icons.Rounded.StarBorder,
                        t(if (station.pinned) "radio_unpin" else "radio_pin"),
                    )
                }
            }
        },
    )
}
