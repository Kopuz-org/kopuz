@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class,
)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.MenuOpen
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Menu
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalToggleButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SliderState
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kopuz.v1.KopuzOuterClass.JobProgress
import kopuz.v1.KopuzOuterClass.LoopMode
import kopuz.v1.KopuzOuterClass.OfflineMode
import kopuz.v1.KopuzOuterClass.Phase
import kopuz.v1.KopuzOuterClass.PlayerState
import kopuz.v1.KopuzOuterClass.PlaylistCapability
import kopuz.v1.KopuzOuterClass.PlaylistInfo
import kopuz.v1.KopuzOuterClass.QueueItem
import kopuz.v1.KopuzOuterClass.SourceCapabilities
import kopuz.v1.KopuzOuterClass.SourceInfo
import kopuz.v1.KopuzOuterClass.TrackInfo
import kotlinx.coroutines.flow.StateFlow
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.Playhead
import kotlin.math.PI
import kotlin.math.sin

/** True when the app is presenting the Qt-inspired desktop workspace on tablet screens. */
internal val LocalDesktopTablet = compositionLocalOf { false }

internal enum class DesktopSidePane { Queue, Lyrics }

internal data class DesktopNavDestination(
    val id: String,
    val label: String,
    val icon: ImageVector,
    val selected: Boolean,
    val onClick: () -> Unit,
)

/**
 * Desktop-style workspace shell for tablets (`screenWidthDp >= 600`), replicating the Qt Quick
 * frontend's Material 3 Expressive frame: top navigation + search bar, collapsible sidebar with
 * playlists, rounded elevated stage with ambient wash, right-hand Queue / Lyrics side pane, and a
 * full-width bottom player bar.
 */
