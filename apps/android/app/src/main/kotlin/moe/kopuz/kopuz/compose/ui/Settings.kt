package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemColors
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.Locale
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.ConfigView
import kopuz.v1.KopuzOuterClass.JobKind
import kopuz.v1.KopuzOuterClass.OfflineMode
import kopuz.v1.KopuzOuterClass.OfflineQuality
import kopuz.v1.KopuzOuterClass.SettingKey
import kopuz.v1.KopuzOuterClass.SettingLock
import kopuz.v1.KopuzOuterClass.StreamQuality
import kopuz.v1.KopuzOuterClass.StringList
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel

/** The corners between rows of one settings group; the group itself rounds its outer edge. */
internal val CellShape = RoundedCornerShape(4.dp)

@Composable
internal fun settingsCellColors(): ListItemColors =
    ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer)

/** The settings hub: the active source up top, then each category as one row in a rounded group. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SettingsScreen(viewModel: KopuzViewModel, outer: PaddingValues, onRunSetup: () -> Unit, onPage: (SettingsPage) -> Unit) {
    val style by UiStyles.style.collectAsStateWithLifecycle()
    val view by viewModel.config.collectAsStateWithLifecycle()
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val network by viewModel.network.collectAsStateWithLifecycle()
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val config = view?.config
    val scheme = MaterialTheme.colorScheme
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = { LargeFlexibleTopAppBar(title = { Text(t("settings")) }, scrollBehavior = scroll) },
    ) { padding ->
        LazyColumn(contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 24.dp)) {
            item { SourceCard(viewModel, sources.firstOrNull { it.active }) { onPage(SettingsPage.Sources) } }
            item {
                SettingsGroup {
                    Category(Icons.Rounded.Cloud, scheme.primaryContainer, scheme.onPrimaryContainer, t("hub_account"), null) { onPage(SettingsPage.Hub) }
                    Category(Icons.Rounded.Groups, scheme.primaryContainer, scheme.onPrimaryContainer, t("hub_jam"), null) { onPage(SettingsPage.Jam) }
                }
            }
            item {
                SettingsGroup {
                    Category(
                        Icons.Rounded.PlayCircle, scheme.tertiaryContainer, scheme.onTertiaryContainer, t("settings_group_playback"),
                        summary(t("crossfade"), t("stream_quality"), t("autoplay_radio")),
                    ) { onPage(SettingsPage.Playback) }
                    Category(
                        Icons.Rounded.GraphicEq, scheme.tertiaryContainer, scheme.onTertiaryContainer, t("equalizer"),
                        summary(t("equalizer"), t("replay_gain")),
                    ) { onPage(SettingsPage.Audio) }
                    Category(
                        Icons.Rounded.Lyrics, scheme.tertiaryContainer, scheme.onTertiaryContainer, t("lyrics"),
                        summary(t("romanize_lyrics"), t("lyrics_offset")),
                    ) { onPage(SettingsPage.Lyrics) }
                }
            }
            item {
                SettingsGroup {
                    Category(
                        Icons.Rounded.Palette, scheme.secondaryContainer, scheme.onSecondaryContainer, t("appearance"),
                        summary(if (style == UiStyle.Kopuz) t("ui_style_kopuz") else t("ui_style_material"), languageName(config?.language.orEmpty())),
                    ) { onPage(SettingsPage.Appearance) }
                    Category(
                        Icons.Rounded.LibraryMusic, scheme.secondaryContainer, scheme.onSecondaryContainer, t("settings_library"),
                        summary(t("rescan_library"), t("sync_interval")),
                    ) { onPage(SettingsPage.Library) }
                    Category(
                        Icons.Rounded.DownloadForOffline, scheme.secondaryContainer, scheme.onSecondaryContainer, t("offline_mode"),
                        if (network?.offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED) t("offline_mode_on") else summary(t("downloads"), t("download_quality")),
                    ) { onPage(SettingsPage.Offline) }
                }
            }
            item {
                SettingsGroup {
                    Category(Icons.Rounded.Image, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("settings_metadata"), null) { onPage(SettingsPage.Artwork) }
                    Category(Icons.Rounded.Radio, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("radio_registries"), null) { onPage(SettingsPage.Registries) }
                    Category(Icons.Rounded.Extension, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("plugins"), null) { onPage(SettingsPage.Plugins) }
                    Category(Icons.Rounded.Hub, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("settings_connectivity"), null) { onPage(SettingsPage.Integrations) }
                }
            }
            item {
                SettingsGroup {
                    Category(Icons.Rounded.Info, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("artist_about"), null) { onPage(SettingsPage.About) }
                    Category(Icons.Rounded.Refresh, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("onboarding_run_again"), null, onRunSetup)
                }
            }
        }
    }
}

private fun summary(vararg parts: String): String = parts.filter { it.isNotBlank() }.joinToString(", ")

/** The active source as a large card, the way a phone's settings lead with the signed-in account. */
@Composable
private fun SourceCard(viewModel: KopuzViewModel, source: kopuz.v1.KopuzOuterClass.SourceInfo?, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .fillMaxWidth()
            .clip(MaterialTheme.shapes.extraLarge)
            .background(scheme.primaryContainer)
            .clickable(onClick = onClick)
            .padding(20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(56.dp).clip(CircleShape).background(scheme.primary), contentAlignment = Alignment.Center) {
            if (source != null && source.hasAvatar()) {
                Cover(source.avatar.art(), false, viewModel::cover, CircleShape, Modifier.size(56.dp), Icons.Rounded.Person)
            } else {
                Icon(if (source == null) Icons.Rounded.Add else Icons.Rounded.Person, null, tint = scheme.onPrimary)
            }
        }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(
                source?.name ?: t("add_source"),
                style = MaterialTheme.typography.titleLarge,
                color = scheme.onPrimaryContainer,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val line = source?.let {
                listOfNotNull(I18n.text(it.service.name).takeIf(String::isNotBlank), stateLabel(it)).joinToString(" · ")
            } ?: t("sources")
            Text(line, style = MaterialTheme.typography.bodyMedium, color = scheme.onPrimaryContainer.copy(alpha = 0.8f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, t("sources"), tint = scheme.onPrimaryContainer)
    }
}

/** Rows sharing one rounded container, split by thin gaps, as Material 3 Expressive lists are. */
@Composable
internal fun SettingsGroup(title: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
        title?.let {
            Text(
                it,
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(start = 16.dp, bottom = 8.dp, top = 8.dp),
            )
        }
        Column(Modifier.clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(2.dp), content = content)
    }
}

