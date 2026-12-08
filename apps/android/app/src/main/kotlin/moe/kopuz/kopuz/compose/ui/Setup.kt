@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kopuz.v1.KopuzOuterClass.ConfigEdit
import kopuz.v1.KopuzOuterClass.JobKind
import moe.kopuz.kopuz.R
import moe.kopuz.kopuz.compose.KopuzViewModel

private enum class SetupStep { Welcome, Music, Look, Playback, Ready }

/**
 * First run, step by step as the desktop's setup goes: language, where the music comes from, how
 * the app looks, how it plays, then done. Each choice is saved as it is made, so leaving early
 * keeps what was picked.
 */
@Composable
fun SetupFlow(viewModel: KopuzViewModel, onDone: () -> Unit) {
    var step by rememberSaveable { mutableStateOf(SetupStep.Welcome) }
    var editor by remember { mutableStateOf<SourceEditor?>(null) }
    val services by viewModel.services.collectAsStateWithLifecycle()
    val haptics = rememberHaptics()

    editor?.let { open ->
        BackHandler { editor = null }
        when (open) {
            SourceEditor.PickService -> ServicePicker(services, onPick = { editor = SourceEditor.New(it) }, onBack = { editor = null })
            is SourceEditor.Tools -> SourceToolsScreen(open.source, viewModel, PaddingValues(), onBack = { editor = null })
            else -> SourceForm(viewModel, open, onDone = { editor = null })
        }
        return
    }

    val steps = SetupStep.entries
    val index = step.ordinal
    fun go(to: SetupStep) {
        haptics.tick()
        step = to
    }
    BackHandler(enabled = index > 0) { go(steps[index - 1]) }

    Scaffold(
        topBar = {
            Column(Modifier.windowInsetsPadding(WindowInsets.statusBars).padding(horizontal = 8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (index > 0) {
                        IconButton(onClick = { go(steps[index - 1]) }) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) }
                    } else {
                        Box(Modifier.size(48.dp))
                    }
                    Text(
                        t("onboarding_step", "current" to index + 1, "total" to steps.size),
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                    if (step != SetupStep.Ready) {
                        TextButton(onClick = onDone) { Text(t("skip")) }
                    } else {
                        Box(Modifier.size(48.dp))
                    }
                }
                LinearWavyProgressIndicator(
                    progress = { (index + 1f) / steps.size },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }
        },
        bottomBar = {
            Button(
                onClick = { if (step == SetupStep.Ready) onDone() else go(steps[index + 1]) },
                shapes = ButtonDefaults.shapes(),
                modifier = Modifier
                    .windowInsetsPadding(WindowInsets.navigationBars)
                    .fillMaxWidth()
                    .padding(horizontal = 24.dp, vertical = 16.dp),
            ) {
                Text(if (step == SetupStep.Ready) t("onboarding_start_listening") else t("continue"))
            }
        },
    ) { padding ->
        AnimatedContent(
            targetState = step,
            transitionSpec = {
                val forward = targetState.ordinal > initialState.ordinal
                slideInHorizontally { if (forward) it else -it } togetherWith slideOutHorizontally { if (forward) -it else it }
            },
            label = "setup",
        ) { shown ->
            LazyColumn(contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp)) {
                when (shown) {
                    SetupStep.Welcome -> welcomeStep(viewModel)
                    SetupStep.Music -> musicStep(viewModel) { editor = it }
                    SetupStep.Look -> lookStep(viewModel)
                    SetupStep.Playback -> playbackStep(viewModel)
                    SetupStep.Ready -> readyStep(viewModel)
                }
            }
        }
    }
}