@Composable
internal fun TabletDesktopShell(
    viewModel: KopuzViewModel,
    destinations: List<DesktopNavDestination>,
    playlists: List<PlaylistInfo>,
    activePlaylistId: String?,
    settingsSelected: Boolean,
    canGoBack: Boolean,
    onBack: () -> Unit,
    onOpenPlaylist: (PlaylistInfo) -> Unit,
    onOpenSettings: () -> Unit,
    onSearchQuery: (String) -> Unit,
    sources: List<SourceInfo>,
    capabilities: SourceCapabilities,
    track: TrackInfo?,
    player: PlayerState?,
    playhead: StateFlow<Playhead>,
    favorite: Boolean,
    queue: List<QueueItem>,
    actions: TrackActions,
    offlineMode: OfflineMode?,
    activeJob: JobProgress?,
    snackbar: SnackbarHostState,
    onOpenNowPlaying: () -> Unit,
    content: @Composable BoxScope.() -> Unit,
) {
    val screenWidthDp = LocalConfiguration.current.screenWidthDp
    val defaultExpanded = screenWidthDp >= 900
    var railExpanded by rememberSaveable(defaultExpanded) { mutableStateOf(defaultExpanded) }
    var sidePane by rememberSaveable { mutableStateOf<DesktopSidePane?>(null) }
    var searchText by rememberSaveable { mutableStateOf("") }
    var creatingPlaylist by remember { mutableStateOf(false) }

    if (creatingPlaylist) {
        NameDialog(
            title = t("add_playlist"),
            initial = "",
            confirm = t("create"),
            onDismiss = { creatingPlaylist = false },
            onConfirm = { name ->
                creatingPlaylist = false
                viewModel.createPlaylist(name, emptyList())
            },
        )
    }

    val colors = MaterialTheme.colorScheme
    val kopuz = kopuzLook()
    val frameColor = if (kopuz) colors.background else colors.surfaceContainer
    val stageColor = colors.surface
    val canCreatePlaylists = capabilities.playlists != PlaylistCapability.PLAYLIST_CAPABILITY_NONE
    val sidePaneWidth = (screenWidthDp * 0.30f).dp.coerceIn(280.dp, 360.dp)

    Surface(
        modifier = Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)),
        color = frameColor,
    ) {
        Column(Modifier.fillMaxSize()) {
            DesktopTopBar(
                railExpanded = railExpanded,
                onToggleRail = { railExpanded = !railExpanded },
                canGoBack = canGoBack,
                onBack = onBack,
                searchText = searchText,
                onSearchChange = { next ->
                    searchText = next
                    onSearchQuery(next)
                },
                hasTrack = track != null,
                sidePane = sidePane,
                onTogglePane = { target -> sidePane = if (sidePane == target) null else target },
            )

            Row(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
            ) {
                DesktopNavSidebar(
                    expanded = railExpanded,
                    sources = sources,
                    onSelectSource = viewModel::selectSource,
                    destinations = destinations,
                    playlists = playlists,
                    activePlaylistId = activePlaylistId,
                    canCreatePlaylists = canCreatePlaylists,
                    cover = viewModel::cover,
                    settingsSelected = settingsSelected,
                    onOpenPlaylist = onOpenPlaylist,
                    onCreatePlaylist = { creatingPlaylist = true },
                    onOpenSettings = onOpenSettings,
                )

                // Rounded main workspace stage (matches Main.qml's 24dp surface card + ambient tint).
                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .padding(
                            start = 6.dp,
                            end = if (sidePane != null) 8.dp else 12.dp,
                            top = 2.dp,
                            bottom = 6.dp,
                        ),
                    shape = if (kopuz) RoundedCornerShape(12.dp) else RoundedCornerShape(24.dp),
                    color = stageColor,
                ) {
                    Box(Modifier.fillMaxSize()) {
                        if (!kopuz) {
                            Box(
                                Modifier
                                    .fillMaxWidth()
                                    .height(220.dp)
                                    .background(
                                        Brush.verticalGradient(
                                            0f to colors.primary.copy(alpha = 0.11f),
                                            1f to Color.Transparent,
                                        ),
                                    ),
                            )
                        }
                        Column(Modifier.fillMaxSize()) {
                            if (offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED) {
                                Banner(t("offline_mode_on"), t("offline_mode_turn_off")) {
                                    viewModel.setOffline(false)
                                }
                            }
                            activeJob?.let { job -> JobBar(job) }
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .fillMaxWidth(),
                                content = content,
                            )
                        }
                        SnackbarHost(
                            hostState = snackbar,
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .padding(bottom = 12.dp),
                        )
                    }
                }

                // Collapsible right-hand Queue / Lyrics pane (matches SidePane.qml).
                AnimatedVisibility(
                    visible = sidePane != null,
                    enter = expandHorizontally(
                        animationSpec = MaterialTheme.motionScheme.fastSpatialSpec(),
                        expandFrom = Alignment.End,
                    ) + fadeIn(MaterialTheme.motionScheme.fastEffectsSpec()),
                    exit = shrinkHorizontally(
                        animationSpec = MaterialTheme.motionScheme.fastSpatialSpec(),
                        shrinkTowards = Alignment.End,
                    ) + fadeOut(MaterialTheme.motionScheme.fastEffectsSpec()),
                ) {
                    val activePane = sidePane ?: DesktopSidePane.Queue
                    DesktopRightSidePane(
                        pane = activePane,
                        width = sidePaneWidth,
                        track = track,
                        player = player,
                        queue = queue,
                        viewModel = viewModel,
                        actions = actions,
                        onClose = { sidePane = null },
                    )
                }
            }

            DesktopPlayerBar(
                track = track,
                player = player,
                playhead = playhead,
                favorite = favorite,
                cover = viewModel::cover,
                sidePane = sidePane,
                onTogglePane = { target -> sidePane = if (sidePane == target) null else target },
                onToggleFavorite = { track?.let { viewModel.toggleFavorite(it.key) } },
                onTogglePlay = viewModel::toggle,
                onPrevious = viewModel::previous,
                onNext = viewModel::next,
                onToggleShuffle = viewModel::toggleShuffle,
                onCycleLoop = viewModel::cycleLoop,
                onSeek = viewModel::seek,
                onOpenArtist = { track?.let { actions.openArtist?.invoke(it) } },
                onOpenNowPlaying = onOpenNowPlaying,
            )
        }
    }
}

