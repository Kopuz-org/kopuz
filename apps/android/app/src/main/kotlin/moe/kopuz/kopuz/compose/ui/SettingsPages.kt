@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedButton
import android.net.Uri
import android.content.ClipData
import android.content.ClipboardManager
import android.text.format.DateUtils
import android.text.format.Formatter
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Cancel
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel
import moe.kopuz.kopuz.compose.accounts
import moe.kopuz.kopuz.compose.artworkSettings
import moe.kopuz.kopuz.compose.authenticateIntegration
import moe.kopuz.kopuz.compose.clearIntegration
import moe.kopuz.kopuz.compose.hubAccountKeyStatus
import moe.kopuz.kopuz.compose.hubCreateAccountKey
import moe.kopuz.kopuz.compose.hubDevices
import moe.kopuz.kopuz.compose.hubExportAccountKey
import moe.kopuz.kopuz.compose.hubImportAccountKey
import moe.kopuz.kopuz.compose.hubLogin
import moe.kopuz.kopuz.compose.hubLogout
import moe.kopuz.kopuz.compose.hubRegister
import moe.kopuz.kopuz.compose.hubRevoke
import moe.kopuz.kopuz.compose.hubStatus
import moe.kopuz.kopuz.compose.hubSyncNow
import moe.kopuz.kopuz.compose.hubSyncStatus
import moe.kopuz.kopuz.compose.installPlugin
import moe.kopuz.kopuz.compose.integrationPanels
import moe.kopuz.kopuz.compose.integrations
import moe.kopuz.kopuz.compose.jamCreate
import moe.kopuz.kopuz.compose.jamJoin
import moe.kopuz.kopuz.compose.jamLeave
import moe.kopuz.kopuz.compose.jamStatus
import moe.kopuz.kopuz.compose.plugins
import moe.kopuz.kopuz.compose.previewEqualizer
import moe.kopuz.kopuz.compose.previewReplayGain
import moe.kopuz.kopuz.compose.setArtworkSettings
import moe.kopuz.kopuz.compose.setIntegrationSettings
import moe.kopuz.kopuz.compose.setSourceSettings
import moe.kopuz.kopuz.compose.status
import moe.kopuz.kopuz.compose.storageQuota
import moe.kopuz.kopuz.compose.switchAccount
import moe.kopuz.kopuz.compose.testConnection
import moe.kopuz.kopuz.compose.uninstallPlugin
import moe.kopuz.kopuz.compose.validateRegistry
import moe.kopuz.kopuz.compose.validateSource

/** A settings page reached from the main list. */
enum class SettingsPage(val label: String) {
    Sources("sources"),
    Playback("settings_group_playback"),
    Lyrics("lyrics"),
    Appearance("appearance"),
    Library("settings_library"),
    Offline("offline_mode"),
    Audio("equalizer"),
    Artwork("artwork"),
    Registries("radio_registries"),
    Plugins("plugins"),
    Integrations("integrations"),
    Hub("hub"),
    Jam("jam"),
    About("artist_about"),
}

@Composable
fun SettingsPageScreen(
    page: SettingsPage,
    viewModel: KopuzViewModel,
    padding: PaddingValues,
    onBack: () -> Unit,
    onPage: (SettingsPage) -> Unit,
    onDownloads: () -> Unit,
    onEditSource: (SourceEditor) -> Unit,
) {
    when (page) {
        SettingsPage.Sources -> SourcesPage(viewModel, padding, onBack, onEditSource)
        SettingsPage.Playback -> PlaybackPage(viewModel, padding, onBack, onPage)
        SettingsPage.Lyrics -> LyricsPage(viewModel, padding, onBack)
        SettingsPage.Appearance -> AppearancePage(viewModel, padding, onBack)
        SettingsPage.Library -> LibraryPage(viewModel, padding, onBack)
        SettingsPage.Offline -> OfflinePage(viewModel, padding, onBack, onDownloads)
        SettingsPage.Audio -> AudioPage(viewModel, padding, onBack)
        SettingsPage.Artwork -> FieldsPage(
            t("settings_metadata"), padding, onBack,
            load = { viewModel.fetch { artworkSettings() } },
            save = { values -> viewModel.attempt { setArtworkSettings(values) }.onFailure(viewModel::failed).getOrNull() },
        )
        SettingsPage.Registries -> RegistriesPage(viewModel, padding, onBack)
        SettingsPage.Plugins -> PluginsPage(viewModel, padding, onBack)
        SettingsPage.Integrations -> IntegrationsPage(viewModel, padding, onBack)
        SettingsPage.Hub -> HubPage(viewModel, padding, onBack)
        SettingsPage.Jam -> JamPage(viewModel, padding, onBack)
        SettingsPage.About -> AboutPage(viewModel, padding, onBack)
    }
}

private val bandLabels = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")

