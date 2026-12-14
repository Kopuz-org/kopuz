@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.SegmentedListItem
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.ToggleButton
import androidx.compose.material3.ButtonGroupDefaults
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
import androidx.compose.material3.LocalTextStyle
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
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemColors
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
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

/** The settings hub: the active source up top, then each category as one row in a segmented group. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SettingsScreen(viewModel: KopuzViewModel, outer: PaddingValues, onRunSetup: () -> Unit, onPage: (SettingsPage) -> Unit) {
    val style by UiStyles.style.collectAsStateWithLifecycle()
    val view by viewModel.config.collectAsStateWithLifecycle()
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val network by viewModel.network.collectAsStateWithLifecycle()
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val scroll = pageScrollBehavior()
    val config = view?.config
    val scheme = MaterialTheme.colorScheme
    Scaffold(
        modifier = Modifier.pageNestedScroll(scroll),
        contentWindowInsets = pageInsets(outer),
        topBar = { PageBar(title = { Text(t("settings")) }, scrollBehavior = scroll) },
    ) { padding ->
        LazyColumn(contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 24.dp)) {
            item { SourceCard(viewModel, sources.firstOrNull { it.active }) { onPage(SettingsPage.Sources) } }
            item {
                SettingsGroup {
                    category(Icons.Rounded.Cloud, scheme.primaryContainer, scheme.onPrimaryContainer, t("hub_account"), null) { onPage(SettingsPage.Hub) }
                    category(Icons.Rounded.Groups, scheme.primaryContainer, scheme.onPrimaryContainer, t("hub_jam"), null) { onPage(SettingsPage.Jam) }
                }
            }
            item {
                SettingsGroup {
                    category(
                        Icons.Rounded.PlayCircle, scheme.tertiaryContainer, scheme.onTertiaryContainer, t("settings_group_playback"),
                        summary(t("crossfade"), if (capabilities.streamQuality) t("stream_quality") else "", t("autoplay")),
                    ) { onPage(SettingsPage.Playback) }
                    category(
                        Icons.Rounded.GraphicEq, scheme.tertiaryContainer, scheme.onTertiaryContainer, t("equalizer"),
                        summary(t("equalizer"), t("replay_gain")),
                    ) { onPage(SettingsPage.Audio) }
                    category(
                        Icons.Rounded.Lyrics, scheme.tertiaryContainer, scheme.onTertiaryContainer, t("lyrics"),
                        summary(t("romanize_lyrics"), t("lyrics_offset")),
                    ) { onPage(SettingsPage.Lyrics) }
                }
            }
            item {
                SettingsGroup {
                    category(
                        Icons.Rounded.Palette, scheme.secondaryContainer, scheme.onSecondaryContainer, t("appearance"),
                        summary(if (style == UiStyle.Kopuz) t("ui_style_kopuz") else t("ui_style_material"), languageName(config?.language.orEmpty())),
                    ) { onPage(SettingsPage.Appearance) }
                    category(
                        Icons.Rounded.LibraryMusic, scheme.secondaryContainer, scheme.onSecondaryContainer, t("settings_library"),
                        summary(t("rescan_library"), t("sync_interval")),
                    ) { onPage(SettingsPage.Library) }
                    category(
                        Icons.Rounded.DownloadForOffline, scheme.secondaryContainer, scheme.onSecondaryContainer, t("offline_mode"),
                        if (network?.offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED) t("offline_mode_on") else summary(t("downloads"), t("download_quality")),
                    ) { onPage(SettingsPage.Offline) }
                }
            }
            item {
                SettingsGroup {
                    category(Icons.Rounded.Image, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("settings_metadata"), null) { onPage(SettingsPage.Artwork) }
                    category(Icons.Rounded.Radio, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("radio_registries"), null) { onPage(SettingsPage.Registries) }
                    category(Icons.Rounded.Extension, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("plugins"), null) { onPage(SettingsPage.Plugins) }
                    category(Icons.Rounded.Hub, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("settings_connectivity"), null) { onPage(SettingsPage.Integrations) }
                }
            }
            item {
                SettingsGroup {
                    category(Icons.Rounded.Info, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("artist_about"), null) { onPage(SettingsPage.About) }
                    category(Icons.Rounded.Refresh, scheme.surfaceContainerHighest, scheme.onSurfaceVariant, t("onboarding_run_again"), null, onRunSetup)
                }
            }
        }
    }
}

private fun summary(vararg parts: String): String = parts.filter { it.isNotBlank() }.joinToString(", ")

/** The active source as a large card, the way a phone's settings lead with the signed-in account. */
@Composable
private fun SourceCard(viewModel: KopuzViewModel, source: kopuz.v1.KopuzOuterClass.SourceInfo?, onClick: () -> Unit) {
    if (kopuzLook()) {
        KopuzCard(null, listOf {
            KopuzRow(
                headline = { Text(source?.name ?: t("add_source")) },
                supporting = {
                    Text(
                        source?.let {
                            listOfNotNull(I18n.text(it.service.name).takeIf(String::isNotBlank), stateLabel(it)).joinToString(" · ")
                        } ?: t("sources"),
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                },
                leading = {
                    if (source != null && source.hasAvatar()) {
                        Cover(source.avatar.art(), false, viewModel::cover, CircleShape, Modifier.size(40.dp), Icons.Rounded.Person)
                    } else {
                        Icon(if (source == null) Icons.Rounded.Add else Icons.Rounded.Person, null)
                    }
                },
                trailing = { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, t("sources")) },
                onClick = onClick,
            )
        })
        return
    }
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
                style = MaterialTheme.typography.titleLargeEmphasized,
                color = scheme.onPrimaryContainer,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val line = source?.let {
                listOfNotNull(I18n.text(it.service.name).takeIf(String::isNotBlank), stateLabel(it)).joinToString(" · ")
            } ?: t("sources")
            Text(line, style = MaterialTheme.typography.bodyMedium, color = scheme.onPrimaryContainer, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, t("sources"), tint = scheme.onPrimaryContainer)
    }
}