/** A free-form row inside a group, for sliders and progress that a list row cannot hold. */
@Composable
private fun Cell(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().clip(CellShape).background(MaterialTheme.colorScheme.surfaceContainer).padding(horizontal = 16.dp, vertical = 12.dp),
        content = content,
    )
}

@Composable
private fun Category(icon: ImageVector, container: Color, tint: Color, title: String, summary: String?, onClick: () -> Unit) {
    ListItem(
        colors = settingsCellColors(),
        modifier = Modifier.clip(CellShape).clickable(onClick = onClick),
        headlineContent = { Text(title, style = MaterialTheme.typography.titleMedium) },
        supportingContent = summary?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
        leadingContent = {
            Box(Modifier.size(40.dp).clip(CircleShape).background(container), contentAlignment = Alignment.Center) {
                Icon(icon, null, tint = tint)
            }
        },
    )
}

@Composable
private fun SettingsSubPage(title: String, padding: PaddingValues, onBack: () -> Unit, content: LazyListScope.(ConfigView, kopuz.v1.KopuzOuterClass.Config) -> Unit, viewModel: KopuzViewModel) {
    val view by viewModel.config.collectAsStateWithLifecycle()
    ListPage(title, padding, onBack) {
        val locks = view
        val config = locks?.config
        if (locks != null && config != null) content(locks, config)
    }
}

@Composable
internal fun SourcesPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit, onEditSource: (SourceEditor) -> Unit) {
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    ListPage(t("sources"), padding, onBack) {
        item { SettingsGroup { SourceRows(viewModel, sources, onEditSource) } }
    }
}