@Composable
private fun AudioPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val view by viewModel.config.collectAsStateWithLifecycle()
    val config = view?.config ?: return
    val locks = view?.locksList.orEmpty()
    val eqLock = locks.firstOrNull { it.key == K.SettingKey.SETTING_KEY_EQUALIZER }
    val gainLock = locks.firstOrNull { it.key == K.SettingKey.SETTING_KEY_REPLAY_GAIN }
    val channelLock = locks.firstOrNull { it.key == K.SettingKey.SETTING_KEY_CHANNEL_MODE }
    var eq by remember(config.equalizer) { mutableStateOf(config.equalizer.normalized()) }
    var gain by remember(config.replayGain) { mutableStateOf(config.replayGain) }
    fun saveEq(next: K.EqualizerSettings) {
        eq = next
        viewModel.editConfig(K.ConfigEdit.newBuilder().setEqualizer(next).build())
    }
    fun previewEq(next: K.EqualizerSettings) {
        eq = next
        viewModel.command { previewEqualizer(next) }
    }
    fun saveGain(next: K.ReplayGainSettings) {
        gain = next
        viewModel.editConfig(K.ConfigEdit.newBuilder().setReplayGain(next).build())
    }
    ListPage(t("equalizer"), padding, onBack) {
        item {
            SettingsGroup(t("equalizer")) {
                eqLock?.let { entry(lockText(it), trailing = { Icon(Icons.Rounded.Lock, null) }, enabled = false) }
                toggle(t("equalizer"), eq.enabled, enabled = eqLock == null) { saveEq(eq.toBuilder().setEnabled(it).build()) }
                cell {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        K.EqPreset.entries.filter { it != K.EqPreset.EQ_PRESET_UNSPECIFIED && it != K.EqPreset.UNRECOGNIZED }.forEach { preset ->
                            FilterChip(
                                selected = eq.preset == preset,
                                enabled = eqLock == null,
                                onClick = {
                                    val next = eq.toBuilder().setPreset(preset)
                                        .clearBands().addAllBands(presetBands(preset, eq.bandsList))
                                    presetPreamp(preset)?.let { next.setPreampDb(it) }
                                    saveEq(next.build())
                                },
                                label = { Text(t("eq_preset_" + preset.name.removePrefix("EQ_PRESET_").lowercase())) },
                            )
                        }
                    }
                }
                cell {
                    eq.bandsList.forEachIndexed { index, value ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(bandLabels.getOrElse(index) { "" }, Modifier.padding(end = 8.dp), style = MaterialTheme.typography.labelMedium)
                            Slider(
                                value = value, valueRange = -12f..12f, enabled = eq.enabled && eqLock == null, modifier = Modifier.weight(1f),
                                onValueChange = { previewEq(eq.toBuilder().setBands(index, it).setPreset(K.EqPreset.EQ_PRESET_CUSTOM).build()) },
                                onValueChangeFinished = { saveEq(eq) },
                            )
                            Text("%+.0f".format(value), Modifier.padding(start = 8.dp), style = MaterialTheme.typography.labelMedium)
                        }
                    }
                    LabeledSlider(t("eq_preamp"), eq.preampDb, -12f..6f, "%+.1f dB", enabled = eq.enabled && eqLock == null, onChange = {
                        previewEq(eq.toBuilder().setPreampDb(it).build())
                    }) { saveEq(eq) }
                }
            }
        }
        item {
            SettingsGroup(t("replay_gain")) {
                gainLock?.let { entry(lockText(it), trailing = { Icon(Icons.Rounded.Lock, null) }, enabled = false) }
                cell {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(K.ReplayGainMode.REPLAY_GAIN_MODE_OFF, K.ReplayGainMode.REPLAY_GAIN_MODE_TRACK, K.ReplayGainMode.REPLAY_GAIN_MODE_ALBUM, K.ReplayGainMode.REPLAY_GAIN_MODE_AUTO).forEach { mode ->
                            FilterChip(
                                selected = gain.mode == mode,
                                enabled = gainLock == null,
                                onClick = { saveGain(gain.toBuilder().setMode(mode).build()) },
                                label = { Text(t("replay_gain_mode_" + mode.name.removePrefix("REPLAY_GAIN_MODE_").lowercase())) },
                            )
                        }
                    }
                }
                toggle(t("replay_gain_prevent_clipping"), gain.preventClipping, enabled = gainLock == null) { saveGain(gain.toBuilder().setPreventClipping(it).build()) }
                toggle(
                    t("replay_gain_youtube_loudness"),
                    if (gain.hasNormalizeLoudness()) gain.normalizeLoudness else true,
                    enabled = gainLock == null,
                ) { saveGain(gain.toBuilder().setNormalizeLoudness(it).build()) }
                cell {
                    LabeledSlider(t("replay_gain_preamp"), gain.preampDb, -15f..15f, "%+.1f dB", enabled = gainLock == null, onChange = {
                        gain = gain.toBuilder().setPreampDb(it).build()
                        viewModel.command { previewReplayGain(gain) }
                    }) { saveGain(gain) }
                    LabeledSlider(t("replay_gain_fallback"), gain.fallbackGainDb, -15f..15f, "%+.1f dB", enabled = gainLock == null, onChange = {
                        gain = gain.toBuilder().setFallbackGainDb(it).build()
                        viewModel.command { previewReplayGain(gain) }
                    }) { saveGain(gain) }
                }
            }
        }
        item {
            SettingsGroup(t("channel_mode")) {
                channelLock?.let { entry(lockText(it), trailing = { Icon(Icons.Rounded.Lock, null) }, enabled = false) }
                K.ChannelMode.entries.filter { it != K.ChannelMode.CHANNEL_MODE_UNSPECIFIED && it != K.ChannelMode.UNRECOGNIZED }.forEach { mode ->
                    val selected = config.channelMode == mode || (config.channelMode == K.ChannelMode.CHANNEL_MODE_UNSPECIFIED && mode == K.ChannelMode.CHANNEL_MODE_STEREO)
                    option(t("channel_mode_" + mode.name.removePrefix("CHANNEL_MODE_").lowercase()), selected, enabled = channelLock == null) {
                        viewModel.editConfig(K.ConfigEdit.newBuilder().setChannelMode(mode).build())
                    }
                }
            }
        }
    }
}