private fun SettingsRows.category(icon: ImageVector, container: Color, tint: Color, title: String, summary: String?, onClick: () -> Unit) = row { shapes ->
    val kopuz = kopuzLook()
    GroupItem(
        shapes,
        onClick = onClick,
        supportingContent = summary?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
        leadingContent = {
            if (kopuz) {
                Icon(icon, null)
            } else {
                Box(Modifier.size(40.dp).clip(CircleShape).background(container), contentAlignment = Alignment.Center) {
                    Icon(icon, null, tint = tint)
                }
            }
        },
        trailingContent = if (kopuz) { { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) } } else null,
    ) { Text(title, style = if (kopuz) LocalTextStyle.current else MaterialTheme.typography.titleMedium) }
}

/** A setting's switch, or the file or variable pinning it when it is locked. */
private fun SettingsRows.setting(title: String, checked: Boolean, lock: SettingLock?, detail: String? = null, onChange: (Boolean) -> Unit) {
    if (lock != null) {
        entry(title, lockText(lock), trailing = { Icon(Icons.Rounded.Lock, null) }, enabled = false)
    } else {
        toggle(title, checked, detail, onChange = onChange)
    }
}

/** A setting's slider, with its lock spelled out beneath when a file or variable pins it. */
private fun SettingsRows.slider(
    title: String,
    saved: Float,
    range: ClosedFloatingPointRange<Float>,
    format: (Float) -> String,
    lock: SettingLock?,
    enabled: Boolean = true,
    steps: Int = 0,
    onDone: (Float) -> Unit,
) = cell {
    var value by remember(saved) { mutableFloatStateOf(saved) }
    LabeledSlider(title, value, range, format(value).replace("%", "%%"), enabled = lock == null && enabled, steps = steps, onChange = { value = it }) { onDone(value) }
    lock?.let { Text(lockText(it), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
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
        item { SourceRows(viewModel, sources, onEditSource) }
    }
}

@Composable
internal fun PlaybackPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit, onPage: (SettingsPage) -> Unit) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val hideGenerated by viewModel.hideGenerated.enabled.collectAsStateWithLifecycle()
    SettingsSubPage(t("settings_group_playback"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                setting(t("skip_sponsors"), config.skipSponsors, locks.lock(SettingKey.SETTING_KEY_SKIP_SPONSORS), t("skip_sponsors_hint")) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setSkipSponsors(it).build())
                }
                toggle(t("hide_generated"), hideGenerated, t("hide_generated_hint"), onChange = viewModel.hideGenerated::set)
            }
        }
        item {
            SettingsGroup {
                slider(
                    t("crossfade"), config.crossfadeSeconds.toFloat(), 0f..12f,
                    { if (it < 1f) t("crossfade_off") else "%.0f s".format(it) },
                    locks.lock(SettingKey.SETTING_KEY_CROSSFADE_SECONDS), steps = 11,
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setCrossfadeSeconds(it.toInt()).build()) }
                setting(t("smart_crossfade"), config.smartCrossfade, locks.lock(SettingKey.SETTING_KEY_SMART_CROSSFADE)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setSmartCrossfade(it).build())
                }
                setting(t("soft_switch"), config.softSwitch, locks.lock(SettingKey.SETTING_KEY_SOFT_SWITCH), t("soft_switch_description")) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setSoftSwitch(it).build())
                }
                setting(t("autoplay"), config.autoplayRadio, locks.lock(SettingKey.SETTING_KEY_AUTOPLAY_RADIO), t("autoplay_radio")) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setAutoplayRadio(it).build())
                }
                if (capabilities.explicitFlags) {
                    setting(t("skip_explicit"), config.skipExplicit, locks.lock(SettingKey.SETTING_KEY_SKIP_EXPLICIT)) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setSkipExplicit(it).build())
                    }
                }
                if (capabilities.watchHistory) {
                    setting(t("pause_watch_history"), config.pauseWatchHistory, locks.lock(SettingKey.SETTING_KEY_PAUSE_WATCH_HISTORY)) {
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
            SettingsGroup { link(t("equalizer"), Icons.Rounded.GraphicEq) { onPage(SettingsPage.Audio) } }
        }
    })
}

