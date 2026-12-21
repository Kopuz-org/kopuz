@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.LocalFireDepartment
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalToggleButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.text.NumberFormat
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.HistoryImportState
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.listeningLog
import moe.kopuz.kopuz.compose.listeningRecap
import moe.kopuz.kopuz.compose.listeningStats

private const val HISTORY_PAGE_SIZE = 50
private const val TAB_MOST_PLAYED = 0
private const val TAB_KOPUST = 1
private const val TAB_HISTORY = 2

private val recapPeriods = listOf(
    K.RecapPeriod.RECAP_PERIOD_DAY to "listening_day",
    K.RecapPeriod.RECAP_PERIOD_WEEK to "listening_week",
    K.RecapPeriod.RECAP_PERIOD_MONTH to "listening_month",
    K.RecapPeriod.RECAP_PERIOD_YEAR to "listening_year",
    K.RecapPeriod.RECAP_PERIOD_ALL_TIME to "recap_period_all_time",
)

private val mostPlayedSpans: List<Pair<Int?, String>> = listOf(
    7 to "listening_week",
    30 to "listening_month",
    365 to "listening_year",
    null to "listening_all_time",
)

private val weekdayKeys = listOf(
    "kopust_mon",
    "kopust_tue",
    "kopust_wed",
    "kopust_thu",
    "kopust_fri",
    "kopust_sat",
    "kopust_sun",
)

/**
 * Activity page: Most played, Kopust (Material 3 Expressive Wrapped recap + interactive story),
 * and paginated unified listening history across all connected sources.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ActivityScreen(viewModel: KopuzViewModel, padding: PaddingValues, nav: Navigate) {
    var tab by rememberSaveable { mutableIntStateOf(TAB_KOPUST) }
    var allSources by rememberSaveable { mutableStateOf(true) }
    var selectedSourceId by rememberSaveable { mutableStateOf<String?>(null) }
    var periodOrdinal by rememberSaveable { mutableIntStateOf(K.RecapPeriod.RECAP_PERIOD_MONTH.number) }
    var statsSpanIndex by rememberSaveable { mutableIntStateOf(1) }
    var refreshTick by rememberSaveable { mutableIntStateOf(0) }
    var showStory by rememberSaveable { mutableStateOf(false) }

    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val importFeedback by viewModel.historyImport.collectAsStateWithLifecycle()
    val importVersion by viewModel.historyImportVersion.collectAsStateWithLifecycle()
    val activeSourceId = sources.firstOrNull { it.active }?.id
    val period = K.RecapPeriod.forNumber(periodOrdinal) ?: K.RecapPeriod.RECAP_PERIOD_MONTH

    // Clear orphaned source selection if that source was removed or only one source remains.
    LaunchedEffect(sources, selectedSourceId) {
        if (selectedSourceId != null && (sources.size <= 1 || sources.none { it.id == selectedSourceId })) {
            selectedSourceId = null
        }
    }

    val importPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) viewModel.importHistoryFiles(uris)
    }

    val scopeKey = if (selectedSourceId != null) "src:$selectedSourceId" else if (allSources) "all" else "cur:$activeSourceId"
    val effectiveRefresh = refreshTick + importVersion

    // Dismiss story dialog whenever leaving Kopust or switching its filter/period.
    LaunchedEffect(tab, periodOrdinal, scopeKey) {
        showStory = false
    }

    var recap by remember { mutableStateOf<K.ListeningRecap?>(null) }
    var recapLoading by remember { mutableStateOf(false) }
    var recapError by remember { mutableStateOf<String?>(null) }
    var recapRetry by remember { mutableIntStateOf(0) }

    LaunchedEffect(periodOrdinal, scopeKey, activeSourceId) {
        recap = null
    }

    LaunchedEffect(tab, periodOrdinal, scopeKey, activeSourceId, effectiveRefresh, recapRetry) {
        if (tab != TAB_KOPUST) return@LaunchedEffect
        recapLoading = true
        recapError = null
        try {
            viewModel.attempt { listeningRecap(period, allSources, selectedSourceId) }
                .onSuccess { recap = it }
                .onFailure { recapError = it.message ?: t("kopust_load_failed") }
        } finally {
            recapLoading = false
        }
    }

    var mostPlayed by remember { mutableStateOf<K.ListeningStats?>(null) }
    var mostLoading by remember { mutableStateOf(false) }
    var mostError by remember { mutableStateOf<String?>(null) }
    var mostRetry by remember { mutableIntStateOf(0) }

    LaunchedEffect(statsSpanIndex, activeSourceId) {
        mostPlayed = null
    }

    LaunchedEffect(tab, statsSpanIndex, activeSourceId, effectiveRefresh, mostRetry) {
        if (tab != TAB_MOST_PLAYED) return@LaunchedEffect
        mostLoading = true
        mostError = null
        val days = mostPlayedSpans.getOrElse(statsSpanIndex) { mostPlayedSpans[1] }.first
        try {
            viewModel.attempt { listeningStats(days) }
                .onSuccess { mostPlayed = it }
                .onFailure { mostError = it.message ?: t("kopust_load_failed") }
        } finally {
            mostLoading = false
        }
    }

    var historyRows by remember { mutableStateOf<List<K.ListenLogEntry>>(emptyList()) }
    var historyLoading by remember { mutableStateOf(false) }
    var historyError by remember { mutableStateOf<String?>(null) }
    var historyHasMore by remember { mutableStateOf(false) }
    var historyPageRequest by remember { mutableIntStateOf(0) }

    LaunchedEffect(tab, scopeKey, effectiveRefresh) {
        if (tab != TAB_HISTORY) return@LaunchedEffect
        historyPageRequest = 0
        historyRows = emptyList()
        historyHasMore = false
        historyError = null
        historyLoading = true
        try {
            viewModel.attempt { listeningLog(allSources, HISTORY_PAGE_SIZE, 0, selectedSourceId) }
                .onSuccess { page ->
                    historyRows = page.entriesList
                    historyHasMore = page.entriesCount == HISTORY_PAGE_SIZE
                }
                .onFailure { historyError = it.message ?: t("kopust_load_failed") }
        } finally {
            historyLoading = false
        }
    }

    LaunchedEffect(tab, scopeKey, effectiveRefresh, historyPageRequest) {
        if (historyPageRequest == 0 || tab != TAB_HISTORY) return@LaunchedEffect
        historyLoading = true
        historyError = null
        val offset = historyRows.size
        try {
            viewModel.attempt { listeningLog(allSources, HISTORY_PAGE_SIZE, offset, selectedSourceId) }
                .onSuccess { page ->
                    val seen = historyRows.mapTo(HashSet()) { it.id }
                    historyRows = historyRows + page.entriesList.filter { seen.add(it.id) }
                    historyHasMore = page.entriesCount == HISTORY_PAGE_SIZE
                }
                .onFailure { historyError = it.message ?: t("kopust_load_failed") }
        } finally {
            historyLoading = false
        }
    }

    ListPage(
        title = t("activity"),
        padding = padding,
        onBack = nav.back,
        actions = {
            FilledTonalIconButton(
                shapes = IconButtonDefaults.shapes(),
                enabled = importFeedback !is HistoryImportState.Importing,
                onClick = { importPicker.launch(arrayOf("*/*")) },
            ) {
                Icon(Icons.Rounded.FileUpload, contentDescription = t("recap_import_history"))
            }
        },
    ) {
        // 1. M3E Connected Button Group: Most played · Kopust · History
        item(key = "activity-tabs") {
            ActivityConnectedTabs(selected = tab, onSelect = { tab = it })
        }

        // Import status banner (progress / imported count / error)
        importFeedback?.let { status ->
            item(key = "import-banner") {
                ImportStatusBanner(status) { viewModel.dismissHistoryImport() }
            }
        }

        // 2. Scope selector (Kopust & History)
        if (tab != TAB_MOST_PLAYED) {
            item(key = "scope-chips") {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    item {
                        FilterChip(
                            selected = allSources && selectedSourceId == null,
                            onClick = {
                                allSources = true
                                selectedSourceId = null
                            },
                            label = { Text(t("recap_scope_all")) },
                        )
                    }
                    item {
                        FilterChip(
                            selected = !allSources && selectedSourceId == null,
                            onClick = {
                                allSources = false
                                selectedSourceId = null
                            },
                            label = { Text(t("recap_scope_current")) },
                        )
                    }
                    if (sources.size > 1) {
                        items(sources, key = { it.id }) { src ->
                            FilterChip(
                                selected = selectedSourceId == src.id,
                                onClick = {
                                    selectedSourceId = src.id
                                    allSources = true
                                },
                                label = { Text(src.name.ifBlank { src.id }) },
                            )
                        }
                    }
                }
            }
        }

        // 3. Period selector (hidden in History mode)
        if (tab == TAB_KOPUST) {
            item(key = "recap-periods") {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(recapPeriods, key = { it.first.number }) { (p, labelKey) ->
                        FilterChip(
                            selected = period == p,
                            onClick = { periodOrdinal = p.number },
                            label = { Text(t(labelKey)) },
                        )
                    }
                }
            }
        } else if (tab == TAB_MOST_PLAYED) {
            item(key = "most-played-spans") {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    itemsIndexed(mostPlayedSpans) { index, (_, labelKey) ->
                        FilterChip(
                            selected = statsSpanIndex == index,
                            onClick = { statsSpanIndex = index },
                            label = { Text(t(labelKey)) },
                        )
                    }
                }
            }
        }

        // 4. Tab content
        when (tab) {
            TAB_MOST_PLAYED -> mostPlayedContent(
                stats = mostPlayed,
                loading = mostLoading,
                error = mostError,
                cover = viewModel::cover,
                onRetry = { mostRetry++ },
            )
            TAB_KOPUST -> kopustDashboard(
                data = recap,
                loading = recapLoading,
                error = recapError,
                unified = allSources && selectedSourceId == null,
                activeSourceId = activeSourceId,
                cover = viewModel::cover,
                nav = nav,
                onRetry = { recapRetry++ },
                onReplayStory = { showStory = true },
            )
            TAB_HISTORY -> historyContent(
                rows = historyRows,
                loading = historyLoading,
                error = historyError,
                hasMore = historyHasMore,
                cover = viewModel::cover,
                onLoadMore = { if (!historyLoading) historyPageRequest++ },
                onRetry = {
                    if (historyRows.isEmpty()) refreshTick++ else historyPageRequest++
                },
            )
        }
    }

    val storyData = recap
    if (showStory && storyData != null && storyData.plays > 0) {
        KopustStoryDialog(
            data = storyData,
            cover = viewModel::cover,
            onDismiss = { showStory = false },
        )
    }
}