private fun K.EqualizerSettings.normalized(): K.EqualizerSettings =
    if (bandsCount == 10) this else toBuilder().clearBands().addAllBands(List(10) { bandsList.getOrElse(it) { 0f } }).build()

private fun presetBands(preset: K.EqPreset, current: List<Float>): List<Float> = when (preset) {
    K.EqPreset.EQ_PRESET_FLAT -> List(10) { 0f }
    K.EqPreset.EQ_PRESET_BASS_BOOST -> listOf(7f, 6.5f, 5f, 3.5f, 1f, -0.5f, -1f, -1.5f, -1.5f, -1.5f)
    K.EqPreset.EQ_PRESET_TREBLE_BOOST -> listOf(-1.5f, -1.5f, -1f, -0.5f, 0f, 0.5f, 2f, 4f, 6f, 6.5f)
    K.EqPreset.EQ_PRESET_VOCAL_BOOST -> listOf(-2.5f, -2f, -1.5f, 0f, 2.5f, 3.5f, 3f, 2.5f, 0.5f, -0.5f)
    K.EqPreset.EQ_PRESET_LOUDNESS -> listOf(5f, 4.5f, 3f, 1.5f, 0.5f, 0f, 1f, 2.5f, 4f, 4.5f)
    else -> current
}

private fun presetPreamp(preset: K.EqPreset): Float? = when (preset) {
    K.EqPreset.EQ_PRESET_FLAT -> 0f
    K.EqPreset.EQ_PRESET_BASS_BOOST -> -4f
    K.EqPreset.EQ_PRESET_TREBLE_BOOST -> -2f
    K.EqPreset.EQ_PRESET_VOCAL_BOOST -> -1.5f
    K.EqPreset.EQ_PRESET_LOUDNESS -> -5f
    else -> null
}

@Composable
fun LabeledSlider(
    title: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    format: String,
    enabled: Boolean = true,
    steps: Int = 0,
    onChange: (Float) -> Unit,
    onDone: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Row {
            Text(title, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Text(format.format(value), style = MaterialTheme.typography.labelLarge)
        }
        Slider(value = value.coerceIn(range), onValueChange = onChange, onValueChangeFinished = onDone, valueRange = range, steps = steps, enabled = enabled)
    }
}

@Composable
private fun RegistriesPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val view by viewModel.config.collectAsStateWithLifecycle()
    val registries = view?.config?.radioRegistriesList.orEmpty()
    val registryLock = view?.locksList?.firstOrNull { it.key == K.SettingKey.SETTING_KEY_RADIO_REGISTRIES }
    val locked = registryLock != null
    var url by remember { mutableStateOf("") }
    var checking by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun put(entry: K.RegistryEntry) =
        viewModel.editConfig(K.ConfigEdit.newBuilder().setRadioRegistries(K.RadioRegistryOp.newBuilder().setPut(entry)).build())
    ListPage(t("radio_registries"), padding, onBack) {
        item {
            SettingsGroup {
                registryLock?.let { entry(lockText(it), trailing = { Icon(Icons.Rounded.Lock, null) }, enabled = false) }
                registries.forEach { entry ->
                    toggle(entry.url, entry.enabled, if (entry.isDefault) t("radio_default_registry") else null, enabled = !locked) { put(entry.toBuilder().setEnabled(it).build()) }
                }
            }
        }
        val removable = registries.filter { !it.isDefault }
        if (removable.isNotEmpty()) {
            item {
                SettingsGroup {
                    removable.forEach { entry ->
                        entry(entry.url, trailing = {
                            IconButton(shapes = IconButtonDefaults.shapes(), enabled = !locked, onClick = {
                                viewModel.editConfig(
                                    K.ConfigEdit.newBuilder().setRadioRegistries(
                                        K.RadioRegistryOp.newBuilder().setRemove(K.RemoveRadioRegistry.newBuilder().setUrl(entry.url)),
                                    ).build(),
                                )
                            }) { Icon(Icons.Rounded.Delete, t("delete")) }
                        })
                    }
                }
            }
        }
        item {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    url, { url = it }, label = { Text(t("radio_registry_url")) }, singleLine = true,
                    enabled = !locked, modifier = Modifier.fillMaxWidth(),
                )
                Button(shapes = ButtonDefaults.shapes(), enabled = !locked && url.isNotBlank() && !checking, onClick = {
                    checking = true
                    scope.launch {
                        val target = url.trim()
                        viewModel.attempt { validateRegistry(target) }.onSuccess { count ->
                            viewModel.notify(t("radio_registry_found", "count" to count))
                            put(K.RegistryEntry.newBuilder().setUrl(target).setEnabled(true).build())
                            url = ""
                        }.onFailure(viewModel::failed)
                        checking = false
                    }
                }) { Text(t("add")) }
            }
        }
    }
}