@Composable
internal fun PlaybackPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit, onPage: (SettingsPage) -> Unit) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    SettingsSubPage(t("settings_group_playback"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                Cell {
                    var seconds by remember(config.crossfadeSeconds) { mutableFloatStateOf(config.crossfadeSeconds.toFloat()) }
                    val lock = locks.lock(SettingKey.SETTING_KEY_CROSSFADE_SECONDS)
                    LabeledSlider(t("crossfade"), seconds, 0f..12f, if (seconds < 1f) t("crossfade_off") else "%.0f s", enabled = lock == null, steps = 11,
                        onChange = { seconds = it }) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setCrossfadeSeconds(seconds.toInt()).build())
                    }
                    lock?.let { Text(lockText(it), style = MaterialTheme.typography.bodySmall) }
                }
                Toggle(t("smart_crossfade"), config.smartCrossfade, locks.lock(SettingKey.SETTING_KEY_SMART_CROSSFADE)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setSmartCrossfade(it).build())
                }
                Toggle(t("autoplay_radio"), config.autoplayRadio, locks.lock(SettingKey.SETTING_KEY_AUTOPLAY_RADIO)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setAutoplayRadio(it).build())
                }
                if (capabilities.explicitFlags) {
                    Toggle(t("skip_explicit"), config.skipExplicit, locks.lock(SettingKey.SETTING_KEY_SKIP_EXPLICIT)) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setSkipExplicit(it).build())
                    }
                }
                if (capabilities.watchHistory) {
                    Toggle(t("pause_watch_history"), config.pauseWatchHistory, locks.lock(SettingKey.SETTING_KEY_PAUSE_WATCH_HISTORY)) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setPauseWatchHistory(it).build())
                    }
                }
            }
        }
        if (capabilities.streamQuality) {
            item {
                Choice(
                    title = t("stream_quality"),
                    lock = locks.lock(SettingKey.SETTING_KEY_STREAM_QUALITY),
                    options = listOf(
                        StreamQuality.STREAM_QUALITY_LOW to t("stream_quality_low"),
                        StreamQuality.STREAM_QUALITY_NORMAL to t("stream_quality_normal"),
                        StreamQuality.STREAM_QUALITY_HIGH to t("stream_quality_high"),
                    ),
                    selected = config.streamQuality,
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setStreamQuality(it).build()) }
            }
        }
        item {
            SettingsGroup { PageLink(t("equalizer"), Icons.Rounded.GraphicEq) { onPage(SettingsPage.Audio) } }
        }
    })
}

@Composable
internal fun LyricsPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    SettingsSubPage(t("lyrics"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                Toggle(t("prefer_local_lyrics"), config.preferLocalLyrics, locks.lock(SettingKey.SETTING_KEY_PREFER_LOCAL_LYRICS)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setPreferLocalLyrics(it).build())
                }
                Toggle(t("prefer_word_synced_lyrics"), config.preferWordSyncedLyrics, locks.lock(SettingKey.SETTING_KEY_PREFER_WORD_SYNCED_LYRICS)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setPreferWordSyncedLyrics(it).build())
                }
                Toggle(t("romanize_lyrics"), config.romanizeLyrics, locks.lock(SettingKey.SETTING_KEY_ROMANIZE_LYRICS)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setRomanizeLyrics(it).build())
                }
            }
        }
        item {
            SettingsGroup(t("lyrics_offset")) {
                Toggle(t("lyrics_offset_auto"), config.lyricsOffsetAuto, locks.lock(SettingKey.SETTING_KEY_LYRICS_OFFSET_AUTO)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setLyricsOffsetAuto(it).build())
                }
                Cell {
                    var offset by remember(config.lyricsOffsetMs) { mutableFloatStateOf(config.lyricsOffsetMs.toFloat()) }
                    val lock = locks.lock(SettingKey.SETTING_KEY_LYRICS_OFFSET_MS)
                    LabeledSlider(t("lyrics_offset"), offset / 1000f, -3f..3f, "%+.1f s", enabled = lock == null && !config.lyricsOffsetAuto, steps = 59,
                        onChange = { offset = it * 1000f }) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setLyricsOffsetMs(offset.toInt()).build())
                    }
                    lock?.let { Text(lockText(it), style = MaterialTheme.typography.bodySmall) }
                }
            }
        }
    })
}