@Composable
internal fun LyricsPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    SettingsSubPage(t("lyrics"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                setting(t("prefer_local_lyrics"), config.preferLocalLyrics, locks.lock(SettingKey.SETTING_KEY_PREFER_LOCAL_LYRICS)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setPreferLocalLyrics(it).build())
                }
                setting(t("prefer_word_synced_lyrics"), config.preferWordSyncedLyrics, locks.lock(SettingKey.SETTING_KEY_PREFER_WORD_SYNCED_LYRICS)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setPreferWordSyncedLyrics(it).build())
                }
                setting(t("romanize_lyrics"), config.romanizeLyrics, locks.lock(SettingKey.SETTING_KEY_ROMANIZE_LYRICS)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setRomanizeLyrics(it).build())
                }
            }
        }
        item {
            SettingsGroup(t("lyrics_offset")) {
                setting(t("lyrics_offset_auto"), config.lyricsOffsetAuto, locks.lock(SettingKey.SETTING_KEY_LYRICS_OFFSET_AUTO)) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setLyricsOffsetAuto(it).build())
                }
                slider(
                    t("lyrics_offset"), config.lyricsOffsetMs / 1000f, -1f..1f, { "%+.1f s".format(it) },
                    locks.lock(SettingKey.SETTING_KEY_LYRICS_OFFSET_MS), enabled = !config.lyricsOffsetAuto, steps = 39,
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setLyricsOffsetMs((it * 1000f).toInt()).build()) }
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
    val wallpaper = wallpaperScheme()
    SettingsSubPage(t("appearance"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup(t("ui_style")) { styleOptions(style, view, wallpaper) { UiStyles.set(context, it) } }
        }
        if (style == UiStyle.Kopuz) {
            item {
                SettingsGroup {
                    val lock = locks.lock(SettingKey.SETTING_KEY_THEME)
                    entry(
                        t("theme"),
                        lock?.let(::lockText) ?: themeLabel(config.theme.ifBlank { DEFAULT_THEME }),
                        trailing = { if (lock != null) Icon(Icons.Rounded.Lock, null) else ThemeSwatch(config.theme, locks) },
                        enabled = lock == null,
                    ) { theming = true }
                }
            }
        } else {
            item { MaterialColorOptions() }
            item {
                val animate by viewModel.motionArtwork.enabled.collectAsStateWithLifecycle()
                SettingsGroup {
                    toggle(t("motion_artwork"), animate, t("motion_artwork_hint"),
                        enabled = !config.reduceAnimations, onChange = viewModel.motionArtwork::set)
                }
            }
            item {
                SettingsGroup(t("theme")) {
                    cell {
                        val mode by UiStyles.mode.collectAsStateWithLifecycle()
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
                        ) {
                            DarkMode.entries.forEachIndexed { index, option ->
                                ToggleButton(
                                    checked = mode == option,
                                    onCheckedChange = { UiStyles.setMode(context, option) },
                                    modifier = Modifier.weight(1f).semantics { role = Role.RadioButton },
                                    shapes = when (index) {
                                        0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                                        DarkMode.entries.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                                        else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                                    },
                                ) { Text(t(option.label), maxLines = 1) }
                            }
                        }
                    }
                }
            }
        }
        item {
            val showTimer by viewModel.showSleepTimer.enabled.collectAsStateWithLifecycle()
            SettingsGroup(t("now_playing")) {
                toggle(t("show_sleep_timer_button"), showTimer, onChange = viewModel.showSleepTimer::set)
            }
        }
        item {
            val visualizer by viewModel.visualizer.value.collectAsStateWithLifecycle()
            SettingsGroup(t("visualizer")) {
                if (config.reduceAnimations) {
                    entry(t("visualizer"), t("visualizer_needs_motion"), enabled = false)
                } else {
                    VISUALIZER_STYLES.forEach { (id, labelKey) ->
                        option(t(labelKey), visualizer == id, if (id == "off") t("visualizer_description") else null) {
                            viewModel.visualizer.set(id)
                        }
                    }
                }
            }
        }
        item {
            val snow by viewModel.christmasSnow.enabled.collectAsStateWithLifecycle()
            SettingsGroup {
                setting(
                    t("reduce_animations"),
                    config.reduceAnimations,
                    locks.lock(SettingKey.SETTING_KEY_REDUCE_ANIMATIONS),
                    t("reduce_animations_description"),
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setReduceAnimations(it).build()) }
                toggle(t("interface_snow"), snow, t("interface_snow_description"), onChange = viewModel.christmasSnow::set)
                setting(
                    t("show_row_images"),
                    config.showRowImages,
                    locks.lock(SettingKey.SETTING_KEY_SHOW_ROW_IMAGES),
                    t("show_row_images_description"),
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setShowRowImages(it).build()) }
                setting(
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
                entry(
                    t("language"),
                    lock?.let(::lockText) ?: languageName(config.language),
                    trailing = if (lock != null) { { Icon(Icons.Rounded.Lock, null) } } else null,
                    enabled = lock == null,
                ) { picking = true }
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

@Composable
internal fun MaterialColorOptions() {
    val context = LocalContext.current
    val selected by UiStyles.colors.collectAsStateWithLifecycle()
    SettingsGroup(t("colors")) {
        MaterialColors.entries.forEach { source ->
            option(t(source.label), selected == source) { UiStyles.setColors(context, source) }
        }
    }
}

/** The wallpaper's own scheme, for previewing Material You while the Kopuz style is showing. */
@Composable
internal fun wallpaperScheme(): androidx.compose.material3.ColorScheme {
    if (!kopuzLook()) return MaterialTheme.colorScheme
    val context = LocalContext.current
    val dark = androidx.compose.foundation.isSystemInDarkTheme()
    return remember(dark, androidx.compose.ui.platform.LocalConfiguration.current) {
        if (dark) androidx.compose.material3.dynamicDarkColorScheme(context) else androidx.compose.material3.dynamicLightColorScheme(context)
    }
}

/** Material You or the Kopuz look, each shown with the colors it would draw with. */
internal fun SettingsRows.styleOptions(style: UiStyle, view: ConfigView?, wallpaper: androidx.compose.material3.ColorScheme, onPick: (UiStyle) -> Unit) {
    UiStyle.entries.forEach { option ->
        val (title, detail) = when (option) {
            UiStyle.MaterialYou -> t("ui_style_material") to t("ui_style_material_description")
            UiStyle.Kopuz -> t("ui_style_kopuz") to t("ui_style_kopuz_description")
        }
        option(title, option == style, detail, leading = {
            when (option) {
                UiStyle.MaterialYou -> Swatch(wallpaper.surface, wallpaper.primary, wallpaper.tertiary, CircleShape)
                UiStyle.Kopuz -> ThemeSwatch(view?.config?.theme.orEmpty().ifBlank { DEFAULT_THEME }.takeIf { it != "system" } ?: DEFAULT_THEME, view, MaterialTheme.shapes.small)
            }
        }) { onPick(option) }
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

@Composable
internal fun LibraryPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val jobs by viewModel.jobs.collectAsStateWithLifecycle()
    SettingsSubPage(t("settings_library"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                if (capabilities.scanFolders) {
                    val scan = jobs.values.firstOrNull { it.kind == JobKind.JOB_KIND_SCAN }
                    if (scan == null) {
                        link(t("rescan_library"), Icons.Rounded.Refresh) { viewModel.rescan() }
                    } else {
                        cell {
                            Text(t("scanning_library"), style = MaterialTheme.typography.bodyLarge)
                            if (scan.hasTotal() && scan.total > 0) {
                                LinearWavyProgressIndicator(progress = { scan.current.toFloat() / scan.total }, Modifier.fillMaxWidth().padding(top = 8.dp))
                            } else {
                                LinearWavyProgressIndicator(Modifier.fillMaxWidth().padding(top = 8.dp))
                            }
                        }
                    }
                }
                if (capabilities.sync) {
                    slider(
                        t("sync_interval"), config.syncIntervalMinutes.toFloat().takeIf { config.hasSyncIntervalMinutes() } ?: 1440f, 0f..10080f,
                        { "%.0f min".format(it) }, locks.lock(SettingKey.SETTING_KEY_SYNC_INTERVAL_MINUTES), steps = 27,
                    ) { viewModel.editConfig(ConfigEdit.newBuilder().setSyncIntervalMinutes(it.toInt()).build()) }
                }
            }
        }
    })
}