@Composable
private fun PluginsPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    var revision by remember { mutableIntStateOf(0) }
    val catalog by produceState<K.PluginCatalog?>(null, revision) { value = viewModel.fetch { plugins() } }
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf<String?>(null) }
    fun run(id: String, block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Unit) {
        busy = id
        scope.launch {
            viewModel.attempt(block).onFailure(viewModel::failed)
            viewModel.forgetPlugins()
            busy = null
            revision++
        }
    }
    ListPage(t("plugins"), padding, onBack) {
        val list = catalog
        if (list == null) {
            item { Centered(PaddingValues(32.dp)) { androidx.compose.material3.LoadingIndicator() } }
            return@ListPage
        }
        if (list.hasMarketplaceError()) item { Message(t("plugins_marketplace_unreachable", "error" to list.marketplaceError), null) }
        item {
            SettingsGroup {
                list.pluginsList.forEach { plugin ->
                    row { shapes ->
                        val installed = plugin.hasInstalledVersion()
                        GroupItem(
                            shapes,
                            supportingContent = {
                                Column {
                                    Text(plugin.description, maxLines = 3)
                                    val version = if (installed) plugin.installedVersion else plugin.availableVersion
                                    Text(
                                        listOf(plugin.author, version).filter { it.isNotBlank() }.joinToString(" · "),
                                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    if (plugin.networkCount > 0) {
                                        Text(t("plugin_reaches", "hosts" to plugin.networkList.joinToString(", ")), style = MaterialTheme.typography.bodySmall)
                                    }
                                }
                            },
                            trailingContent = {
                                when {
                                    busy == plugin.id -> androidx.compose.material3.LoadingIndicator(Modifier.padding(4.dp))
                                    plugin.system -> Unit
                                    installed && plugin.hasUpdate() -> FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = { run(plugin.id) { installPlugin(plugin.id, plugin.networkList) } }) { Text(t("plugin_update")) }
                                    installed -> OutlinedButton(shapes = ButtonDefaults.shapes(), onClick = { run(plugin.id) { uninstallPlugin(plugin.id) } }) { Text(t("plugin_remove")) }
                                    else -> FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = { run(plugin.id) { installPlugin(plugin.id, plugin.networkList) } }) { Text(t("plugin_install")) }
                                }
                            },
                        ) { Text(plugin.name) }
                    }
                }
            }
        }
    }
}

@Composable
private fun IntegrationsPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    var revision by remember { mutableIntStateOf(0) }
    val list by produceState(emptyList<K.IntegrationInfo>(), revision) { value = viewModel.fetch { integrations() }.orEmpty() }
    val panels by produceState(emptyList<K.IntegrationPanel>(), revision) { value = viewModel.fetch { integrationPanels() }.orEmpty() }
    val scope = rememberCoroutineScope()
    fun run(block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Unit) {
        scope.launch {
            viewModel.attempt(block).onFailure(viewModel::failed)
            revision++
        }
    }
    ListPage(t("settings_connectivity"), padding, onBack) {
        list.forEach { integration ->
            item(key = "i:" + integration.id) {
                val values = remember(integration) { mutableStateMapOf<String, String>().apply { integration.fieldsList.forEach { if (it.hasValue()) put(it.key, it.value) } } }
                Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(I18n.text(integration.name), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                            if (integration.configured) Icon(Icons.Rounded.CheckCircle, t("connected"), tint = MaterialTheme.colorScheme.primary)
                        }
                        integration.fieldsList.filter { visible(it, values) }.forEach { field ->
                            Field(field, values[field.key].orEmpty(), null) { values[field.key] = it }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            if (integration.fieldsCount > 0) {
                                FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = {
                                    val changed = integration.fieldsList.filter { values[it.key].orEmpty() != it.value }
                                        .map { K.FieldValue.newBuilder().setKey(it.key).setValue(values[it.key].orEmpty()).build() }
                                    run { setIntegrationSettings(integration.id, changed) }
                                }) { Text(t("save")) }
                            }
                            if (integration.connect == K.ConnectKind.CONNECT_KIND_WEB_SIGN_IN || integration.connect == K.ConnectKind.CONNECT_KIND_BROWSER_PROFILE) {
                                Button(shapes = ButtonDefaults.shapes(), onClick = { run { authenticateIntegration(integration.id) } }) { Text(t("integration_connect", "name" to I18n.text(integration.name))) }
                            }
                            if (integration.configured) {
                                TextButton(onClick = { run { clearIntegration(integration.id) } }) { Text(t("integration_disconnect")) }
                            }
                        }
                    }
                }
            }
        }
        items(panels, key = { "p:" + it.id }) { panel -> IntegrationPanelView(panel, viewModel) { revision++ } }
    }
}

/** Mirrors the daemon's `is_public_hub`, which refuses single sign-on there. */
private fun isPublicHub(url: String): Boolean =
    url.isBlank() || Uri.parse(url.trim()).host?.trimEnd('.')?.lowercase() == "public-sync.kopuz.moe"