@Composable
internal fun AppearancePage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    var picking by remember { mutableStateOf(false) }
    var theming by remember { mutableStateOf(false) }
    val view by viewModel.config.collectAsStateWithLifecycle()
    val style by UiStyles.style.collectAsStateWithLifecycle()
    val context = LocalContext.current
    SettingsSubPage(t("appearance"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup(t("ui_style")) {
                StyleOptions(style, view) { UiStyles.set(context, it) }
            }
        }
        if (style == UiStyle.Kopuz) {
            item {
                SettingsGroup {
                    val lock = locks.lock(SettingKey.SETTING_KEY_THEME)
                    ListItem(
                        colors = settingsCellColors(),
                        modifier = Modifier.clip(CellShape).clickable(enabled = lock == null) { theming = true },
                        headlineContent = { Text(t("theme")) },
                        supportingContent = { Text(lock?.let(::lockText) ?: themeLabel(config.theme.ifBlank { DEFAULT_THEME })) },
                        trailingContent = { if (lock != null) Icon(Icons.Rounded.Lock, null) else ThemeSwatch(config.theme, locks) },
                    )
                }
            }
        }
        item {
            SettingsGroup {
                Toggle(
                    t("cover_art_background"),
                    config.coverArtBackground,
                    locks.lock(SettingKey.SETTING_KEY_COVER_ART_BACKGROUND),
                    t("cover_art_background_description"),
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setCoverArtBackground(it).build()) }
            }
        }
        item {
            SettingsGroup(t("settings_general")) {
                val lock = locks.lock(SettingKey.SETTING_KEY_LANGUAGE)
                ListItem(
                    colors = settingsCellColors(),
                    modifier = Modifier.clip(CellShape).clickable(enabled = lock == null) { picking = true },
                    headlineContent = { Text(t("language")) },
                    supportingContent = { Text(lock?.let(::lockText) ?: languageName(config.language)) },
                    trailingContent = { if (lock != null) Icon(Icons.Rounded.Lock, null) },
                )
            }
        }
    })
    if (picking) {
        LanguageDialog(view?.config?.language.orEmpty(), onDismiss = { picking = false }) {
            picking = false
            viewModel.editConfig(ConfigEdit.newBuilder().setLanguage(it).build())
        }
    }
    if (theming) {
        ThemeDialog(view, onDismiss = { theming = false }) {
            theming = false
            viewModel.editConfig(ConfigEdit.newBuilder().setTheme(it).build())
        }
    }
}

/** Material You or the Kopuz look, each shown with the colors it would draw with. */
@Composable
internal fun StyleOptions(style: UiStyle, view: ConfigView?, onPick: (UiStyle) -> Unit) {
    val context = LocalContext.current
    val dark = androidx.compose.foundation.isSystemInDarkTheme()
    val wallpaper = remember(dark) {
        if (dark) androidx.compose.material3.dynamicDarkColorScheme(context) else androidx.compose.material3.dynamicLightColorScheme(context)
    }
    UiStyle.entries.forEach { option ->
        val (title, detail) = when (option) {
            UiStyle.MaterialYou -> t("ui_style_material") to t("ui_style_material_description")
            UiStyle.Kopuz -> t("ui_style_kopuz") to t("ui_style_kopuz_description")
        }
        ListItem(
            colors = settingsCellColors(),
            modifier = Modifier.clip(CellShape).selectable(option == style) { onPick(option) },
            headlineContent = { Text(title) },
            supportingContent = { Text(detail) },
            leadingContent = {
                when (option) {
                    UiStyle.MaterialYou -> Swatch(wallpaper.surface, wallpaper.primary, wallpaper.tertiary, CircleShape)
                    UiStyle.Kopuz -> ThemeSwatch(view?.config?.theme.orEmpty().ifBlank { DEFAULT_THEME }.takeIf { it != "system" } ?: DEFAULT_THEME, view, RoundedCornerShape(8.dp))
                }
            },
            trailingContent = { RadioButton(selected = option == style, onClick = null) },
        )
    }
}

/** A theme's canvas with its accent and progress on it, as the desktop's theme cards show it. */
@Composable
internal fun ThemeSwatch(name: String, view: ConfigView?, shape: androidx.compose.ui.graphics.Shape = CircleShape) {
    val palette = (themeNamed(name, view) as? ThemeChoice.Fixed)?.palette
    Swatch(
        palette?.let { Color(it.bg) } ?: MaterialTheme.colorScheme.surface,
        palette?.let { Color(it.accent) } ?: MaterialTheme.colorScheme.primary,
        palette?.let { Color(it.progress) } ?: MaterialTheme.colorScheme.tertiary,
        shape,
    )
}

@Composable
private fun Swatch(bg: Color, accent: Color, progress: Color, shape: androidx.compose.ui.graphics.Shape) {
    Box(
        Modifier.size(40.dp).clip(shape).background(bg).border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
        contentAlignment = Alignment.Center,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            Box(Modifier.size(10.dp).clip(CircleShape).background(accent))
            Box(Modifier.size(10.dp).clip(CircleShape).background(progress))
        }
    }
}