@Composable
private fun DesktopTopBar(
    railExpanded: Boolean,
    onToggleRail: () -> Unit,
    canGoBack: Boolean,
    onBack: () -> Unit,
    searchText: String,
    onSearchChange: (String) -> Unit,
    hasTrack: Boolean,
    sidePane: DesktopSidePane?,
    onTogglePane: (DesktopSidePane) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val haptics = rememberHaptics()

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .windowInsetsPadding(WindowInsets.statusBars.only(WindowInsetsSides.Top))
            .height(60.dp)
            .padding(horizontal = 16.dp),
    ) {
        // Left: sidebar toggle + back button (matches MaterialTopBar.qml).
        Row(
            modifier = Modifier.align(Alignment.CenterStart),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            IconButton(
                onClick = { haptics.tick(); onToggleRail() },
                shapes = IconButtonDefaults.shapes(),
            ) {
                Icon(
                    if (railExpanded) Icons.AutoMirrored.Rounded.MenuOpen else Icons.Rounded.Menu,
                    contentDescription = t("more_options"),
                )
            }
            IconButton(
                onClick = { haptics.tick(); onBack() },
                enabled = canGoBack,
                shapes = IconButtonDefaults.shapes(),
            ) {
                Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = t("go_back"))
            }
        }

        // Center: Material 3 pill search bar, truly centered in the top bar.
        Surface(
            modifier = Modifier
                .align(Alignment.Center)
                .padding(horizontal = 112.dp)
                .widthIn(min = 220.dp, max = 560.dp)
                .fillMaxWidth()
                .height(44.dp),
            shape = CircleShape,
            color = colors.surfaceContainerHigh,
        ) {
            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(start = 16.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    Icons.Rounded.Search,
                    contentDescription = null,
                    tint = colors.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
                Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                    if (searchText.isEmpty()) {
                        Text(
                            t("search_placeholder"),
                            style = MaterialTheme.typography.bodyMedium,
                            color = colors.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    BasicTextField(
                        value = searchText,
                        onValueChange = onSearchChange,
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(color = colors.onSurface),
                        cursorBrush = SolidColor(colors.primary),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { onSearchChange(searchText) }),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (searchText.isNotEmpty()) {
                    IconButton(
                        onClick = { onSearchChange("") },
                        modifier = Modifier.size(34.dp),
                    ) {
                        Icon(
                            Icons.Rounded.Close,
                            contentDescription = t("clear"),
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
        }

        // Right: flush Lyrics + Queue side-pane toggles (matches MaterialTopBar.qml).
        Row(
            modifier = Modifier.align(Alignment.CenterEnd),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            IconToggleButton(
                checked = sidePane == DesktopSidePane.Lyrics,
                onCheckedChange = { haptics.tick(); onTogglePane(DesktopSidePane.Lyrics) },
                enabled = hasTrack,
                shapes = IconButtonDefaults.toggleableShapes(),
            ) {
                Icon(
                    Icons.Rounded.Lyrics,
                    contentDescription = t("lyrics"),
                    tint = if (sidePane == DesktopSidePane.Lyrics) colors.primary else colors.onSurfaceVariant,
                )
            }
            IconToggleButton(
                checked = sidePane == DesktopSidePane.Queue,
                onCheckedChange = { haptics.tick(); onTogglePane(DesktopSidePane.Queue) },
                shapes = IconButtonDefaults.toggleableShapes(),
            ) {
                Icon(
                    Icons.AutoMirrored.Rounded.QueueMusic,
                    contentDescription = t("queue_next_up"),
                    tint = if (sidePane == DesktopSidePane.Queue) colors.primary else colors.onSurfaceVariant,
                )
            }
        }
    }
}

private fun sourceIconFor(source: SourceInfo): ImageVector =
    if (source.id == "local" || source.id.startsWith("local")) Icons.Rounded.Folder else Icons.Rounded.Cloud

@Composable
private fun SidebarSourceButton(
    expanded: Boolean,
    sources: List<SourceInfo>,
    onSelectSource: (SourceInfo) -> Unit,
) {
    val activeSource = remember(sources) { sources.firstOrNull { it.active } ?: sources.firstOrNull() } ?: return
    val colors = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = 10.dp),
        contentAlignment = if (expanded) Alignment.CenterStart else Alignment.Center,
    ) {
        if (expanded) {
            Surface(
                onClick = { if (sources.size > 1) menu = true },
                modifier = Modifier
                    .fillMaxWidth()
                    .height(54.dp),
                shape = RoundedCornerShape(16.dp),
                color = colors.surfaceContainerHigh,
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(34.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(colors.surfaceContainerHighest),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            sourceIconFor(activeSource),
                            contentDescription = null,
                            tint = colors.primary,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            activeSource.name.ifBlank { activeSource.id },
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (activeSource.hasDetail() && activeSource.detail.isNotBlank()) {
                            Text(
                                activeSource.detail,
                                style = MaterialTheme.typography.labelSmall,
                                color = colors.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    if (sources.size > 1) {
                        Icon(
                            Icons.Rounded.ExpandMore,
                            contentDescription = null,
                            tint = colors.onSurfaceVariant,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
        } else {
            Surface(
                onClick = { if (sources.size > 1) menu = true },
                modifier = Modifier.size(44.dp),
                shape = RoundedCornerShape(14.dp),
                color = colors.surfaceContainerHigh,
            ) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Icon(
                        sourceIconFor(activeSource),
                        contentDescription = activeSource.name.ifBlank { activeSource.id },
                        tint = colors.primary,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }

        if (sources.size > 1) {
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                sources.forEach { source ->
                    DropdownMenuItem(
                        text = {
                            Text(
                                source.name.ifBlank { source.id },
                                fontWeight = if (source.active) FontWeight.Bold else FontWeight.Normal,
                            )
                        },
                        leadingIcon = {
                            Icon(
                                sourceIconFor(source),
                                null,
                                tint = if (source.active) colors.primary else colors.onSurfaceVariant,
                            )
                        },
                        onClick = {
                            menu = false
                            if (!source.active) onSelectSource(source)
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun DesktopNavSidebar(
    expanded: Boolean,
    sources: List<SourceInfo>,
    onSelectSource: (SourceInfo) -> Unit,
    destinations: List<DesktopNavDestination>,
    playlists: List<PlaylistInfo>,
    activePlaylistId: String?,
    canCreatePlaylists: Boolean,
    cover: CoverLoader,
    settingsSelected: Boolean,
    onOpenPlaylist: (PlaylistInfo) -> Unit,
    onCreatePlaylist: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    val width by animateDpAsState(
        targetValue = if (expanded) 240.dp else 84.dp,
        animationSpec = MaterialTheme.motionScheme.fastSpatialSpec(),
        label = "railWidth",
    )
    val colors = MaterialTheme.colorScheme
    val haptics = rememberHaptics()

    Column(
        modifier = Modifier
            .width(width)
            .fillMaxHeight()
            .padding(
                start = if (expanded) 10.dp else 6.dp,
                end = 4.dp,
                top = 4.dp,
                bottom = 8.dp,
            ),
    ) {
        SidebarSourceButton(
            expanded = expanded,
            sources = sources,
            onSelectSource = onSelectSource,
        )
        LazyColumn(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(2.dp),
            contentPadding = PaddingValues(bottom = 8.dp),
        ) {
            items(destinations, key = { it.id }) { item ->
                SidebarNavItem(
                    expanded = expanded,
                    label = item.label,
                    icon = item.icon,
                    selected = item.selected,
                    onClick = { haptics.tick(); item.onClick() },
                )
            }

            if (expanded && (playlists.isNotEmpty() || canCreatePlaylists)) {
                item(key = "playlists-heading") {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 16.dp, end = 4.dp, top = 14.dp, bottom = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            t("playlists"),
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.onSurfaceVariant,
                            modifier = Modifier.weight(1f),
                        )
                        if (canCreatePlaylists) {
                            IconButton(
                                onClick = { haptics.tick(); onCreatePlaylist() },
                                modifier = Modifier.size(30.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.Add,
                                    contentDescription = t("add_playlist"),
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }
                    }
                }

                items(playlists, key = { "pl:${it.id}" }) { playlist ->
                    val selected = activePlaylistId == playlist.id
                    val bg by animateColorAsState(
                        if (selected) colors.secondaryContainer else Color.Transparent,
                        MaterialTheme.motionScheme.fastEffectsSpec(),
                        label = "plBg",
                    )
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(42.dp)
                            .clip(CircleShape)
                            .background(bg)
                            .clickable { haptics.tick(); onOpenPlaylist(playlist) }
                            .padding(horizontal = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Cover(
                            art = Art.Playlist(playlist.id),
                            hq = false,
                            cover = cover,
                            shape = RoundedCornerShape(6.dp),
                            modifier = Modifier.size(28.dp),
                            placeholder = Icons.AutoMirrored.Rounded.QueueMusic,
                        )
                        Text(
                            playlist.name,
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                            color = if (selected) colors.onSecondaryContainer else colors.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }
        }

        SidebarNavItem(
            expanded = expanded,
            label = t("settings"),
            icon = Icons.Rounded.Settings,
            selected = settingsSelected,
            onClick = { haptics.tick(); onOpenSettings() },
        )
    }
}

@Composable
private fun SidebarNavItem(
    expanded: Boolean,
    label: String,
    icon: ImageVector,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val container by animateColorAsState(
        if (selected) colors.secondaryContainer else Color.Transparent,
        MaterialTheme.motionScheme.fastEffectsSpec(),
        label = "navBg",
    )
    if (!expanded) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .clickable(onClick = onClick)
                .padding(vertical = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Box(
                modifier = Modifier
                    .width(56.dp)
                    .height(32.dp)
                    .clip(CircleShape)
                    .background(container),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    icon,
                    contentDescription = label,
                    tint = if (selected) colors.onSecondaryContainer else colors.onSurfaceVariant,
                    modifier = Modifier.size(22.dp),
                )
            }
            Text(
                label,
                style = MaterialTheme.typography.labelSmall,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                color = if (selected) colors.onSurface else colors.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    } else {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(48.dp)
                .clip(CircleShape)
                .background(container)
                .clickable(onClick = onClick)
                .padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(
                icon,
                contentDescription = null,
                tint = if (selected) colors.onSecondaryContainer else colors.onSurfaceVariant,
                modifier = Modifier.size(22.dp),
            )
            Text(
                label,
                style = MaterialTheme.typography.labelLarge,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                color = if (selected) colors.onSecondaryContainer else colors.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun DesktopRightSidePane(
    pane: DesktopSidePane,
    width: androidx.compose.ui.unit.Dp,
    track: TrackInfo?,
    player: PlayerState?,
    queue: List<QueueItem>,
    viewModel: KopuzViewModel,
    actions: TrackActions,
    onClose: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val kopuz = kopuzLook()
    Surface(
        modifier = Modifier
            .width(width)
            .fillMaxHeight()
            .padding(end = 12.dp, top = 2.dp, bottom = 6.dp),
        shape = if (kopuz) RoundedCornerShape(12.dp) else RoundedCornerShape(24.dp),
        color = colors.surfaceContainerLow,
    ) {
        Column(Modifier.fillMaxSize()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 18.dp, end = 8.dp, top = 12.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        when (pane) {
                            DesktopSidePane.Queue -> t("queue_next_up")
                            DesktopSidePane.Lyrics -> t("lyrics")
                        },
                        style = MaterialTheme.typography.titleMediumEmphasized,
                        fontWeight = FontWeight.Bold,
                    )
                    if (pane == DesktopSidePane.Queue && queue.isNotEmpty()) {
                        Text(
                            t("track_count", "count" to queue.size),
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.onSurfaceVariant,
                        )
                    }
                }
                IconButton(onClick = onClose, shapes = IconButtonDefaults.shapes()) {
                    Icon(Icons.Rounded.Close, contentDescription = t("close"))
                }
            }
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(horizontal = 10.dp, vertical = 4.dp),
            ) {
                when (pane) {
                    DesktopSidePane.Queue -> {
                        if (queue.isEmpty()) {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                Text(
                                    t("no_tracks_found"),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = colors.onSurfaceVariant,
                                )
                            }
                        } else {
                            QueueSheet(
                                queue = queue,
                                currentIndex = player?.queue?.takeIf { it.hasIndex() }?.index,
                                cover = viewModel::cover,
                                onJump = viewModel::jump,
                                onRemove = viewModel::removeFromQueue,
                                onMove = viewModel::moveQueue,
                                onSave = actions.saveSelection,
                            )
                        }
                    }

                    DesktopSidePane.Lyrics -> {
                        if (track == null) {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                Text(
                                    t("lyrics_not_found"),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = colors.onSurfaceVariant,
                                )
                            }
                        } else {
                            LyricsView(track, player, viewModel, Modifier.fillMaxSize())
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DesktopPlayerBar(
    track: TrackInfo?,
    player: PlayerState?,
    playhead: StateFlow<Playhead>,
    favorite: Boolean,
    cover: CoverLoader,
    sidePane: DesktopSidePane?,
    onTogglePane: (DesktopSidePane) -> Unit,
    onToggleFavorite: () -> Unit,
    onTogglePlay: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onToggleShuffle: () -> Unit,
    onCycleLoop: () -> Unit,
    onSeek: (Long) -> Unit,
    onOpenArtist: () -> Unit,
    onOpenNowPlaying: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val haptics = rememberHaptics()
    val playing = player?.phase == Phase.PHASE_PLAYING
    val shuffle = player?.queue?.shuffle == true
    val loop = player?.queue?.loop ?: LoopMode.LOOP_MODE_NONE
    val hasTrack = track != null

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Bottom))
            .height(82.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        // Left: current track cover + title + clickable artist + favorite toggle.
        Row(
            modifier = Modifier.weight(0.29f),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (track != null) {
                Cover(
                    art = Art.Track(track.key),
                    hq = false,
                    cover = cover,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier
                        .size(52.dp)
                        .clickable { onOpenNowPlaying() },
                )
            } else {
                Box(
                    modifier = Modifier
                        .size(52.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(colors.surfaceContainerHighest),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.MusicNote, null, tint = colors.onSurfaceVariant)
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(
                    track?.title ?: "Kopuz",
                    style = MaterialTheme.typography.titleSmallEmphasized,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = if (hasTrack) Modifier.clickable { onOpenNowPlaying() } else Modifier,
                )
                if (track != null && track.artist.isNotBlank()) {
                    Text(
                        track.artist,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.clickable { onOpenArtist() },
                    )
                }
            }
            if (hasTrack) {
                IconToggleButton(
                    checked = favorite,
                    onCheckedChange = { haptics.toggle(it); onToggleFavorite() },
                    shapes = IconButtonDefaults.toggleableShapes(),
                ) {
                    Icon(
                        if (favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = t(if (favorite) "remove_from_favorites" else "add_to_favorites"),
                        tint = if (favorite) colors.tertiary else colors.onSurfaceVariant,
                    )
                }
            }
        }

        // Center: connected transport cluster + compact wavy seek bar.
        Column(
            modifier = Modifier
                .weight(0.42f)
                .widthIn(max = 560.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconToggleButton(
                    checked = shuffle,
                    onCheckedChange = { haptics.toggle(it); onToggleShuffle() },
                    enabled = hasTrack,
                    shapes = IconButtonDefaults.toggleableShapes(),
                    modifier = Modifier.size(36.dp),
                ) {
                    Icon(
                        Icons.Rounded.Shuffle,
                        contentDescription = t("shuffle"),
                        tint = if (shuffle) colors.primary else colors.onSurfaceVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }
                IconButton(
                    onClick = { haptics.tick(); onPrevious() },
                    enabled = hasTrack,
                    shapes = IconButtonDefaults.shapes(),
                    modifier = Modifier.size(38.dp),
                ) {
                    Icon(Icons.Rounded.SkipPrevious, contentDescription = t("previous_track"))
                }
                val playShape = if (playing) RoundedCornerShape(12.dp) else CircleShape
                FilledIconButton(
                    onClick = { haptics.toggle(!playing); onTogglePlay() },
                    enabled = hasTrack,
                    shapes = IconButtonDefaults.shapes(shape = playShape, pressedShape = RoundedCornerShape(10.dp)),
                    modifier = Modifier.size(42.dp),
                ) {
                    Icon(
                        if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = t(if (playing) "pause" else "play"),
                        modifier = Modifier.size(24.dp),
                    )
                }
                IconButton(
                    onClick = { haptics.tick(); onNext() },
                    enabled = hasTrack,
                    shapes = IconButtonDefaults.shapes(),
                    modifier = Modifier.size(38.dp),
                ) {
                    Icon(Icons.Rounded.SkipNext, contentDescription = t("next_track"))
                }
                IconToggleButton(
                    checked = loop != LoopMode.LOOP_MODE_NONE,
                    onCheckedChange = { haptics.tick(); onCycleLoop() },
                    enabled = hasTrack,
                    shapes = IconButtonDefaults.toggleableShapes(),
                    modifier = Modifier.size(36.dp),
                ) {
                    val repeatLabel = when (loop) {
                        LoopMode.LOOP_MODE_TRACK -> t("repeat_track")
                        LoopMode.LOOP_MODE_QUEUE -> t("repeat_queue")
                        else -> t("repeat_off")
                    }
                    Icon(
                        if (loop == LoopMode.LOOP_MODE_TRACK) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        contentDescription = repeatLabel,
                        tint = if (loop != LoopMode.LOOP_MODE_NONE) colors.primary else colors.onSurfaceVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }

            DesktopSeekRow(
                track = track,
                playing = playing,
                playhead = playhead,
                onSeek = onSeek,
            )
        }

        // Right: connected Lyrics + Queue side-pane toggles + full-screen Now Playing button.
        Row(
            modifier = Modifier.weight(0.29f),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
                FilledTonalToggleButton(
                    checked = sidePane == DesktopSidePane.Lyrics,
                    onCheckedChange = { haptics.tick(); onTogglePane(DesktopSidePane.Lyrics) },
                    shapes = ButtonGroupDefaults.connectedLeadingButtonShapes(),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Icon(Icons.Rounded.Lyrics, contentDescription = t("lyrics"), modifier = Modifier.size(18.dp))
                }
                FilledTonalToggleButton(
                    checked = sidePane == DesktopSidePane.Queue,
                    onCheckedChange = { haptics.tick(); onTogglePane(DesktopSidePane.Queue) },
                    shapes = ButtonGroupDefaults.connectedTrailingButtonShapes(),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Icon(
                        Icons.AutoMirrored.Rounded.QueueMusic,
                        contentDescription = t("queue_next_up"),
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
            IconButton(
                onClick = { haptics.tick(); onOpenNowPlaying() },
                enabled = hasTrack,
                shapes = IconButtonDefaults.shapes(),
            ) {
                Icon(Icons.Rounded.OpenInFull, contentDescription = t("now_playing"))
            }
        }
    }
}

@Composable
private fun DesktopSeekRow(
    track: TrackInfo?,
    playing: Boolean,
    playhead: StateFlow<Playhead>,
    onSeek: (Long) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val position = rememberPosition(playhead)
    val seconds by rememberSeconds(position)
    val duration = (track?.durationMs ?: 0L).coerceAtLeast(1L)
    val seekable = track != null && track.seekable && track.hasDurationMs()
    var scrub by remember(track?.key) { mutableStateOf<Float?>(null) }
    val interaction = remember { MutableInteractionSource() }
    val reduceMotion = LocalReduceMotion.current

    val amplitudeState = animateFloatAsState(
        targetValue = if (playing && !reduceMotion && scrub == null && seekable) 1f else 0f,
        animationSpec = MaterialTheme.motionScheme.slowEffectsSpec(),
        label = "barWave",
    )
    val amplitude by amplitudeState
    val waving by remember { derivedStateOf { amplitudeState.value > 0f } }
    val phase = remember { Animatable(0f) }
    LaunchedEffect(waving) {
        while (waving) {
            phase.animateTo(1f, tween(1600, easing = LinearEasing))
            phase.snapTo(0f)
        }
    }
    val wavePath = remember { Path() }
    val slider = remember { SliderState() }
    LaunchedEffect(slider, duration, track?.key) {
        snapshotFlow {
            if (track == null) 0f
            else scrub ?: (position.value.toFloat() / duration).coerceIn(0f, 1f)
        }.collect { slider.value = it }
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(26.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val shownMs = if (track == null) 0L else scrub?.let { (it * duration).toLong() } ?: (seconds * 1000L)
        Text(
            formatTime(shownMs),
            style = MaterialTheme.typography.labelSmall,
            color = colors.onSurfaceVariant,
            modifier = Modifier.widthIn(min = 34.dp),
            textAlign = TextAlign.End,
        )
        Slider(
            state = slider,
            enabled = seekable,
            onValueChange = { scrub = it },
            onValueChangeFinished = {
                scrub?.let { onSeek((it * duration).toLong()) }
                scrub = null
            },
            interactionSource = interaction,
            thumb = {
                SliderDefaults.Thumb(
                    interactionSource = interaction,
                    enabled = seekable,
                    thumbSize = DpSize(4.dp, 18.dp),
                    colors = SliderDefaults.colors(thumbColor = colors.primary),
                )
            },
            track = { state ->
                Canvas(
                    Modifier
                        .fillMaxWidth()
                        .height(14.dp),
                ) {
                    val stroke = 3.dp.toPx()
                    val gap = 5.dp.toPx()
                    val mid = size.height / 2f
                    val split = state.value.coerceIn(0f, 1f) * size.width
                    val end = (split - gap).coerceAtLeast(0f)
                    if (end > 0f) {
                        val wave = amplitude * 2.dp.toPx()
                        val length = 22.dp.toPx()
                        val shift = phase.value
                        wavePath.reset()
                        wavePath.moveTo(0f, mid)
                        var x = 0f
                        while (x <= end) {
                            wavePath.lineTo(x, mid + wave * sin((x / length + shift) * 2f * PI.toFloat()))
                            x += 2f
                        }
                        wavePath.lineTo(end, mid + wave * sin((end / length + shift) * 2f * PI.toFloat()))
                        drawPath(wavePath, colors.primary, style = Stroke(stroke, cap = StrokeCap.Round))
                    }
                    val start = split + gap
                    if (start < size.width) {
                        drawLine(
                            colors.secondaryContainer,
                            Offset(start, mid),
                            Offset(size.width, mid),
                            stroke,
                            StrokeCap.Round,
                        )
                    }
                }
            },
            modifier = Modifier.weight(1f),
        )
        Text(
            if (track != null && track.hasDurationMs()) formatTime(track.durationMs) else "0:00",
            style = MaterialTheme.typography.labelSmall,
            color = colors.onSurfaceVariant,
            modifier = Modifier.widthIn(min = 34.dp),
        )
    }
}

/**
 * Horizontal hero banner matching `apps/qt/qml/Hero.qml`: blurred cover wash backdrop, crisp
 * 204dp artwork on the left, kicker / display title / subtitle / metadata / action buttons on the
 * right.
 */
@Composable
internal fun QtDesktopHero(
    art: Art,
    title: String,
    kicker: String? = null,
    subtitle: String? = null,
    detail: String? = null,
    round: Boolean = false,
    cover: CoverLoader,
    onSubtitle: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val backdrop by androidx.compose.runtime.key(art) {
        produceState<androidx.compose.ui.graphics.ImageBitmap?>(null) {
            value = cover(art, false)
        }
    }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 14.dp)
            .clip(RoundedCornerShape(24.dp))
            .background(colors.surfaceContainerLow),
    ) {
        backdrop?.let { bmp ->
            Image(
                bitmap = bmp,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                alpha = 0.36f,
                modifier = Modifier
                    .matchParentSize()
                    .blur(48.dp, BlurredEdgeTreatment.Unbounded),
            )
            Box(
                Modifier
                    .matchParentSize()
                    .background(
                        Brush.verticalGradient(
                            0f to colors.surface.copy(alpha = 0.25f),
                            1f to colors.surface.copy(alpha = 0.94f),
                        ),
                    ),
            )
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 28.dp, vertical = 26.dp),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(26.dp),
        ) {
            Cover(
                art = art,
                hq = true,
                cover = cover,
                shape = if (round) CircleShape else RoundedCornerShape(20.dp),
                modifier = Modifier.size(204.dp),
                placeholder = if (round) Icons.Rounded.Person else Icons.Rounded.LibraryMusic,
            )

            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (!kicker.isNullOrBlank()) {
                    Text(
                        kicker.uppercase(),
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 1.1.sp,
                        color = colors.primary,
                    )
                }
                Text(
                    title,
                    style = MaterialTheme.typography.displaySmallEmphasized,
                    fontWeight = FontWeight.Black,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!subtitle.isNullOrBlank()) {
                    Text(
                        subtitle,
                        style = MaterialTheme.typography.titleMedium,
                        color = colors.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = if (onSubtitle != null) Modifier.clickable(onClick = onSubtitle) else Modifier,
                    )
                }
                if (!detail.isNullOrBlank()) {
                    Text(
                        detail,
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.onSurfaceVariant,
                        maxLines = 3,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Spacer(Modifier.height(8.dp))
                Row(
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    content = actions,
                )
            }
        }
    }
}