@Composable
private fun HubPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    var revision by remember { mutableIntStateOf(0) }
    val view by viewModel.config.collectAsStateWithLifecycle()
    val config = view?.config
    val urlLock = view?.locksList.orEmpty().firstOrNull { it.key == K.SettingKey.SETTING_KEY_HUB_URL }
    // Read again after a server change for the same reason as the sync status below.
    val wantUrl = config?.hubUrl?.trim()?.trimEnd('/')
    val ssoSignIns by viewModel.ssoSignIns.collectAsStateWithLifecycle()
    val status by produceState<K.HubStatus?>(null, revision, wantUrl, ssoSignIns) {
        repeat(10) { tries ->
            value = viewModel.fetch { hubStatus() }
            // A failed read is tried again: the page stays on its spinner while there is no status.
            if (value != null && (wantUrl.isNullOrEmpty() || value?.hubUrl == wantUrl)) return@produceState
            if (tries < 9) kotlinx.coroutines.delay(300)
        }
    }
    // A managed setting that appears drops the typed draft, which could not be saved any more.
    var server by remember(config?.hubUrl, urlLock != null) { mutableStateOf(config?.hubUrl.orEmpty()) }
    val serverError by viewModel.hubUrlError.collectAsStateWithLifecycle()
    LaunchedEffect(config?.hubUrl, urlLock != null) { viewModel.clearHubUrlError() }
    val savingServer by viewModel.savingHubUrl.collectAsStateWithLifecycle()
    // Signing in waits for a typed address to be saved, so credentials never go to another server.
    val serverUnsaved = config != null && server.trim() != config.hubUrl.trim()
    val serverPending = savingServer || config == null || serverUnsaved
    // Keyed on the setting too, so the label and Sync Now follow the toggle without reopening the page.
    // The session applies the edit after it returns, so read again for a moment until the two agree.
    val wantSync = config?.hubSyncEnabled
    val sync by produceState<K.HubSyncStatus?>(null, revision, wantSync, ssoSignIns) {
        repeat(10) { tries ->
            value = viewModel.fetch { hubSyncStatus() }
            if (wantSync == null || value?.enabled == wantSync || value == null) return@produceState
            if (tries < 9) kotlinx.coroutines.delay(300)
        }
    }
    val devices by produceState(emptyList<K.HubDeviceInfo>(), revision, status?.signedIn) {
        value = if (status?.signedIn == true) viewModel.fetch { hubDevices() }.orEmpty() else emptyList()
    }
    // Sync and remote control stay off until this device holds the account's encryption key.
    val key by produceState<K.HubAccountKeyStatus?>(null, revision, status?.signedIn) {
        value = if (status?.signedIn == true) viewModel.fetch { hubAccountKeyStatus() } else null
    }
    // Keyed on the account and its key, so a revealed code is dropped on sign-out or a key change,
    // and an export that finishes for a previous account writes into state nobody shows any more.
    val keyOwner = status?.takeIf { it.signedIn }?.user?.userId
    var recoveryCode by remember(keyOwner, key?.fingerprint) { mutableStateOf<String?>(null) }
    var exporting by remember(keyOwner, key?.fingerprint) { mutableStateOf(false) }
    var keyBusy by remember(keyOwner) { mutableStateOf(false) }
    var codeInput by remember(keyOwner) { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    var email by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var registering by remember { mutableStateOf(false) }
    fun run(block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Unit) {
        scope.launch {
            viewModel.attempt(block).onFailure(viewModel::failed)
            revision++
        }
    }
    ListPage(t("hub_account"), padding, onBack) {
        val current = status
        if (current == null) {
            item { Centered(PaddingValues(32.dp)) { androidx.compose.material3.LoadingIndicator() } }
            return@ListPage
        }
        if (!current.signedIn) {
            item {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        server, { server = it; viewModel.clearHubUrlError() },
                        label = { Text(t("hub_server_url")) },
                        supportingText = { Text(urlLock?.let(::lockText) ?: serverError ?: t("hub_server_url_description")) },
                        isError = serverError != null, enabled = urlLock == null && !savingServer, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (savingServer || serverUnsaved) {
                        FilledTonalButton(
                            shapes = ButtonDefaults.shapes(), enabled = !savingServer && server.isNotBlank(),
                            onClick = { viewModel.saveHubUrl(server.trim()) },
                        ) { Text(t("save")) }
                    }
                    if (registering) OutlinedTextField(name, { name = it }, label = { Text(t("hub_display_name")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(email, { email = it }, label = { Text(t("hub_email")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(
                        password, { password = it }, label = { Text(t("password")) }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(), modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(shapes = ButtonDefaults.shapes(), enabled = !serverPending && email.isNotBlank() && password.isNotBlank(), onClick = {
                            run { if (registering) hubRegister(email, password, name) else hubLogin(email, password) }
                        }) { Text(t(if (registering) "hub_create_account" else "hub_sign_in")) }
                        TextButton(onClick = { registering = !registering }) { Text(t(if (registering) "hub_switch_to_login" else "hub_switch_to_register")) }
                    }
                    // The public hub only takes email and password.
                    if (!isPublicHub(current.hubUrl)) {
                        OutlinedButton(
                            onClick = viewModel::signInWithSso, shapes = ButtonDefaults.shapes(),
                            enabled = !serverPending, modifier = Modifier.fillMaxWidth(),
                        ) { Text(t("hub_continue_with", "provider" to "SSO")) }
                    }
                }
            }
            return@ListPage
        }
        item {
            SettingsGroup {
                entry(current.user.displayName.ifBlank { current.user.email }, current.user.email, trailing = {
                    TextButton(onClick = { run { hubLogout() } }) { Text(t("sign_out")) }
                })
                if (config != null) {
                    toggle(t("hub_sync_enabled"), config.hubSyncEnabled) { viewModel.editConfig(K.ConfigEdit.newBuilder().setHubSyncEnabled(it).build()) }
                    toggle(t("hub_remote_control_enabled"), config.hubRemoteControlEnabled) {
                        viewModel.editConfig(K.ConfigEdit.newBuilder().setHubRemoteControlEnabled(it).build())
                    }
                }
                sync?.let { state ->
                    val label = when {
                        config?.hubSyncEnabled == true && key?.present == false -> "hub_key_needed"
                        !state.enabled -> "hub_sync_status_off"
                        state.syncing -> "hub_sync_status_syncing"
                        state.connected -> "hub_sync_status_synced"
                        else -> "disconnected"
                    }
                    entry(
                        t(label),
                        if (state.hasLastError()) state.lastError
                        else if (state.lastSyncedAtUnix > 0) DateUtils.getRelativeTimeSpanString(state.lastSyncedAtUnix * 1000).toString()
                        else t("hub_sync_status_pending", "count" to state.pendingOps),
                        trailing = if (state.enabled) {
                            { FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = { run { hubSyncNow() } }) { Text(t("hub_sync_now")) } }
                        } else {
                            null
                        },
                    )
                }
            }
        }
        key?.let { keyStatus ->
            item {
                if (keyStatus.present) {
                    SettingsGroup(t("hub_key_title")) {
                        entry(
                            t("hub_key_fingerprint", "fingerprint" to keyStatus.fingerprint),
                            trailing = {
                                // One export at a time, so a late result cannot reveal the code again after Hide.
                                TextButton(enabled = !exporting, onClick = {
                                    if (recoveryCode != null) recoveryCode = null
                                    else {
                                        exporting = true
                                        scope.launch {
                                            viewModel.attempt { hubExportAccountKey() }
                                                .onSuccess { recoveryCode = it }
                                                .onFailure(viewModel::failed)
                                            exporting = false
                                        }
                                    }
                                }) { Text(t(if (recoveryCode == null) "hub_key_show" else "hub_key_hide")) }
                            },
                        )
                        recoveryCode?.let { code ->
                            entry(code, t("hub_key_code_hint"), trailing = {
                                Row {
                                    TextButton(onClick = {
                                        context.getSystemService(ClipboardManager::class.java)
                                            ?.setPrimaryClip(ClipData.newPlainText(t("hub_key_title"), code))
                                        viewModel.notify(t("hub_key_copied"))
                                    }) { Text(t("hub_key_copy")) }
                                    TextButton(onClick = { shareText(context, code) }) { Text(t("share")) }
                                }
                            })
                        }
                    }
                } else {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(t("hub_key_title"), style = MaterialTheme.typography.titleMedium)
                        Text(t("hub_key_missing"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        OutlinedTextField(
                            codeInput, { codeInput = it.trim() }, label = { Text(t("hub_key_code_placeholder")) }, singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                            trailingIcon = {
                                IconButton(onClick = {
                                    context.getSystemService(ClipboardManager::class.java)?.primaryClip
                                        ?.takeIf { it.itemCount > 0 }
                                        ?.getItemAt(0)?.coerceToText(context)?.toString()?.trim()
                                        ?.let { codeInput = it }
                                }) { Icon(Icons.Rounded.ContentPaste, t("paste")) }
                            },
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            fun keyAction(block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Unit) {
                                keyBusy = true
                                scope.launch {
                                    viewModel.attempt(block).onFailure(viewModel::failed)
                                    keyBusy = false
                                    revision++
                                }
                            }
                            Button(shapes = ButtonDefaults.shapes(), enabled = !keyBusy && codeInput.isNotBlank(), onClick = {
                                val code = codeInput
                                keyAction {
                                    hubImportAccountKey(code)
                                    codeInput = ""
                                }
                            }) { Text(t("hub_key_import")) }
                            OutlinedButton(shapes = ButtonDefaults.shapes(), enabled = !keyBusy, onClick = { keyAction { hubCreateAccountKey() } }) {
                                Text(t("hub_key_create"))
                            }
                        }
                    }
                }
            }
        }
        item {
            SettingsGroup(t("hub_devices")) {
                devices.forEach { device ->
                    entry(
                        device.name + if (device.isCurrent) " · " + t("hub_this_device") else "",
                        listOf(device.platform, DateUtils.getRelativeTimeSpanString(device.lastSeenAtUnix * 1000).toString()).joinToString(" · "),
                        trailing = if (!device.isCurrent) {
                            { IconButton(shapes = IconButtonDefaults.shapes(), onClick = { run { hubRevoke(device.deviceId) } }) { Icon(Icons.Rounded.RemoveCircleOutline, t("hub_revoke_device")) } }
                        } else {
                            null
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun JamPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    var revision by remember { mutableIntStateOf(0) }
    val status by produceState<K.JamStatus?>(null, revision) { value = viewModel.fetch { jamStatus() } }
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var policy by remember { mutableStateOf(K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE) }
    var seed by remember { mutableStateOf(true) }
    fun run(block: suspend moe.kopuz.kopuz.compose.Daemon.() -> Unit) {
        scope.launch {
            viewModel.attempt(block).onFailure(viewModel::failed)
            revision++
        }
    }
    ListPage(t("hub_jam"), padding, onBack) {
        val current = status
        current?.takeIf { it.hasLastError() }?.let { item { Message(t("jam_error"), it.lastError) } }
        val room = current?.takeIf { it.hasActive() }?.active
        if (room != null) {
            item {
                SettingsGroup {
                    entry(room.name, room.inviteCode, trailing = {
                        TextButton(onClick = { shareText(context, room.inviteUrl.ifBlank { room.inviteCode }) }) { Text(t("share")) }
                    })
                }
            }
            item {
                SettingsGroup(t("hub_jam_members")) {
                    room.membersList.forEach { member -> entry(member.displayName + if (member.isHost) " · " + t("jam_host") else "") }
                }
            }
            item {
                Row(Modifier.padding(16.dp)) { OutlinedButton(shapes = ButtonDefaults.shapes(), onClick = { run { jamLeave() } }) { Text(t("hub_jam_leave")) } }
            }
            return@ListPage
        }
        item {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(t("hub_jam_start"), style = MaterialTheme.typography.titleMedium)
                OutlinedTextField(name, { name = it }, label = { Text(t("jam_name")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(
                        K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE to "jam_policy_shared_queue",
                        K.JamControlPolicy.JAM_CONTROL_POLICY_EVERYONE to "jam_policy_everyone",
                        K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_ONLY to "jam_policy_host_only",
                    ).forEach { (value, label) -> FilterChip(selected = policy == value, onClick = { policy = value }, label = { Text(t(label)) }) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(t("jam_seed_queue"), Modifier.weight(1f))
                    Switch(checked = seed, onCheckedChange = { seed = it })
                }
                Button(shapes = ButtonDefaults.shapes(), enabled = name.isNotBlank(), onClick = { run { jamCreate(name, policy, seed) } }) { Text(t("create")) }
                Text(t("hub_jam_join"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 16.dp))
                OutlinedTextField(code, { code = it }, label = { Text(t("hub_jam_invite_code")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                FilledTonalButton(shapes = ButtonDefaults.shapes(), enabled = code.isNotBlank(), onClick = { run { jamJoin(code.trim()) } }) { Text(t("hub_jam_join")) }
            }
        }
    }
}

@Composable
private fun AboutPage(viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val view by viewModel.config.collectAsStateWithLifecycle()
    val status by produceState<K.DaemonStatus?>(null) { value = viewModel.fetch { status() } }
    val app = remember { context.packageManager.getPackageInfo(context.packageName, 0) }
    var editingLogUrl by remember { mutableStateOf(false) }
    val config = view?.config
    val enabledLock = view?.locksList?.firstOrNull { it.key == K.SettingKey.SETTING_KEY_LOG_COLLECTION_ENABLED }
    val urlLock = view?.locksList?.firstOrNull { it.key == K.SettingKey.SETTING_KEY_LOG_COLLECTION_URL }
    ListPage(t("artist_about"), padding, onBack) {
        if (config != null) {
            item {
                SettingsGroup(t("logs")) {
                    if (enabledLock != null) {
                        entry(
                            t("log_collection"),
                            lockText(enabledLock),
                            trailing = { Icon(Icons.Rounded.Lock, null) },
                            enabled = false,
                        )
                    } else {
                        toggle(
                            t("log_collection"),
                            config.hasLogCollectionEnabled() && config.logCollectionEnabled,
                            t("log_collection_description"),
                        ) { on ->
                            viewModel.editConfig(
                                K.ConfigEdit.newBuilder()
                                    .setLogCollectionEnabled(K.OptionalBool.newBuilder().setValue(on))
                                    .build(),
                            )
                        }
                    }
                    val currentUrl = config.logCollectionUrl.ifBlank { "https://logs.kopuz.moe" }
                    entry(
                        t("log_collection_url"),
                        urlLock?.let(::lockText) ?: currentUrl,
                        enabled = urlLock == null,
                    ) { editingLogUrl = true }
                }
            }
        }
        item {
            SettingsGroup {
                entry("Kopuz", app.versionName.orEmpty())
                status?.let { daemon ->
                    entry(t("daemon_version"), daemon.version)
                    entry(t("daemon_uptime"), DateUtils.formatElapsedTime(daemon.uptimeSecs.toLong()))
                    entry(t("protocol_revision"), daemon.protoRevision.toString())
                }
            }
        }
    }
    if (editingLogUrl) {
        val scope = rememberCoroutineScope()
        var text by remember {
            mutableStateOf(config?.logCollectionUrl?.ifBlank { "https://logs.kopuz.moe" } ?: "https://logs.kopuz.moe")
        }
        var saving by remember { mutableStateOf(false) }
        var error by remember { mutableStateOf<String?>(null) }
        AlertDialog(
            onDismissRequest = { if (!saving) editingLogUrl = false },
            title = { Text(t("log_collection_url")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(t("log_collection_url_description"), style = MaterialTheme.typography.bodySmall)
                    OutlinedTextField(
                        text,
                        { text = it; error = null },
                        singleLine = true,
                        isError = error != null,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    error?.let {
                        Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !saving,
                    onClick = {
                        val value = text.trim().ifEmpty { "https://logs.kopuz.moe" }
                        scope.launch {
                            saving = true
                            error = null
                            viewModel.submitConfigEdit(K.ConfigEdit.newBuilder().setLogCollectionUrl(value).build())
                                .onSuccess { outcome ->
                                    when (outcome.outcomeCase) {
                                        K.EditOutcome.OutcomeCase.APPLIED -> editingLogUrl = false
                                        K.EditOutcome.OutcomeCase.INVALID -> error = outcome.invalid.reason.ifBlank { t("invalid_server_url") }
                                        K.EditOutcome.OutcomeCase.LOCKED -> error = urlLock?.let(::lockText) ?: t("downloader_status_failed")
                                        else -> error = t("downloader_status_failed")
                                    }
                                }
                                .onFailure { err ->
                                    error = err.message ?: t("downloader_status_failed")
                                }
                            saving = false
                        }
                    },
                ) { Text(t("save")) }
            },
            dismissButton = {
                TextButton(enabled = !saving, onClick = { editingLogUrl = false }) { Text(t("cancel")) }
            },
        )
    }
}

/** One source's tools: its settings, accounts, a connection test, a validity check and its storage. */
@Composable
fun SourceToolsScreen(source: K.SourceInfo, viewModel: KopuzViewModel, padding: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var revision by remember { mutableIntStateOf(0) }
    val caps = source.capabilities
    val accounts by produceState(emptyList<K.SourceAccount>(), revision) {
        value = if (caps.accounts) viewModel.fetch { accounts(source.id) }.orEmpty() else emptyList()
    }
    val quota by produceState<K.StorageQuota?>(null, revision) { value = if (caps.storageQuota) viewModel.fetch { storageQuota(source.id) } else null }
    var checks by remember { mutableStateOf<List<K.ConnectionCheck>?>(null) }
    var state by remember { mutableStateOf<K.SourceState?>(null) }
    val values = remember(source) { mutableStateMapOf<String, String>().apply { source.settingsList.forEach { if (it.hasValue()) put(it.key, it.value) } } }
    ListPage(source.name, padding, onBack) {
        if (source.settingsCount > 0) {
            item { SectionTitle(t("settings")) }
            fieldRows(source.settingsList, values)
            item {
                Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalArrangement = Arrangement.End) {
                    Button(shapes = ButtonDefaults.shapes(), onClick = {
                        val changed = source.settingsList.filter { values[it.key].orEmpty() != it.value }
                            .map { K.FieldValue.newBuilder().setKey(it.key).setValue(values[it.key].orEmpty()).build() }
                        viewModel.command { setSourceSettings(source.id, changed) }
                    }) { Text(t("save")) }
                }
            }
        }
        if (accounts.isNotEmpty()) {
            item {
                SettingsGroup(t("source_account")) {
                    accounts.forEach { account ->
                        option(account.name, account.active, if (account.hasHandle()) account.handle else null) {
                            scope.launch {
                                viewModel.attempt { switchAccount(source.id, account.takeIf { it.hasId() }?.id) }.onFailure(viewModel::failed)
                                revision++
                            }
                        }
                    }
                }
            }
        }
        quota?.let { q ->
            item {
                SettingsGroup {
                    cell {
                        Text(
                            t("cloud_storage_usage", "used" to Formatter.formatShortFileSize(context, q.usedBytes), "total" to Formatter.formatShortFileSize(context, q.quotaBytes)),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        if (q.quotaBytes > 0) {
                            LinearWavyProgressIndicator(progress = { (q.usedBytes.toFloat() / q.quotaBytes).coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
                        }
                    }
                }
            }
        }
        item { SectionTitle(t("connectivity")) }
        item {
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton(shapes = ButtonDefaults.shapes(), onClick = { scope.launch { checks = viewModel.attempt { testConnection(source.id) }.onFailure(viewModel::failed).getOrNull() } }) {
                    Text(t("connection_test"))
                }
                OutlinedButton(shapes = ButtonDefaults.shapes(), onClick = { scope.launch { state = viewModel.attempt { validateSource(source.id) }.onFailure(viewModel::failed).getOrNull() } }) {
                    Text(t("source_validate"))
                }
            }
        }
        val outcome = state?.takeIf { it != K.SourceState.SOURCE_STATE_UNSPECIFIED }
        val list = checks?.filter { it.step != K.CheckStep.CHECK_STEP_UNSPECIFIED }
        if (outcome != null || !list.isNullOrEmpty()) {
            item {
                SettingsGroup {
                    outcome?.let { entry(t("source_state_" + it.name.removePrefix("SOURCE_STATE_").lowercase())) }
                    list?.forEach { check ->
                        entry(
                            t("connection_step_" + check.step.name.removePrefix("CHECK_STEP_").lowercase()),
                            check.detail.takeIf { it.isNotBlank() },
                            leading = {
                                when (check.outcome) {
                                    K.CheckOutcome.CHECK_OUTCOME_PASSED -> Icon(Icons.Rounded.CheckCircle, null, tint = MaterialTheme.colorScheme.primary)
                                    K.CheckOutcome.CHECK_OUTCOME_FAILED -> Icon(Icons.Rounded.ErrorOutline, null, tint = MaterialTheme.colorScheme.error)
                                    else -> Icon(Icons.Rounded.Cancel, null)
                                }
                            },
                        )
                    }
                }
            }
        }
    }
}