@Composable
internal fun ActivityConnectedTabs(selected: Int, onSelect: (Int) -> Unit) {
    val labels = listOf("recap_tab_most_played", "kopust_title", "recap_mode_history")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
    ) {
        labels.forEachIndexed { index, labelKey ->
            val shapes = when (index) {
                0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                labels.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
            }
            FilledTonalToggleButton(
                checked = selected == index,
                onCheckedChange = { if (it) onSelect(index) },
                shapes = shapes,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(
                    t(labelKey),
                    style = if (selected == index) {
                        MaterialTheme.typography.labelLargeEmphasized
                    } else {
                        MaterialTheme.typography.labelLarge
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun ImportStatusBanner(status: HistoryImportState, onDismiss: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val (container, content, text) = when (status) {
        HistoryImportState.Importing -> Triple(
            colors.secondaryContainer,
            colors.onSecondaryContainer,
            t("recap_importing"),
        )
        is HistoryImportState.Imported -> Triple(
            colors.primaryContainer,
            colors.onPrimaryContainer,
            t("recap_import_done", "count" to status.count),
        )
        is HistoryImportState.Failed -> Triple(
            colors.errorContainer,
            colors.onErrorContainer,
            status.message?.takeIf { it.isNotBlank() } ?: t("kopust_import_failed"),
        )
    }
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        shape = RoundedCornerShape(24.dp),
        color = container,
        contentColor = content,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 16.dp, end = 6.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (status is HistoryImportState.Importing) {
                LoadingIndicator(Modifier.size(22.dp))
            } else {
                Icon(Icons.Rounded.FileUpload, contentDescription = null, modifier = Modifier.size(20.dp))
            }
            Text(text, style = MaterialTheme.typography.titleSmallEmphasized, modifier = Modifier.weight(1f))
            if (status !is HistoryImportState.Importing) {
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Rounded.Close, contentDescription = t("close"), modifier = Modifier.size(18.dp))
                }
            }
        }
    }
}

@Composable
private fun ActivityErrorState(message: String, onRetry: () -> Unit) {
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(16.dp),
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(message, style = MaterialTheme.typography.titleMediumEmphasized)
            FilledTonalButton(onClick = onRetry, shapes = ButtonDefaults.shapes()) { Text(t("retry")) }
        }
    }
}

