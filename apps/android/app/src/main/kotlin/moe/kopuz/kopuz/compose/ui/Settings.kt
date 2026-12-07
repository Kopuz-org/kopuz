package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.Locale
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.ConfigView
import kopuz.v1.KopuzOuterClass.JobKind
import kopuz.v1.KopuzOuterClass.OfflineMode
import kopuz.v1.KopuzOuterClass.SettingKey
import kopuz.v1.KopuzOuterClass.SettingLock
import kopuz.v1.KopuzOuterClass.StreamQuality
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SettingsScreen(viewModel: KopuzViewModel, outer: PaddingValues, onEditSource: (SourceEditor) -> Unit) {
    val view by viewModel.config.collectAsStateWithLifecycle()
    val sources by viewModel.sources.collectAsStateWithLifecycle()
    val network by viewModel.network.collectAsStateWithLifecycle()
    val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
    val jobs by viewModel.jobs.collectAsStateWithLifecycle()
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    var picking by remember { mutableStateOf(false) }
    var theming by remember { mutableStateOf(false) }
    Scaffold(
        modifier = Modifier.padding(bottom = outer.calculateBottomPadding()).nestedScroll(scroll.nestedScrollConnection),
        topBar = { LargeFlexibleTopAppBar(title = { Text(t("settings")) }, scrollBehavior = scroll) },
    ) { padding ->
        val locks = view
        val config = locks?.config
        LazyColumn(contentPadding = padding) {
            item { Section(t("sources")) }
            item { SourceRows(viewModel, sources, onEditSource) }

            if (locks != null && config != null) {
                item { Section(t("appearance")) }
                item {
                    val lock = locks.lock(SettingKey.SETTING_KEY_THEME)
                    ListItem(
                        modifier = Modifier.clickable(enabled = lock == null) { theming = true },
                        headlineContent = { Text(t("theme")) },
                        supportingContent = { Text(lock?.let(::lockText) ?: themeLabel(config.theme.ifBlank { DEFAULT_THEME })) },
                        trailingContent = { if (lock != null) Icon(Icons.Rounded.Lock, null) else ThemeSwatch(config.theme, locks) },
                    )
                }
                item {
                    Toggle(
                        t("cover_art_background"),
                        config.coverArtBackground,
                        locks.lock(SettingKey.SETTING_KEY_COVER_ART_BACKGROUND),
                        t("cover_art_background_description"),
                    ) { viewModel.editConfig(ConfigEdit.newBuilder().setCoverArtBackground(it).build()) }
                }

                item { Section(t("settings_group_playback")) }
                item {
                    var seconds by remember(config.crossfadeSeconds) { mutableFloatStateOf(config.crossfadeSeconds.toFloat()) }
                    val lock = locks.lock(SettingKey.SETTING_KEY_CROSSFADE_SECONDS)
                    ListItem(
                        headlineContent = { Text(t("crossfade")) },
                        supportingContent = {
                            Column {
                                Text(if (seconds < 1f) t("crossfade_off") else "${seconds.toInt()} s")
                                Slider(
                                    value = seconds,
                                    onValueChange = { seconds = it },
                                    onValueChangeFinished = {
                                        viewModel.editConfig(ConfigEdit.newBuilder().setCrossfadeSeconds(seconds.toInt()).build())
                                    },
                                    valueRange = 0f..12f,
                                    steps = 11,
                                    enabled = lock == null,
                                )
                                lock?.let { Text(lockText(it)) }
                            }
                        },
                    )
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
                    Toggle(t("autoplay_radio"), config.autoplayRadio, locks.lock(SettingKey.SETTING_KEY_AUTOPLAY_RADIO)) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setAutoplayRadio(it).build())
                    }
                }
                if (capabilities.explicitFlags) {
                    item {
                        Toggle(t("skip_explicit"), config.skipExplicit, locks.lock(SettingKey.SETTING_KEY_SKIP_EXPLICIT)) {
                            viewModel.editConfig(ConfigEdit.newBuilder().setSkipExplicit(it).build())
                        }
                    }
                }

                item { Section(t("lyrics")) }
                item {
                    Toggle(t("prefer_local_lyrics"), config.preferLocalLyrics, locks.lock(SettingKey.SETTING_KEY_PREFER_LOCAL_LYRICS)) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setPreferLocalLyrics(it).build())
                    }
                }
                item {
                    Toggle(t("romanize_lyrics"), config.romanizeLyrics, locks.lock(SettingKey.SETTING_KEY_ROMANIZE_LYRICS)) {
                        viewModel.editConfig(ConfigEdit.newBuilder().setRomanizeLyrics(it).build())
                    }
                }

                item { Section(t("offline_mode")) }
                item {
                    val offline = network?.offlineMode == OfflineMode.OFFLINE_MODE_REQUESTED
                    Toggle(t("offline_mode"), offline, null, t("offline_mode_description")) { viewModel.setOffline(it) }
                }
                item {
                    Toggle(
                        t("offline_cache_enabled"),
                        !config.hasOfflineCacheEnabled() || config.offlineCacheEnabled,
                        locks.lock(SettingKey.SETTING_KEY_OFFLINE_CACHE_ENABLED),
                    ) { viewModel.editConfig(ConfigEdit.newBuilder().setOfflineCacheEnabled(it).build()) }
                }

                item { Section(t("settings_general")) }
                item {
                    val lock = locks.lock(SettingKey.SETTING_KEY_LANGUAGE)
                    ListItem(
                        modifier = Modifier.clickable(enabled = lock == null) { picking = true },
                        headlineContent = { Text(t("language")) },
                        supportingContent = { Text(lock?.let(::lockText) ?: languageName(config.language)) },
                        trailingContent = { if (lock != null) Icon(Icons.Rounded.Lock, null) },
                    )
                }
            }

            if (capabilities.scanFolders) {
                item { Section(t("settings_library")) }
                item {
                    val scan = jobs.values.firstOrNull { it.kind == JobKind.JOB_KIND_SCAN }
                    ListItem(
                        modifier = Modifier.clickable(enabled = scan == null) { viewModel.rescan() },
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
            }
        }
    }
    if (theming) {
        ThemeDialog(view, onDismiss = { theming = false }) {
            theming = false
            viewModel.editConfig(ConfigEdit.newBuilder().setTheme(it).build())
        }
    }
    if (picking) {
        LanguagePicker(viewModel, view?.config?.language.orEmpty()) { picking = false }
    }
}