@Composable
internal fun ThemeDialog(view: ConfigView?, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val current = view?.config?.theme.orEmpty().ifBlank { DEFAULT_THEME }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("theme")) },
        text = {
            LazyColumn {
                items(themeNames(view)) { name ->
                    ListItem(
                        modifier = Modifier.selectable(name == current) { onPick(name) },
                        headlineContent = { Text(themeLabel(name)) },
                        leadingContent = { ThemeSwatch(name, view) },
                        trailingContent = { RadioButton(selected = name == current, onClick = null) },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun LibraryPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val jobs by viewModel.jobs.collectAsStateWithLifecycle()
    SettingsSubPage(t("settings_library"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                if (capabilities.scanFolders) {
                    val scan = jobs.values.firstOrNull { it.kind == JobKind.JOB_KIND_SCAN }
                    ListItem(
                        colors = settingsCellColors(),
                        modifier = Modifier.clip(CellShape).clickable(enabled = scan == null) { viewModel.rescan() },
                        headlineContent = { Text(t("rescan_library")) },
                        supportingContent = scan?.let { job ->
                            {
                                Column {
                                    Text(t("scanning_library"))
                                    if (job.hasTotal() && job.total > 0) {
                                        LinearWavyProgressIndicator(progress = { job.current.toFloat() / job.total })
                                    } else {
                                        LinearWavyProgressIndicator()
                                    }
                                }
                            }
                        },
                        leadingContent = { Icon(Icons.Rounded.Refresh, null) },
                    )
                }
                if (capabilities.sync) {
                    Cell {
                        var minutes by remember(config.syncIntervalMinutes) {
                            mutableFloatStateOf(config.syncIntervalMinutes.toFloat().takeIf { config.hasSyncIntervalMinutes() } ?: 60f)
                        }
                        val lock = locks.lock(SettingKey.SETTING_KEY_SYNC_INTERVAL_MINUTES)
                        LabeledSlider(t("sync_interval"), minutes, 0f..240f, "%.0f min", enabled = lock == null, steps = 15, onChange = { minutes = it }) {
                            viewModel.editConfig(ConfigEdit.newBuilder().setSyncIntervalMinutes(minutes.toInt()).build())
                        }
                        lock?.let { Text(lockText(it), style = MaterialTheme.typography.bodySmall) }
                    }
                }
            }
        }
    })
}

@Composable
internal fun OfflinePage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit, onDownloads: () -> Unit) {
    val network by viewModel.network.collectAsStateWithLifecycle()
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    SettingsSubPage(t("offline_mode"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                val offline = network?.offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED
                Toggle(t("offline_mode"), offline, null, t("offline_mode_description")) { viewModel.setOffline(it) }
                if (capabilities.downloads) {
                    PageLink(t("downloads"), Icons.Rounded.DownloadForOffline, onClick = onDownloads)
                }
            }
        }
        item {
            SettingsGroup {
                Toggle(
                    t("offline_cache_enabled"),
                    !config.hasOfflineCacheEnabled() || config.offlineCacheEnabled,
                    locks.lock(SettingKey.SETTING_KEY_OFFLINE_CACHE_ENABLED),
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setOfflineCacheEnabled(it).build()) }
                Cell {
                    val gib = 1024f * 1024f * 1024f
                    var size by remember(config.offlineCacheMaxBytes) {
                        mutableFloatStateOf(if (config.hasOfflineCacheMaxBytes()) config.offlineCacheMaxBytes / gib else 2f)
                    }
                    val lock = locks.lock(SettingKey.SETTING_KEY_OFFLINE_CACHE_MAX_BYTES)
                    LabeledSlider(t("offline_cache_max_size"), size, 0.5f..32f, "%.1f GB", enabled = lock == null, onChange = { size = it }) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setOfflineCacheMaxBytes((size * gib).toLong()).build())
                    }
                    lock?.let { Text(lockText(it), style = MaterialTheme.typography.bodySmall) }
                }
            }
        }
        if (capabilities.downloads) {
            item {
                Choice(
                    title = t("download_quality"),
                    lock = locks.lock(SettingKey.SETTING_KEY_OFFLINE_QUALITY),
                    options = listOf(
                        OfflineQuality.OFFLINE_QUALITY_KBPS128 to "128 kbps",
                        OfflineQuality.OFFLINE_QUALITY_KBPS192 to "192 kbps",
                        OfflineQuality.OFFLINE_QUALITY_KBPS256 to "256 kbps",
                        OfflineQuality.OFFLINE_QUALITY_KBPS320 to "320 kbps",
                        OfflineQuality.OFFLINE_QUALITY_ORIGINAL to t("offline_quality_original"),
                    ),
                    selected = config.offlineQuality,
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setOfflineQuality(it).build()) }
            }
        }
        item {
            SettingsGroup {
                val lock = locks.lock(SettingKey.SETTING_KEY_CONNECTIVITY_CHECK_URLS)
                var editing by remember { mutableStateOf(false) }
                val urls = config.connectivityCheckUrls.valuesList
                ListItem(
                    colors = settingsCellColors(),
                    modifier = Modifier.clip(CellShape).clickable(enabled = lock == null) { editing = true },
                    headlineContent = { Text(t("connectivity_check_urls")) },
                    supportingContent = { Text(lock?.let(::lockText) ?: urls.joinToString("\n").ifBlank { t("connectivity_check_urls_description") }) },
                )
                if (editing) {
                    var text by remember { mutableStateOf(urls.joinToString("\n")) }
                    AlertDialog(
                        onDismissRequest = { editing = false },
                        title = { Text(t("connectivity_check_urls")) },
                        text = { OutlinedTextField(text, { text = it }, minLines = 3) },
                        confirmButton = {
                            TextButton(onClick = {
                                editing = false
                                val list = text.lines().map { it.trim() }.filter { it.isNotEmpty() }
                                viewModel.editConfig(ConfigEdit.newBuilder().setConnectivityCheckUrls(StringList.newBuilder().addAllValues(list)).build())
                            }) { Text(t("save")) }
                        },
                        dismissButton = { TextButton(onClick = { editing = false }) { Text(t("cancel")) } },
                    )
                }
            }
        }
    })
}