private fun LazyListScope.mostPlayedContent(
    stats: K.ListeningStats?,
    loading: Boolean,
    error: String?,
    cover: CoverLoader,
    onRetry: () -> Unit,
) {
    if (loading && stats == null) {
        item(key = "most-loading") { Centered(PaddingValues(32.dp)) { LoadingIndicator() } }
        return
    }
    if (error != null) {
        item(key = "most-error") { ActivityErrorState(error, onRetry) }
        if (stats == null) return
    }
    if (loading) {
        item(key = "most-refreshing") {
            LinearWavyProgressIndicator(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp),
            )
        }
    }
    val current = stats ?: return
    if (current.plays == 0) {
        item(key = "most-empty") {
            Centered(PaddingValues(32.dp)) {
                Text(t("listening_nothing_yet"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        return
    }
    item(key = "most-summary") {
        val totalMinutes = if (current.seconds > 0L) (current.seconds / 60L).coerceAtLeast(1L) else 0L
        Row(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            ExpressiveCountTile(
                value = formatNumber(totalMinutes),
                label = t("recap_minutes_listened"),
                icon = Icons.Rounded.Schedule,
                badgeShape = MaterialShapes.Cookie7Sided.toShape(),
                modifier = Modifier.weight(1f),
            )
            ExpressiveCountTile(
                value = formatNumber(current.plays.toLong()),
                label = t("plays"),
                icon = Icons.Rounded.GraphicEq,
                badgeShape = MaterialShapes.Sunny.toShape(),
                modifier = Modifier.weight(1f),
            )
        }
    }
    if (current.tracksCount > 0) {
        item(key = "most-tracks-hdr") { ExpressiveSectionHeader(t("listening_top_tracks")) }
        itemsIndexed(current.tracksList, key = { i, it -> "mt-$i-${it.key}" }) { index, track ->
            SegmentedRankRow(
                index = index,
                total = current.tracksCount,
                title = track.title,
                subtitle = track.artist,
                trailingTop = t("home_plays", "count" to track.plays),
                trailingBottom = null,
                leading = track.key.takeIf { it.isNotBlank() }?.let { key ->
                    rowImage {
                        Cover(
                            art = Art.Track(key),
                            hq = false,
                            cover = cover,
                            shape = MaterialTheme.shapes.medium,
                            modifier = Modifier.size(48.dp),
                            placeholder = Icons.Rounded.MusicNote,
                        )
                    }
                },
                onClick = null,
            )
        }
    }
    if (current.artistsCount > 0) {
        item(key = "most-artists-hdr") { ExpressiveSectionHeader(t("listening_top_artists")) }
        itemsIndexed(current.artistsList, key = { i, it -> "ma-$i-${it.name}" }) { index, artist ->
            SegmentedRankRow(
                index = index,
                total = current.artistsCount,
                title = artist.name,
                subtitle = "",
                trailingTop = t("home_plays", "count" to artist.plays),
                trailingBottom = null,
                leading = null,
                onClick = null,
            )
        }
    }
    if (current.albumsCount > 0) {
        item(key = "most-albums-hdr") { ExpressiveSectionHeader(t("listening_top_albums")) }
        itemsIndexed(current.albumsList, key = { i, it -> "mal-$i-${it.name}" }) { index, album ->
            SegmentedRankRow(
                index = index,
                total = current.albumsCount,
                title = album.name,
                subtitle = album.detail,
                trailingTop = t("home_plays", "count" to album.plays),
                trailingBottom = null,
                leading = null,
                onClick = null,
            )
        }
    }
}

internal fun LazyListScope.kopustDashboard(
    data: K.ListeningRecap?,
    loading: Boolean,
    error: String?,
    unified: Boolean,
    activeSourceId: String? = null,
    cover: CoverLoader,
    nav: Navigate,
    onRetry: () -> Unit,
    onReplayStory: () -> Unit,
) {
    if (loading && data == null) {
        item(key = "kopust-loading") { Centered(PaddingValues(32.dp)) { LoadingIndicator() } }
        return
    }
    if (error != null) {
        item(key = "kopust-error") { ActivityErrorState(error, onRetry) }
        if (data == null) return
    }
    if (loading) {
        item(key = "kopust-refreshing") {
            LinearWavyProgressIndicator(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp),
            )
        }
    }
    val current = data ?: return
    if (current.plays == 0L) {
        item(key = "kopust-empty") {
            Centered(PaddingValues(32.dp)) {
                Text(t("recap_empty"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        return
    }

    // Hero Poster Card
    item(key = "kopust-hero") {
        HeroSpotlightCard(current, cover, replayEnabled = !loading, onReplayStory = onReplayStory)
    }

    // Asymmetric M3E Bento Grid
    item(key = "kopust-bento") {
        val avgPerDay = if (current.activeDays > 0) {
            "%.1f".format(current.plays.toDouble() / current.activeDays)
        } else {
            "0"
        }
        val colors = MaterialTheme.colorScheme
        Column(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            // Asymmetric Row 1: Big Streak Feature Card (tertiaryContainer) + Daily Pace Card (secondaryContainer)
            Row(
                Modifier
                    .fillMaxWidth()
                    .height(IntrinsicSize.Min),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Surface(
                    modifier = Modifier
                        .weight(1.32f)
                        .fillMaxHeight(),
                    shape = RoundedCornerShape(28.dp),
                    color = colors.tertiaryContainer,
                    contentColor = colors.onTertiaryContainer,
                ) {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .padding(18.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.Top,
                        ) {
                            Text(
                                t("recap_streak"),
                                style = MaterialTheme.typography.labelLargeEmphasized,
                                color = colors.onTertiaryContainer.copy(alpha = 0.8f),
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Box(
                                modifier = Modifier
                                    .size(40.dp)
                                    .clip(MaterialShapes.Sunny.toShape())
                                    .background(colors.tertiary),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    Icons.Rounded.LocalFireDepartment,
                                    contentDescription = null,
                                    tint = colors.onTertiary,
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                        Text(
                            formatNumber(current.longestStreakDays.toLong()),
                            style = MaterialTheme.typography.displayMediumEmphasized,
                        )
                        Text(
                            t("recap_streak_days", "count" to current.longestStreakDays),
                            style = MaterialTheme.typography.labelMedium,
                            color = colors.onTertiaryContainer.copy(alpha = 0.85f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                    shape = RoundedCornerShape(28.dp),
                    color = colors.secondaryContainer,
                    contentColor = colors.onSecondaryContainer,
                ) {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .padding(18.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.Top,
                        ) {
                            Text(
                                t("recap_active_days"),
                                style = MaterialTheme.typography.labelLargeEmphasized,
                                color = colors.onSecondaryContainer.copy(alpha = 0.8f),
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Box(
                                modifier = Modifier
                                    .size(36.dp)
                                    .clip(MaterialShapes.Clover4Leaf.toShape())
                                    .background(colors.secondary),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    Icons.Rounded.GraphicEq,
                                    contentDescription = null,
                                    tint = colors.onSecondary,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }
                        Text(
                            formatNumber(current.activeDays.toLong()),
                            style = MaterialTheme.typography.displayMediumEmphasized,
                        )
                        Text(
                            "$avgPerDay · ${t("recap_avg_per_day")}",
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.onSecondaryContainer.copy(alpha = 0.82f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            // Row 2: 3-up shaped count tiles (Tracks / Artists / Albums)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                ExpressiveCountTile(
                    value = formatNumber(current.tracks),
                    label = t("tracks"),
                    icon = Icons.Rounded.MusicNote,
                    badgeShape = MaterialShapes.Cookie6Sided.toShape(),
                    modifier = Modifier.weight(1f),
                )
                ExpressiveCountTile(
                    value = formatNumber(current.artists),
                    label = t("artists"),
                    icon = Icons.Rounded.Person,
                    badgeShape = MaterialShapes.Cookie9Sided.toShape(),
                    modifier = Modifier.weight(1f),
                )
                ExpressiveCountTile(
                    value = formatNumber(current.albums),
                    label = t("albums"),
                    icon = Icons.Rounded.Album,
                    badgeShape = MaterialShapes.Arch.toShape(),
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }

    // Bento Row 2: Listening Over Time (chronological timeline)
    if (current.timelineCount > 1 && current.timelineList.any { it.plays > 0L }) {
        item(key = "kopust-timeline") {
            val values = current.timelineList.map { it.plays }
            val labels = current.timelineList.map { it.label }
            val peakIdx = values.indexOf(values.maxOrNull() ?: 0L).coerceAtLeast(0)
            val axis = listOf(labels.first(), labels.last()).distinct()
            BentoBarChartCard(
                title = t("recap_timeline"),
                peakLabel = labels.getOrNull(peakIdx),
                values = values,
                axisLabels = axis,
            )
        }
    }

    // Bento Row 3: Listening Rhythm (Time of day + Day of week)
    if (current.byHourList.size == 24 && current.byHourList.any { it > 0L }) {
        item(key = "kopust-hours") {
            val peakHour = peakHourIndex(current.byHourList)
            BentoBarChartCard(
                title = t("recap_by_hour"),
                peakLabel = t("recap_peak_hour", "hour" to "%02d".format(peakHour)),
                values = current.byHourList,
                axisLabels = listOf("00:00", "06:00", "12:00", "18:00", "23:00"),
                highlightIndex = peakHour,
            )
        }
    }

    if (current.byWeekdayList.size == 7 && current.byWeekdayList.any { it > 0L }) {
        item(key = "kopust-weekdays") {
            val labels = weekdayKeys.map { t(it) }
            val maxVal = current.byWeekdayList.maxOrNull() ?: 0L
            val peakDay = current.byWeekdayList.indexOf(maxVal).coerceAtLeast(0)
            BentoBarChartCard(
                title = t("recap_by_weekday"),
                peakLabel = labels.getOrNull(peakDay),
                values = current.byWeekdayList,
                axisLabels = labels,
                highlightIndex = peakDay,
            )
        }
    }

    // Bento Row 4: Connected Sources Breakdown with M3E LinearWavyProgressIndicator
    if (current.bySourceCount >= 2) {
        item(key = "kopust-sources") {
            SourcesBreakdownCard(current)
        }
    }

    // Bento Row 5: Top 10 Rankings (#1 Featured Expressive Card + #2..#10 M3E SegmentedListItems)
    recapRankingSection(
        title = t("recap_top_tracks"),
        entries = current.topTracksList,
        unified = unified,
        activeSourceId = activeSourceId,
        kind = RankingKind.Track,
        cover = cover,
        onOpen = null,
    )
    recapRankingSection(
        title = t("recap_top_artists"),
        entries = current.topArtistsList,
        unified = unified,
        activeSourceId = activeSourceId,
        kind = RankingKind.Artist,
        cover = cover,
        onOpen = nav.artist,
    )
    recapRankingSection(
        title = t("recap_top_albums"),
        entries = current.topAlbumsList,
        unified = unified,
        activeSourceId = activeSourceId,
        kind = RankingKind.Album,
        cover = cover,
        onOpen = nav.album,
    )
}

private enum class RankingKind { Track, Artist, Album }

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun HeroSpotlightCard(
    data: K.ListeningRecap,
    cover: CoverLoader,
    replayEnabled: Boolean = true,
    onReplayStory: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val spotlight = data.topTracksList.firstOrNull() ?: data.topArtistsList.firstOrNull()
    val spotlightIsArtist = data.topTracksList.isEmpty() && data.topArtistsList.isNotEmpty()
    val peakSummary = formatPeak(data)
    val cookie12 = MaterialShapes.Cookie12Sided.toShape()
    val cookie9 = MaterialShapes.Cookie9Sided.toShape()
    val verySunny = MaterialShapes.VerySunny.toShape()

    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp),
        shape = RoundedCornerShape(34.dp),
        color = colors.primaryContainer,
        contentColor = colors.onPrimaryContainer,
    ) {
        Box(Modifier.fillMaxWidth()) {
            // Expressive geometric M3E background watermark bleeding off top-right edge
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .offset(x = 58.dp, y = (-52).dp)
                    .size(220.dp)
                    .clip(cookie12)
                    .background(colors.primary.copy(alpha = 0.18f)),
            )
            Box(
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .offset(x = (-42).dp, y = 48.dp)
                    .size(140.dp)
                    .clip(MaterialShapes.Clover4Leaf.toShape())
                    .background(colors.tertiary.copy(alpha = 0.12f)),
            )

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                // Header row with shaped M3E eyebrow pill
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Surface(
                        shape = CircleShape,
                        color = colors.primary,
                        contentColor = colors.onPrimary,
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(Icons.Rounded.AutoAwesome, contentDescription = null, modifier = Modifier.size(15.dp))
                            Text(
                                t("kopust_title").uppercase(),
                                style = MaterialTheme.typography.labelLargeEmphasized,
                            )
                        }
                    }
                    Surface(
                        shape = CircleShape,
                        color = colors.surface.copy(alpha = 0.32f),
                        contentColor = colors.onPrimaryContainer,
                    ) {
                        Text(
                            periodLabel(data.period),
                            style = MaterialTheme.typography.labelMedium,
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                        )
                    }
                }

                // Giant expressive editorial headline
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        formatDuration(data.listenedMs),
                        style = MaterialTheme.typography.displayLargeEmphasized,
                    )
                    Text(
                        t("home_plays", "count" to data.plays),
                        style = MaterialTheme.typography.titleLargeEmphasized,
                        color = colors.onPrimaryContainer.copy(alpha = 0.85f),
                    )
                }

                // Scalloped #1 Spotlight inset card with floating #1 VerySunny stamp
                if (spotlight != null) {
                    Surface(
                        shape = RoundedCornerShape(26.dp),
                        color = colors.surface.copy(alpha = 0.34f),
                        contentColor = colors.onPrimaryContainer,
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(16.dp),
                        ) {
                            Box(modifier = Modifier.size(92.dp)) {
                                RecapArtwork(
                                    entry = spotlight,
                                    hq = true,
                                    shape = cookie9,
                                    placeholder = if (spotlightIsArtist) Icons.Rounded.Person else Icons.Rounded.MusicNote,
                                    cover = cover,
                                    modifier = Modifier.fillMaxSize(),
                                )
                                Box(
                                    modifier = Modifier
                                        .align(Alignment.TopStart)
                                        .offset(x = (-6).dp, y = (-6).dp)
                                        .size(34.dp)
                                        .clip(verySunny)
                                        .background(colors.primary),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Text(
                                        "#1",
                                        style = MaterialTheme.typography.labelMedium,
                                        fontWeight = FontWeight.Black,
                                        color = colors.onPrimary,
                                    )
                                }
                            }
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Text(
                                    t(if (spotlightIsArtist) "kopust_story_top_artist_kicker" else "kopust_story_top_track_kicker"),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = colors.onPrimaryContainer.copy(alpha = 0.78f),
                                )
                                Text(
                                    spotlight.title,
                                    style = MaterialTheme.typography.headlineSmallEmphasized,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                if (spotlight.subtitle.isNotBlank()) {
                                    Text(
                                        spotlight.subtitle,
                                        style = MaterialTheme.typography.bodyLarge,
                                        color = colors.onPrimaryContainer.copy(alpha = 0.88f),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                }

                // Compact editorial highlight pills
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (peakSummary != null) {
                        HeroPill(Icons.Rounded.GraphicEq, peakSummary)
                    }
                    data.bySourceList.take(3).forEach { src ->
                        HeroPill(serviceIcon(src.service), src.sourceName)
                    }
                }

                // Bold tactile M3E Story CTA
                Button(
                    onClick = onReplayStory,
                    enabled = replayEnabled,
                    shapes = ButtonDefaults.shapes(),
                    contentPadding = PaddingValues(vertical = 16.dp, horizontal = 24.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Rounded.PlayArrow, contentDescription = null, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(t("kopust_replay"), style = MaterialTheme.typography.titleMediumEmphasized)
                }
            }
        }
    }
}

@Composable
private fun HeroPill(icon: ImageVector, label: String) {
    val colors = MaterialTheme.colorScheme
    Surface(
        shape = CircleShape,
        color = colors.surface.copy(alpha = 0.40f),
        contentColor = colors.onPrimaryContainer,
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(15.dp))
            Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun ExpressiveCountTile(
    value: String,
    label: String,
    icon: ImageVector,
    badgeShape: Shape,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(24.dp),
        color = colors.surfaceContainerHigh,
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(34.dp)
                    .clip(badgeShape)
                    .background(colors.primaryContainer),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    icon,
                    contentDescription = null,
                    tint = colors.onPrimaryContainer,
                    modifier = Modifier.size(17.dp),
                )
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    value,
                    style = MaterialTheme.typography.headlineMediumEmphasized,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    label,
                    style = MaterialTheme.typography.labelMedium,
                    color = colors.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun ExpressiveSectionHeader(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.titleLargeEmphasized,
        modifier = Modifier.padding(start = 18.dp, end = 18.dp, top = 20.dp, bottom = 10.dp),
    )
}

@Composable
private fun BentoBarChartCard(
    title: String,
    peakLabel: String?,
    values: List<Long>,
    axisLabels: List<String>,
    highlightIndex: Int? = null,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    outerPadding: PaddingValues = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
) {
    val max = values.maxOrNull()?.coerceAtLeast(1L) ?: return
    val peak = highlightIndex ?: values.indexOf(max)
    val colors = MaterialTheme.colorScheme
    val burst = MaterialShapes.Burst.toShape()

    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(outerPadding),
        shape = RoundedCornerShape(28.dp),
        color = containerColor,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    title,
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (!peakLabel.isNullOrBlank()) {
                    Surface(
                        shape = CircleShape,
                        color = colors.primary,
                        contentColor = colors.onPrimary,
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                        ) {
                            Box(
                                Modifier
                                    .size(8.dp)
                                    .clip(burst)
                                    .background(colors.onPrimary),
                            )
                            Text(
                                t("kopust_peak_badge", "label" to peakLabel),
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }

            Canvas(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(116.dp),
            ) {
                if (values.isEmpty()) return@Canvas
                val topReserve = 12.dp.toPx()
                val chartHeight = (size.height - topReserve).coerceAtLeast(1f)
                val step = size.width / values.size
                val maxBarWidth = minOf(step, 32.dp.toPx()).coerceAtLeast(1f)
                val barWidth = (step * 0.72f).coerceIn(1f, maxBarWidth)
                val gap = (step - barWidth) / 2f
                val corner = CornerRadius(barWidth / 2f)

                values.forEachIndexed { i, value ->
                    val frac = if (value <= 0L) 0.05f else (value.toFloat() / max.toFloat()).coerceAtLeast(0.10f)
                    val h = chartHeight * frac
                    val left = step * i + gap
                    val top = size.height - h
                    val color = when {
                        value <= 0L -> colors.outlineVariant.copy(alpha = 0.45f)
                        i == peak -> colors.primary
                        else -> colors.primary.copy(alpha = 0.36f)
                    }
                    drawRoundRect(
                        color = color,
                        topLeft = Offset(left, top),
                        size = Size(barWidth, h),
                        cornerRadius = corner,
                    )
                    if (i == peak && value > 0L) {
                        drawCircle(
                            color = colors.tertiary,
                            radius = (barWidth * 0.24f).coerceIn(3.dp.toPx(), 5.dp.toPx()),
                            center = Offset(left + barWidth / 2f, (top - 6.dp.toPx()).coerceAtLeast(4.dp.toPx())),
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                axisLabels.forEach { label ->
                    Text(
                        label,
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.onSurfaceVariant,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }
        }
    }
}

@Composable
private fun SourcesBreakdownCard(
    data: K.ListeningRecap,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    outerPadding: PaddingValues = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
) {
    val total = data.plays.coerceAtLeast(1L)
    val percent = remember { NumberFormat.getPercentInstance() }
    val colors = MaterialTheme.colorScheme
    val badgeShape = MaterialShapes.Cookie7Sided.toShape()

    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(outerPadding),
        shape = RoundedCornerShape(28.dp),
        color = containerColor,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(t("recap_by_source"), style = MaterialTheme.typography.titleLargeEmphasized)
            data.bySourceList.forEach { src ->
                val share = (src.plays.toFloat() / total.toFloat()).coerceIn(0f, 1f)
                val summaryLine = listOfNotNull(
                    t("home_plays", "count" to src.plays),
                    src.listenedMs.takeIf { it > 0L }?.let(::formatDuration),
                ).joinToString(" · ")
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(38.dp)
                                .clip(badgeShape)
                                .background(colors.primaryContainer),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                serviceIcon(src.service),
                                contentDescription = null,
                                tint = colors.onPrimaryContainer,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                src.sourceName,
                                style = MaterialTheme.typography.titleMediumEmphasized,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                summaryLine,
                                style = MaterialTheme.typography.labelMedium,
                                color = colors.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Text(
                            percent.format(share),
                            style = MaterialTheme.typography.titleLargeEmphasized,
                            color = colors.primary,
                        )
                    }
                    LinearWavyProgressIndicator(
                        progress = { share },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }
}

private fun LazyListScope.recapRankingSection(
    title: String,
    entries: List<K.RecapEntry>,
    unified: Boolean,
    activeSourceId: String?,
    kind: RankingKind,
    cover: CoverLoader,
    onOpen: ((String) -> Unit)?,
) {
    if (entries.isEmpty()) return
    item(key = "rank-hdr-$title") { ExpressiveSectionHeader(title) }

    // #1 Featured Expressive Card
    val top = entries.first()
    item(key = "rank-top-$title-${top.source}-${top.title}") {
        TopRankedFeatureCard(
            entry = top,
            unified = unified,
            activeSourceId = activeSourceId,
            kind = kind,
            cover = cover,
            onOpen = onOpen,
        )
    }

    // #2..#10 in real M3E SegmentedListItems
    val rest = entries.drop(1)
    if (rest.isNotEmpty()) {
        itemsIndexed(rest, key = { i, it -> "rank-$title-${i + 2}-${it.source}-${it.title}" }) { idx, entry ->
            val canNavigate = onOpen != null &&
                entry.hasKey() &&
                entry.key.isNotBlank() &&
                (activeSourceId == null || entry.source == activeSourceId)
            val navigableKey = if (canNavigate) entry.key else null
            val supporting = buildList {
                if (entry.subtitle.isNotBlank()) add(entry.subtitle)
                if (unified && entry.sourceName.isNotBlank()) add(entry.sourceName)
            }.joinToString(" · ")
            SegmentedRankRow(
                index = idx,
                total = rest.size,
                rankNumber = idx + 2,
                title = entry.title,
                subtitle = supporting,
                trailingTop = t("home_plays", "count" to entry.plays),
                trailingBottom = entry.listenedMs.takeIf { it > 0L }?.let(::formatDuration),
                leading = rowImage {
                    val artShape = when (kind) {
                        RankingKind.Artist -> MaterialShapes.Cookie9Sided.toShape()
                        RankingKind.Album -> MaterialTheme.shapes.medium
                        RankingKind.Track -> MaterialTheme.shapes.medium
                    }
                    val placeholder = when (kind) {
                        RankingKind.Artist -> Icons.Rounded.Person
                        RankingKind.Album -> Icons.Rounded.Album
                        RankingKind.Track -> Icons.Rounded.MusicNote
                    }
                    RecapArtwork(
                        entry = entry,
                        hq = false,
                        shape = artShape,
                        placeholder = placeholder,
                        cover = cover,
                        modifier = Modifier.size(48.dp),
                    )
                },
                onClick = navigableKey?.let { key -> { onOpen?.invoke(key) } },
            )
        }
    }
}

@Composable
private fun TopRankedFeatureCard(
    entry: K.RecapEntry,
    unified: Boolean,
    activeSourceId: String?,
    kind: RankingKind,
    cover: CoverLoader,
    onOpen: ((String) -> Unit)?,
) {
    val colors = MaterialTheme.colorScheme
    val canNavigate = onOpen != null &&
        entry.hasKey() &&
        entry.key.isNotBlank() &&
        (activeSourceId == null || entry.source == activeSourceId)
    val navigableKey = if (canNavigate) entry.key else null
    val (container, onContainer) = when (kind) {
        RankingKind.Track -> colors.secondaryContainer to colors.onSecondaryContainer
        RankingKind.Artist -> colors.tertiaryContainer to colors.onTertiaryContainer
        RankingKind.Album -> colors.surfaceContainerHigh to colors.onSurface
    }
    val artShape = when (kind) {
        RankingKind.Artist -> MaterialShapes.Cookie12Sided.toShape()
        RankingKind.Album -> MaterialShapes.Arch.toShape()
        RankingKind.Track -> RoundedCornerShape(20.dp)
    }
    val placeholder = when (kind) {
        RankingKind.Artist -> Icons.Rounded.Person
        RankingKind.Album -> Icons.Rounded.Album
        RankingKind.Track -> Icons.Rounded.MusicNote
    }
    val supporting = buildList {
        if (entry.subtitle.isNotBlank()) add(entry.subtitle)
        if (unified && entry.sourceName.isNotBlank()) add(entry.sourceName)
    }.joinToString(" · ")

    val cardContent: @Composable () -> Unit = {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Box(Modifier.size(76.dp)) {
                RecapArtwork(
                    entry = entry,
                    hq = true,
                    shape = artShape,
                    placeholder = placeholder,
                    cover = cover,
                    modifier = Modifier.fillMaxSize(),
                )
                Box(
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .offset(x = (-6).dp, y = (-6).dp)
                        .size(30.dp)
                        .clip(MaterialShapes.VerySunny.toShape())
                        .background(colors.primary),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        "#1",
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.Black,
                        color = colors.onPrimary,
                    )
                }
            }
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(
                    entry.title,
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (supporting.isNotBlank()) {
                    Text(
                        supporting,
                        style = MaterialTheme.typography.bodyMedium,
                        color = onContainer.copy(alpha = 0.82f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    listOfNotNull(
                        t("home_plays", "count" to entry.plays),
                        entry.listenedMs.takeIf { it > 0L }?.let(::formatDuration),
                    ).joinToString(" · "),
                    style = MaterialTheme.typography.labelLargeEmphasized,
                    color = onContainer.copy(alpha = 0.92f),
                )
            }
        }
    }

    val cardModifier = Modifier
        .fillMaxWidth()
        .padding(start = 16.dp, end = 16.dp, bottom = 10.dp)
    if (navigableKey != null) {
        Surface(
            onClick = { onOpen?.invoke(navigableKey) },
            modifier = cardModifier,
            shape = RoundedCornerShape(28.dp),
            color = container,
            contentColor = onContainer,
            content = cardContent,
        )
    } else {
        Surface(
            modifier = cardModifier,
            shape = RoundedCornerShape(28.dp),
            color = container,
            contentColor = onContainer,
            content = cardContent,
        )
    }
}

@Composable
private fun SegmentedRankRow(
    index: Int,
    total: Int,
    title: String,
    subtitle: String,
    trailingTop: String,
    trailingBottom: String?,
    leading: (@Composable () -> Unit)?,
    onClick: (() -> Unit)?,
    rankNumber: Int = index + 1,
) {
    val shapes = ListItemDefaults.segmentedShapes(index, total)
    val colors = ListItemDefaults.segmentedColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)
    val rowMod = Modifier
        .fillMaxWidth()
        .padding(horizontal = 16.dp)
        .padding(bottom = ListItemDefaults.SegmentedGap)

    val lead: @Composable () -> Unit = {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(28.dp)
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "$rankNumber",
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            leading?.invoke()
        }
    }
    val trail: @Composable () -> Unit = {
        Column(horizontalAlignment = Alignment.End) {
            Text(trailingTop, style = MaterialTheme.typography.labelLargeEmphasized)
            if (!trailingBottom.isNullOrBlank()) {
                Text(
                    trailingBottom,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
    val support: (@Composable () -> Unit)? = subtitle.takeIf { it.isNotBlank() }?.let {
        { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }

    if (onClick != null) {
        SegmentedListItem(
            onClick = onClick,
            modifier = rowMod,
            shapes = shapes,
            colors = colors,
            leadingContent = lead,
            supportingContent = support,
            trailingContent = trail,
        ) {
            Text(title, style = MaterialTheme.typography.titleSmallEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    } else {
        SegmentedListItem(
            modifier = rowMod,
            shapes = shapes,
            colors = colors,
            leadingContent = lead,
            supportingContent = support,
            trailingContent = trail,
        ) {
            Text(title, style = MaterialTheme.typography.titleSmallEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun RecapArtwork(
    entry: K.RecapEntry,
    hq: Boolean,
    shape: Shape,
    placeholder: ImageVector,
    cover: CoverLoader,
    modifier: Modifier,
) {
    if (entry.hasArtwork() && entry.artwork.hasTarget()) {
        Cover(
            art = Art.Target(entry.artwork.target),
            hq = hq,
            cover = cover,
            shape = shape,
            modifier = modifier,
            placeholder = placeholder,
        )
    } else {
        Box(
            modifier = modifier
                .clip(shape)
                .background(MaterialTheme.colorScheme.surfaceContainerHighest),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                placeholder,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.fillMaxSize(0.45f),
            )
        }
    }
}

internal fun LazyListScope.historyContent(
    rows: List<K.ListenLogEntry>,
    loading: Boolean,
    error: String?,
    hasMore: Boolean,
    cover: CoverLoader,
    onLoadMore: () -> Unit,
    onRetry: () -> Unit,
) {
    if (loading && rows.isEmpty()) {
        item(key = "hist-loading") { Centered(PaddingValues(32.dp)) { LoadingIndicator() } }
        return
    }
    if (error != null && rows.isEmpty()) {
        item(key = "hist-error") { ActivityErrorState(error, onRetry) }
        return
    }
    if (rows.isEmpty()) {
        item(key = "hist-empty") {
            Centered(PaddingValues(32.dp)) {
                Text(t("recap_empty"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        return
    }

    item(key = "hist-spacer") { Spacer(Modifier.height(6.dp)) }

    itemsIndexed(rows, key = { i, it -> "hist-$i-${it.id}" }) { index, entry ->
        val shapes = ListItemDefaults.segmentedShapes(index, rows.size)
        val itemColors = ListItemDefaults.segmentedColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)
        val timeLabel = if (entry.undated) {
            t("kopust_undated")
        } else {
            formatLocalTimestamp(entry.playedAt, entry.utcOffset)
        }
        val originBadge = when (entry.origin) {
            "remote" -> t("kopust_origin_remote")
            "import" -> t("kopust_origin_import")
            "sync" -> t("kopust_origin_sync")
            else -> ""
        }
        val subtitle = listOf(entry.artist, entry.album)
            .filter { it.isNotBlank() }
            .joinToString(" · ")
        val metaLine = listOf(timeLabel, entry.sourceName)
            .filter { it.isNotBlank() }
            .joinToString(" · ")

        SegmentedListItem(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .padding(bottom = ListItemDefaults.SegmentedGap),
            shapes = shapes,
            colors = itemColors,
            overlineContent = {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        metaLine,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (originBadge.isNotBlank()) {
                        Surface(
                            shape = CircleShape,
                            color = MaterialTheme.colorScheme.secondaryContainer,
                            contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                        ) {
                            Text(
                                originBadge,
                                style = MaterialTheme.typography.labelSmall,
                                modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
                            )
                        }
                    }
                }
            },
            supportingContent = subtitle.takeIf { it.isNotBlank() }?.let {
                { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            },
            leadingContent = rowImage {
                if (entry.hasArtwork() && entry.artwork.hasTarget()) {
                    Cover(
                        art = Art.Target(entry.artwork.target),
                        hq = false,
                        cover = cover,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.size(48.dp),
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .size(48.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            Icons.Rounded.MusicNote,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            },
            trailingContent = entry.durationMs.takeIf { it > 0L }?.let { ms ->
                {
                    val secs = ms / 1000L
                    Text(
                        "%d:%02d".format(secs / 60, secs % 60),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
        ) {
            Text(
                entry.title.ifBlank { entry.trackKey },
                style = MaterialTheme.typography.titleSmallEmphasized,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }

    if (loading) {
        item(key = "hist-more-loading") { Centered(PaddingValues(16.dp)) { LoadingIndicator() } }
    } else if (error != null) {
        item(key = "hist-more-error") { ActivityErrorState(error, onRetry) }
    } else if (hasMore) {
        item(key = "hist-more-btn") {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(16.dp),
                contentAlignment = Alignment.Center,
            ) {
                FilledTonalButton(onClick = onLoadMore, shapes = ButtonDefaults.shapes()) {
                    Text(t("kopust_load_more"), style = MaterialTheme.typography.labelLargeEmphasized)
                }
            }
        }
    }
}

private enum class StoryCardKind {
    TimeAndPlays,
    TopTrack,
    TopArtist,
    Rhythm,
    Sources,
    Summary,
}

@Composable
private fun KopustStoryDialog(
    data: K.ListeningRecap,
    cover: CoverLoader,
    onDismiss: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        KopustStorySurface(data = data, cover = cover, initialPage = 0, onDismiss = onDismiss)
    }
}

@Composable
internal fun KopustStorySurface(
    data: K.ListeningRecap,
    cover: CoverLoader,
    initialPage: Int = 0,
    onDismiss: () -> Unit,
) {
    val cards = remember(data) {
        buildList {
            add(StoryCardKind.TimeAndPlays)
            if (data.topTracksCount > 0) add(StoryCardKind.TopTrack)
            if (data.topArtistsCount > 0) add(StoryCardKind.TopArtist)
            if (data.byHourList.any { it > 0L } || data.activeDays > 0) add(StoryCardKind.Rhythm)
            if (data.bySourceCount > 0) add(StoryCardKind.Sources)
            add(StoryCardKind.Summary)
        }
    }
    val pager = rememberPagerState(initialPage = initialPage.coerceIn(0, (cards.size - 1).coerceAtLeast(0))) { cards.size }
    val scope = rememberCoroutineScope()
    val colors = MaterialTheme.colorScheme
    val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val latestCards by rememberUpdatedState(cards)
    val latestOnDismiss by rememberUpdatedState(onDismiss)

    fun navigate(delta: Int) {
        val next = pager.currentPage + delta
        if (next in latestCards.indices) {
            scope.launch { pager.animateScrollToPage(next) }
        } else if (delta > 0) {
            latestOnDismiss()
        }
    }

    val currentCard = cards.getOrNull(pager.currentPage)
    val (surfaceColor, contentColor, accentColor) = when (currentCard) {
        StoryCardKind.TimeAndPlays -> Triple(colors.primaryContainer, colors.onPrimaryContainer, colors.primary)
        StoryCardKind.TopTrack -> Triple(colors.secondaryContainer, colors.onSecondaryContainer, colors.primary)
        StoryCardKind.TopArtist -> Triple(colors.tertiaryContainer, colors.onTertiaryContainer, colors.tertiary)
        StoryCardKind.Rhythm -> Triple(colors.surfaceContainerHigh, colors.onSurface, colors.primary)
        StoryCardKind.Sources -> Triple(colors.surfaceContainerHighest, colors.onSurface, colors.primary)
        else -> Triple(colors.primaryContainer, colors.onPrimaryContainer, colors.primary)
    }
    val onAccentColor = if (currentCard == StoryCardKind.TopArtist) colors.onTertiary else colors.onPrimary
    val view = LocalView.current
    val lightBars = surfaceColor.luminance() >= 0.5f
    SideEffect {
        val dialogWindow = (view.parent as? DialogWindowProvider)?.window ?: return@SideEffect
        val controller = WindowCompat.getInsetsController(dialogWindow, view)
        controller.isAppearanceLightStatusBars = lightBars
        controller.isAppearanceLightNavigationBars = lightBars
    }
    val backdropShape = when (currentCard) {
        StoryCardKind.TimeAndPlays -> MaterialShapes.Cookie12Sided.toShape()
        StoryCardKind.TopTrack -> MaterialShapes.Burst.toShape()
        StoryCardKind.TopArtist -> MaterialShapes.Clover4Leaf.toShape()
        StoryCardKind.Rhythm -> MaterialShapes.VerySunny.toShape()
        StoryCardKind.Sources -> MaterialShapes.Gem.toShape()
        else -> MaterialShapes.Cookie9Sided.toShape()
    }

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = surfaceColor,
        contentColor = contentColor,
    ) {
        Box(Modifier.fillMaxSize()) {
            // Giant expressive M3E poster silhouette behind the story content
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .offset(x = 90.dp, y = (-60).dp)
                    .size(310.dp)
                    .clip(backdropShape)
                    .background(accentColor.copy(alpha = 0.14f)),
            )
            Box(
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .offset(x = (-80).dp, y = 80.dp)
                    .size(240.dp)
                    .clip(MaterialShapes.Sunny.toShape())
                    .background(contentColor.copy(alpha = 0.06f)),
            )

            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .safeDrawingPadding()
                    .padding(horizontal = 22.dp, vertical = 16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                // Clean pill story segments (no stop dots)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    cards.indices.forEach { i ->
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .height(5.dp)
                                .clip(CircleShape)
                                .background(
                                    if (i <= pager.currentPage) contentColor else contentColor.copy(alpha = 0.22f),
                                ),
                        )
                    }
                }

                // Story top bar
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(34.dp)
                                .clip(MaterialShapes.Cookie9Sided.toShape())
                                .background(accentColor),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                Icons.Rounded.AutoAwesome,
                                contentDescription = null,
                                tint = onAccentColor,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                        Column {
                            Text(t("kopust_title"), style = MaterialTheme.typography.titleMediumEmphasized)
                            Text(
                                periodLabel(data.period),
                                style = MaterialTheme.typography.labelMedium,
                                color = contentColor.copy(alpha = 0.78f),
                            )
                        }
                    }
                    FilledTonalIconButton(
                        onClick = onDismiss,
                        shapes = IconButtonDefaults.shapes(),
                    ) {
                        Icon(Icons.Rounded.Close, contentDescription = t("close"))
                    }
                }

                // Swipeable & tappable cards
                HorizontalPager(
                    state = pager,
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .pointerInput(cards, isRtl) {
                            detectTapGestures { offset ->
                                val isPrev = if (isRtl) {
                                    offset.x > size.width * 0.68f
                                } else {
                                    offset.x < size.width * 0.32f
                                }
                                if (isPrev) navigate(-1) else navigate(1)
                            }
                        },
                ) { index ->
                    val kind = cards.getOrNull(index) ?: return@HorizontalPager
                    StoryCardBody(
                        kind = kind,
                        data = data,
                        cover = cover,
                        contentColor = contentColor,
                    )
                }

                // Expressive bottom controls
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FilledTonalButton(
                        onClick = { navigate(-1) },
                        enabled = pager.currentPage > 0,
                        shapes = ButtonDefaults.shapes(),
                        contentPadding = PaddingValues(vertical = 14.dp, horizontal = 22.dp),
                    ) {
                        Text(t("kopust_story_back"), style = MaterialTheme.typography.titleSmallEmphasized)
                    }
                    Button(
                        onClick = { navigate(1) },
                        shapes = ButtonDefaults.shapes(),
                        contentPadding = PaddingValues(vertical = 14.dp, horizontal = 24.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(
                            t(if (pager.currentPage == cards.lastIndex) "close" else "kopust_story_next"),
                            style = MaterialTheme.typography.titleSmallEmphasized,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun StoryCardBody(
    kind: StoryCardKind,
    data: K.ListeningRecap,
    cover: CoverLoader,
    contentColor: Color,
) {
    val scroll = rememberScrollState()
    val colors = MaterialTheme.colorScheme
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp, Alignment.CenterVertically),
    ) {
        when (kind) {
            StoryCardKind.TimeAndPlays -> {
                Text(t("kopust_story_time_kicker"), style = MaterialTheme.typography.titleLargeEmphasized)
                Text(
                    formatDuration(data.listenedMs),
                    style = MaterialTheme.typography.displayLargeEmphasized,
                )
                Text(
                    t("home_plays", "count" to data.plays),
                    style = MaterialTheme.typography.headlineMediumEmphasized,
                    color = contentColor.copy(alpha = 0.85f),
                )
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    StoryStatPill(formatNumber(data.tracks), t("tracks"), contentColor, Modifier.weight(1f))
                    StoryStatPill(formatNumber(data.artists), t("artists"), contentColor, Modifier.weight(1f))
                    StoryStatPill(formatNumber(data.albums), t("albums"), contentColor, Modifier.weight(1f))
                }
            }

            StoryCardKind.TopTrack -> {
                val track = data.topTracksList.firstOrNull() ?: return
                Text(t("kopust_story_top_track_kicker"), style = MaterialTheme.typography.titleLargeEmphasized)
                Box(
                    modifier = Modifier
                        .widthIn(max = 300.dp)
                        .fillMaxWidth(0.82f)
                        .aspectRatio(1f)
                        .align(Alignment.CenterHorizontally),
                ) {
                    RecapArtwork(
                        entry = track,
                        hq = true,
                        shape = MaterialShapes.Arch.toShape(),
                        placeholder = Icons.Rounded.MusicNote,
                        cover = cover,
                        modifier = Modifier.fillMaxSize(),
                    )
                    Box(
                        modifier = Modifier
                            .align(Alignment.BottomEnd)
                            .offset(x = 8.dp, y = 8.dp)
                            .size(64.dp)
                            .clip(MaterialShapes.VerySunny.toShape())
                            .background(colors.primary),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            "#1",
                            style = MaterialTheme.typography.titleLargeEmphasized,
                            color = colors.onPrimary,
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        track.title,
                        style = MaterialTheme.typography.displaySmallEmphasized,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (track.subtitle.isNotBlank()) {
                        Text(track.subtitle, style = MaterialTheme.typography.headlineSmall)
                    }
                    Text(
                        listOfNotNull(
                            t("home_plays", "count" to track.plays),
                            track.listenedMs.takeIf { it > 0L }?.let(::formatDuration),
                        ).joinToString(" · "),
                        style = MaterialTheme.typography.titleMediumEmphasized,
                        color = contentColor.copy(alpha = 0.82f),
                    )
                }
            }

            StoryCardKind.TopArtist -> {
                val artist = data.topArtistsList.firstOrNull() ?: return
                Text(t("kopust_story_top_artist_kicker"), style = MaterialTheme.typography.titleLargeEmphasized)
                Box(
                    modifier = Modifier
                        .widthIn(max = 300.dp)
                        .fillMaxWidth(0.78f)
                        .aspectRatio(1f)
                        .align(Alignment.CenterHorizontally),
                ) {
                    RecapArtwork(
                        entry = artist,
                        hq = true,
                        shape = MaterialShapes.Cookie12Sided.toShape(),
                        placeholder = Icons.Rounded.Person,
                        cover = cover,
                        modifier = Modifier.fillMaxSize(),
                    )
                    Box(
                        modifier = Modifier
                            .align(Alignment.TopStart)
                            .size(58.dp)
                            .clip(MaterialShapes.Burst.toShape())
                            .background(colors.tertiary),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            "#1",
                            style = MaterialTheme.typography.titleMediumEmphasized,
                            color = colors.onTertiary,
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        artist.title,
                        style = MaterialTheme.typography.displaySmallEmphasized,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        listOfNotNull(
                            t("home_plays", "count" to artist.plays),
                            artist.listenedMs.takeIf { it > 0L }?.let(::formatDuration),
                        ).joinToString(" · "),
                        style = MaterialTheme.typography.titleMediumEmphasized,
                        color = contentColor.copy(alpha = 0.85f),
                    )
                }
            }

            StoryCardKind.Rhythm -> {
                Text(t("kopust_story_rhythm_kicker"), style = MaterialTheme.typography.titleLargeEmphasized)
                val peak = formatPeak(data)
                if (peak != null) {
                    Text(peak, style = MaterialTheme.typography.headlineLargeEmphasized)
                }
                if (data.byHourList.size == 24 && data.byHourList.any { it > 0L }) {
                    val peakHour = peakHourIndex(data.byHourList)
                    BentoBarChartCard(
                        title = t("recap_by_hour"),
                        peakLabel = t("recap_peak_hour", "hour" to "%02d".format(peakHour)),
                        values = data.byHourList,
                        axisLabels = listOf("00:00", "06:00", "12:00", "18:00", "23:00"),
                        highlightIndex = peakHour,
                        containerColor = colors.surface.copy(alpha = 0.55f),
                        outerPadding = PaddingValues(0.dp),
                    )
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    StoryStatPill(
                        formatNumber(data.longestStreakDays.toLong()),
                        t("recap_streak"),
                        contentColor,
                        Modifier.weight(1f),
                    )
                    StoryStatPill(
                        formatNumber(data.activeDays.toLong()),
                        t("recap_active_days"),
                        contentColor,
                        Modifier.weight(1f),
                    )
                }
            }

            StoryCardKind.Sources -> {
                Text(t("kopust_story_sources_kicker"), style = MaterialTheme.typography.titleLargeEmphasized)
                SourcesBreakdownCard(
                    data = data,
                    containerColor = colors.surface.copy(alpha = 0.55f),
                    outerPadding = PaddingValues(0.dp),
                )
            }

            StoryCardKind.Summary -> {
                Text(t("kopust_story_summary_kicker"), style = MaterialTheme.typography.titleLargeEmphasized)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    data.topTracksList.firstOrNull()?.let { track ->
                        RecapArtwork(
                            entry = track,
                            hq = true,
                            shape = MaterialShapes.Cookie9Sided.toShape(),
                            placeholder = Icons.Rounded.MusicNote,
                            cover = cover,
                            modifier = Modifier.size(100.dp),
                        )
                    }
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(
                            formatDuration(data.listenedMs),
                            style = MaterialTheme.typography.displaySmallEmphasized,
                        )
                        Text(
                            t("home_plays", "count" to data.plays),
                            style = MaterialTheme.typography.titleMediumEmphasized,
                        )
                        if (data.longestStreakDays > 0) {
                            Text(
                                t("recap_streak_days", "count" to data.longestStreakDays),
                                style = MaterialTheme.typography.bodyMedium,
                                color = contentColor.copy(alpha = 0.85f),
                            )
                        }
                    }
                }
                if (data.topTracksCount > 0) {
                    Surface(
                        shape = RoundedCornerShape(26.dp),
                        color = colors.surface.copy(alpha = 0.42f),
                        contentColor = contentColor,
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(18.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(t("recap_top_tracks"), style = MaterialTheme.typography.labelLargeEmphasized)
                            data.topTracksList.take(3).forEachIndexed { idx, track ->
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        "#${idx + 1}  ${track.title}",
                                        style = MaterialTheme.typography.titleMediumEmphasized,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    Text(
                                        t("home_plays", "count" to track.plays),
                                        style = MaterialTheme.typography.labelLarge,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StoryStatPill(value: String, label: String, contentColor: Color, modifier: Modifier) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surface.copy(alpha = 0.36f),
        contentColor = contentColor,
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                value,
                style = MaterialTheme.typography.headlineSmallEmphasized,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                label,
                style = MaterialTheme.typography.labelSmall,
                color = contentColor.copy(alpha = 0.82f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

private fun peakHourIndex(byHour: List<Long>): Int {
    val maxVal = byHour.maxOrNull() ?: 0L
    return byHour.indexOfLast { it == maxVal }.coerceIn(0, 23)
}

private fun formatDuration(ms: Long): String {
    val secs = (ms / 1000L).coerceAtLeast(0L)
    return when {
        secs < 60L -> t("kopust_seconds", "count" to secs)
        secs < 3600L -> t("listening_minutes", "count" to secs / 60L)
        else -> t("listening_hours", "hours" to "%.1f".format(secs / 3600.0))
    }
}

private fun formatNumber(value: Long): String = NumberFormat.getIntegerInstance().format(value)

private fun periodLabel(period: K.RecapPeriod): String = when (period) {
    K.RecapPeriod.RECAP_PERIOD_DAY -> t("recap_period_day")
    K.RecapPeriod.RECAP_PERIOD_WEEK -> t("recap_period_week")
    K.RecapPeriod.RECAP_PERIOD_MONTH -> t("recap_period_month")
    K.RecapPeriod.RECAP_PERIOD_YEAR -> t("recap_period_year")
    K.RecapPeriod.RECAP_PERIOD_ALL_TIME -> t("recap_period_all_time")
    else -> t("recap_period_month")
}

private fun formatPeak(data: K.ListeningRecap): String? {
    if (!data.hasPeak()) return null
    val peak = data.peak
    if (peak.plays == 0L) return null
    return when (peak.unit) {
        K.RecapUnit.RECAP_UNIT_HOUR ->
            "${t("recap_busiest_hour")}: ${t("recap_peak_hour", "hour" to "%02d".format(peak.hour))}"
        K.RecapUnit.RECAP_UNIT_DAY -> {
            val month = t("recap_month", "month" to peak.month)
            "${t("recap_busiest_day")}: ${t("recap_peak_day", "month" to month, "day" to peak.day)}"
        }
        K.RecapUnit.RECAP_UNIT_MONTH -> {
            val month = t("recap_month", "month" to peak.month)
            "${t("recap_busiest_month")}: ${t("recap_peak_month", "month" to month, "year" to peak.year)}"
        }
        else -> null
    }
}

private fun formatLocalTimestamp(playedAt: Long, utcOffset: Long): String {
    if (playedAt <= 0L) return ""
    return runCatching {
        val formatter = DateTimeFormatter
            .ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
            .withLocale(Locale.getDefault())
        val offset = ZoneOffset.ofTotalSeconds(utcOffset.toInt().coerceIn(-64_800, 64_800))
        Instant.ofEpochSecond(playedAt).atOffset(offset).format(formatter)
    }.getOrDefault("")
}

private fun serviceIcon(service: String): ImageVector = when (service.lowercase()) {
    "local" -> Icons.Rounded.Folder
    "jellyfin", "subsonic", "nextcloud", "smb" -> Icons.Rounded.Storage
    "spotify", "ytmusic", "apple_music" -> Icons.Rounded.Cloud
    else -> Icons.Rounded.LibraryMusic
}