@Composable
internal fun OfflinePage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit, onDownloads: () -> Unit) {
    val network by viewModel.network.collectAsStateWithLifecycle()
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val view by viewModel.config.collectAsStateWithLifecycle()
    var editing by remember { mutableStateOf(false) }
    SettingsSubPage(t("offline_mode"), padding, onBack, viewModel = viewModel, content = { locks, config ->
        item {
            SettingsGroup {
                val offline = network?.offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED
                toggle(t("offline_mode"), offline, t("offline_mode_description")) { viewModel.setOffline(it) }
                if (capabilities.downloads) link(t("downloads"), Icons.Rounded.DownloadForOffline, onDownloads)
            }
        }
        item {
            SettingsGroup {
                setting(
                    t("offline_cache_enabled"),
                    !config.hasOfflineCacheEnabled() || config.offlineCacheEnabled,
                    locks.lock(SettingKey.SETTING_KEY_OFFLINE_CACHE_ENABLED),
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setOfflineCacheEnabled(it).build()) }
                val gib = 1024f * 1024f * 1024f
                slider(
                    t("offline_cache_max_size"),
                    if (config.hasOfflineCacheMaxBytes()) config.offlineCacheMaxBytes / gib else 5_000_000_000L / gib,
                    0.5f..32f,
                    { "%.1f GB".format(it) }, locks.lock(SettingKey.SETTING_KEY_OFFLINE_CACHE_MAX_BYTES),
                ) { viewModel.editConfig(ConfigEdit.newBuilder().setOfflineCacheMaxBytes((it * gib).toLong()).build()) }
            }
        }
        if (capabilities.downloads) {
            item {
                Choice(
                    title = t("download_quality"),
                    lock = locks.lock(SettingKey.SETTING_KEY_OFFLINE_QUALITY),
                    options = listOf(
                        OfflineQuality.OFFLINE_QUALITY_KBPS128 to "128 kbps",
                        OfflineQuality.OFFLINE_QUALITY_KBPS160 to "160 kbps",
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
                val urls = config.connectivityCheckUrls.valuesList
                entry(
                    t("connectivity_check_urls"),
                    lock?.let(::lockText) ?: urls.joinToString("\n").ifBlank { t("connectivity_check_urls_description") },
                    enabled = lock == null,
                ) { editing = true }
            }
        }
    })
    if (editing) {
        var text by remember { mutableStateOf(view?.config?.connectivityCheckUrls?.valuesList.orEmpty().joinToString("\n")) }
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

private fun ConfigView.lock(key: SettingKey): SettingLock? = locksList.firstOrNull { it.key == key }

internal fun lockText(lock: SettingLock): String = when (lock.byCase) {
    SettingLock.ByCase.MANAGED_FILE -> t("setting_locked_by_file", "path" to lock.managedFile)
    SettingLock.ByCase.DROP_IN -> t("setting_locked_by_dropin", "path" to lock.dropIn)
    SettingLock.ByCase.ENV_VAR -> t("setting_locked_by_env", "var" to lock.envVar)
    else -> ""
}

@Composable
private fun <T> Choice(title: String, lock: SettingLock?, options: List<Pair<T, String>>, selected: T, onPick: (T) -> Unit) {
    SettingsGroup(title) {
        lock?.let { entry(lockText(it), trailing = { Icon(Icons.Rounded.Lock, null) }, enabled = false) }
        options.forEach { (value, label) -> option(label, value == selected, enabled = lock == null) { onPick(value) } }
    }
}

internal fun languageName(tag: String): String =
    if (tag.isBlank() || tag == "auto") t("system_language")
    else Locale.forLanguageTag(tag).let { it.getDisplayName(it) }.replaceFirstChar { it.uppercase() }

@Composable
internal fun LanguageDialog(current: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val context = LocalContext.current
    val languages = remember { listOf("auto") + I18n.languages(context) }
    val chosen = current.ifBlank { "auto" }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("language")) },
        text = {
            LazyColumn {
                items(languages) { tag ->
                    ListItem(
                        modifier = Modifier.selectable(tag == chosen) { onPick(tag) },
                        headlineContent = { Text(languageName(tag)) },
                        leadingContent = { RadioButton(selected = tag == chosen, onClick = null) },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("cancel")) } },
    )
}