@Composable
private fun LanguagePicker(viewModel: KopuzViewModel, current: String, onClose: () -> Unit) {
    LanguageDialog(current, onDismiss = onClose) {
        onClose()
        viewModel.editConfig(ConfigEdit.newBuilder().setLanguage(it).build())
    }
}

private fun ConfigView.lock(key: SettingKey): SettingLock? = locksList.firstOrNull { it.key == key }

private fun lockText(lock: SettingLock): String = when (lock.byCase) {
    SettingLock.ByCase.MANAGED_FILE -> t("setting_locked_by_file", "path" to lock.managedFile)
    SettingLock.ByCase.DROP_IN -> t("setting_locked_by_dropin", "path" to lock.dropIn)
    SettingLock.ByCase.ENV_VAR -> t("setting_locked_by_env", "var" to lock.envVar)
    else -> ""
}

@Composable
private fun Section(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 4.dp),
    )
}

@Composable
private fun Toggle(title: String, checked: Boolean, lock: SettingLock?, detail: String? = null, onChange: (Boolean) -> Unit) {
    ListItem(
        modifier = Modifier.clickable(enabled = lock == null) { onChange(!checked) },
        headlineContent = { Text(title) },
        supportingContent = (lock?.let(::lockText) ?: detail)?.let { { Text(it) } },
        trailingContent = {
            if (lock != null) Icon(Icons.Rounded.Lock, null) else Switch(checked = checked, onCheckedChange = onChange)
        },
    )
}

@Composable
private fun <T> Choice(title: String, lock: SettingLock?, options: List<Pair<T, String>>, selected: T, onPick: (T) -> Unit) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = {
            Column {
                lock?.let { Text(lockText(it)) }
                options.forEach { (value, label) ->
                    ListItem(
                        modifier = Modifier.selectable(value == selected, enabled = lock == null) { onPick(value) },
                        headlineContent = { Text(label) },
                        leadingContent = { RadioButton(selected = value == selected, onClick = null, enabled = lock == null) },
                    )
                }
            }
        },
    )
}

private fun languageName(tag: String): String =
    if (tag.isBlank()) t("system_language") else Locale.forLanguageTag(tag).let { it.getDisplayName(it) }.replaceFirstChar { it.uppercase() }

@Composable
private fun LanguageDialog(current: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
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

/** A theme's canvas with its accent and progress on it, as the desktop's theme cards show it. */
@Composable
private fun ThemeSwatch(name: String, view: ConfigView?) {
    val palette = (themeNamed(name, view) as? ThemeChoice.Fixed)?.palette
    val bg = palette?.let { Color(it.bg) } ?: MaterialTheme.colorScheme.surface
    val accent = palette?.let { Color(it.accent) } ?: MaterialTheme.colorScheme.primary
    val progress = palette?.let { Color(it.progress) } ?: MaterialTheme.colorScheme.tertiary
    Box(
        Modifier.size(40.dp).clip(CircleShape).background(bg).border(1.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            Box(Modifier.size(10.dp).clip(CircleShape).background(accent))
            Box(Modifier.size(10.dp).clip(CircleShape).background(progress))
        }
    }
}

@Composable
private fun ThemeDialog(view: ConfigView?, onDismiss: () -> Unit, onPick: (String) -> Unit) {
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