private fun LazyListScope.heading(title: String, blurb: String?) {
    item {
        Column(Modifier.padding(horizontal = 24.dp, vertical = 16.dp)) {
            Text(title, style = MaterialTheme.typography.headlineMedium)
            blurb?.let {
                Text(it, Modifier.padding(top = 8.dp), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

private fun LazyListScope.welcomeStep(viewModel: KopuzViewModel) {
    item {
        Box(Modifier.fillMaxWidth().padding(top = 24.dp), contentAlignment = Alignment.Center) {
            Box(Modifier.size(120.dp).clip(MaterialTheme.shapes.extraLarge).background(MaterialTheme.colorScheme.primaryContainer)) {
                Image(painterResource(R.mipmap.ic_launcher_foreground), null, Modifier.size(120.dp))
            }
        }
    }
    heading(t("welcome_title"), t("onboarding_welcome_blurb"))
    item {
        val view by viewModel.config.collectAsStateWithLifecycle()
        var picking by remember { mutableStateOf(false) }
        val language = view?.config?.language.orEmpty()
        SettingsGroup {
            ListItem(
                colors = settingsCellColors(),
                modifier = Modifier.clip(CellShape).clickable { picking = true },
                headlineContent = { Text(t("language")) },
                supportingContent = { Text(languageName(language)) },
            )
        }
        if (picking) {
            LanguageDialog(language, onDismiss = { picking = false }) {
                picking = false
                viewModel.editConfig(ConfigEdit.newBuilder().setLanguage(it).build())
            }
        }
    }
}

private val FILLING = setOf(JobKind.JOB_KIND_SCAN, JobKind.JOB_KIND_LIBRARY_SYNC, JobKind.JOB_KIND_FAVORITES_SYNC, JobKind.JOB_KIND_PLAYLIST_SYNC)

private fun LazyListScope.musicStep(viewModel: KopuzViewModel, onEdit: (SourceEditor) -> Unit) {
    heading(t("music"), null)
    item {
        val sources by viewModel.sources.collectAsStateWithLifecycle()
        SettingsGroup { SourceRows(viewModel, sources, onEdit) }
    }
    item {
        val jobs by viewModel.jobs.collectAsStateWithLifecycle()
        val job = jobs.values.firstOrNull { it.kind in FILLING } ?: return@item
        SettingsGroup {
            Column(
                Modifier.fillMaxWidth().clip(CellShape).background(MaterialTheme.colorScheme.surfaceContainer).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(t("first_run_sync_title"), style = MaterialTheme.typography.titleMedium)
                Text(t("first_run_sync_hint"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (job.hasTotal() && job.total > 0) {
                    LinearWavyProgressIndicator(progress = { job.current.toFloat() / job.total }, Modifier.fillMaxWidth())
                } else {
                    LinearWavyProgressIndicator(Modifier.fillMaxWidth())
                }
            }
        }
    }
}

private fun LazyListScope.lookStep(viewModel: KopuzViewModel) {
    heading(t("appearance"), t("theme_description"))
    item {
        val view by viewModel.config.collectAsStateWithLifecycle()
        val style by UiStyles.style.collectAsStateWithLifecycle()
        val context = LocalContext.current
        SettingsGroup(t("ui_style")) { StyleOptions(style, view) { UiStyles.set(context, it) } }
        if (style == UiStyle.Kopuz) {
            val current = view?.config?.theme.orEmpty().ifBlank { DEFAULT_THEME }
            Text(
                t("theme"),
                Modifier.padding(start = 32.dp, top = 8.dp, bottom = 8.dp),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                items(themeNames(view)) { name ->
                    Column(
                        Modifier
                            .width(88.dp)
                            .clip(MaterialTheme.shapes.medium)
                            .selectable(name == current) { viewModel.editConfig(ConfigEdit.newBuilder().setTheme(name).build()) }
                            .padding(6.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Box(
                            Modifier.border(
                                if (name == current) 3.dp else 0.dp,
                                if (name == current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surface,
                                MaterialTheme.shapes.medium,
                            ).padding(4.dp),
                        ) {
                            ThemeSwatch(name, view, MaterialTheme.shapes.medium)
                        }
                        Text(
                            themeLabel(name),
                            Modifier.padding(top = 6.dp),
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
            }
        }
    }
    item {
        val view by viewModel.config.collectAsStateWithLifecycle()
        val config = view?.config ?: return@item
        SettingsGroup {
            SetupToggle(t("cover_art_background"), t("cover_art_background_description"), config.coverArtBackground) {
                viewModel.editConfig(ConfigEdit.newBuilder().setCoverArtBackground(it).build())
            }
        }
    }
}

private fun LazyListScope.playbackStep(viewModel: KopuzViewModel) {
    heading(t("settings_group_playback"), null)
    item {
        val view by viewModel.config.collectAsStateWithLifecycle()
        val capabilities by viewModel.capabilities.collectAsStateWithLifecycle()
        val config = view?.config ?: return@item
        SettingsGroup {
            Column(Modifier.fillMaxWidth().clip(CellShape).background(MaterialTheme.colorScheme.surfaceContainer).padding(horizontal = 16.dp, vertical = 12.dp)) {
                var seconds by remember(config.crossfadeSeconds) { mutableFloatStateOf(config.crossfadeSeconds.toFloat()) }
                LabeledSlider(t("crossfade"), seconds, 0f..12f, if (seconds < 1f) t("crossfade_off") else "%.0f s", steps = 11, onChange = { seconds = it }) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setCrossfadeSeconds(seconds.toInt()).build())
                }
            }
            SetupToggle(t("autoplay_radio"), null, config.autoplayRadio) {
                viewModel.editConfig(ConfigEdit.newBuilder().setAutoplayRadio(it).build())
            }
            SetupToggle(t("offline_cache_enabled"), null, !config.hasOfflineCacheEnabled() || config.offlineCacheEnabled) {
                viewModel.editConfig(ConfigEdit.newBuilder().setOfflineCacheEnabled(it).build())
            }
        }
        if (capabilities.watchHistory) {
            SettingsGroup(t("onboarding_privacy_title")) {
                SetupToggle(t("pause_watch_history"), t("onboarding_privacy_watch_history"), config.pauseWatchHistory) {
                    viewModel.editConfig(ConfigEdit.newBuilder().setPauseWatchHistory(it).build())
                }
            }
        }
    }
}

private fun LazyListScope.readyStep(viewModel: KopuzViewModel) {
    item {
        Box(Modifier.fillMaxWidth().padding(top = 48.dp), contentAlignment = Alignment.Center) {
            Icon(Icons.Rounded.CheckCircle, null, Modifier.size(96.dp), tint = MaterialTheme.colorScheme.primary)
        }
    }
    item {
        val library by viewModel.library.collectAsStateWithLifecycle()
        val sources by viewModel.sources.collectAsStateWithLifecycle()
        val line = if (sources.isEmpty()) {
            t("onboarding_ready_no_source")
        } else {
            t("onboarding_ready_summary", "tracks" to library.tracks.size, "albums" to library.albums.size)
        }
        Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(t("onboarding_ready_title"), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
            Text(
                line,
                Modifier.padding(top = 8.dp),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
    }
}

@Composable
private fun SetupToggle(title: String, detail: String?, checked: Boolean, onChange: (Boolean) -> Unit) {
    ListItem(
        colors = settingsCellColors(),
        modifier = Modifier.clip(CellShape).clickable { onChange(!checked) },
        headlineContent = { Text(title) },
        supportingContent = detail?.let { { Text(it) } },
        trailingContent = { Switch(checked = checked, onCheckedChange = onChange) },
    )
}