@Composable
private fun PageLink(title: String, icon: ImageVector, onClick: () -> Unit) {
    ListItem(
        colors = settingsCellColors(),
        modifier = Modifier.clip(CellShape).clickable(onClick = onClick),
        headlineContent = { Text(title) },
        leadingContent = { Icon(icon, null) },
        trailingContent = { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) },
    )
}

private fun ConfigView.lock(key: SettingKey): SettingLock? = locksList.firstOrNull { it.key == key }

private fun lockText(lock: SettingLock): String = when (lock.byCase) {
    SettingLock.ByCase.MANAGED_FILE -> t("setting_locked_by_file", "path" to lock.managedFile)
    SettingLock.ByCase.DROP_IN -> t("setting_locked_by_dropin", "path" to lock.dropIn)
    SettingLock.ByCase.ENV_VAR -> t("setting_locked_by_env", "var" to lock.envVar)
    else -> ""
}

@Composable
private fun Toggle(title: String, checked: Boolean, lock: SettingLock?, detail: String? = null, onChange: (Boolean) -> Unit) {
    ListItem(
        colors = settingsCellColors(),
        modifier = Modifier.clip(CellShape).clickable(enabled = lock == null) { onChange(!checked) },
        headlineContent = { Text(title) },
        supportingContent = (lock?.let(::lockText) ?: detail)?.let { { Text(it) } },
        trailingContent = {
            if (lock != null) Icon(Icons.Rounded.Lock, null) else Switch(checked = checked, onCheckedChange = onChange)
        },
    )
}

@Composable
private fun <T> Choice(title: String, lock: SettingLock?, options: List<Pair<T, String>>, selected: T, onPick: (T) -> Unit) {
    SettingsGroup(title) {
        lock?.let { Cell { Text(lockText(it)) } }
        options.forEach { (value, label) ->
            ListItem(
                colors = settingsCellColors(),
                modifier = Modifier.clip(CellShape).selectable(value == selected, enabled = lock == null) { onPick(value) },
                headlineContent = { Text(label) },
                leadingContent = { RadioButton(selected = value == selected, onClick = null, enabled = lock == null) },
            )
        }
    }
}

internal fun languageName(tag: String): String =
    if (tag.isBlank()) t("system_language") else Locale.forLanguageTag(tag).let { it.getDisplayName(it) }.replaceFirstChar { it.uppercase() }

@Composable
internal fun LanguageDialog(current: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val context = LocalContext.current
    val languages = remember { listOf("") + I18n.languages(context) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("language")) },
        text = {
            LazyColumn {
                items(languages) { tag ->
                    ListItem(
                        modifier = Modifier.selectable(tag == current) { onPick(tag) },
                        headlineContent = { Text(languageName(tag)) },
                        leadingContent = { RadioButton(selected = tag == current, onClick = null) },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}
