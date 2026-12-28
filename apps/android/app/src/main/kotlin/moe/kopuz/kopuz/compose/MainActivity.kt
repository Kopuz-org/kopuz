package moe.kopuz.kopuz.compose

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.PowerManager
import android.provider.DocumentsContract
import android.provider.Settings
import android.util.Log
import android.graphics.Color
import java.io.File
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.ui.graphics.luminance
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import moe.kopuz.kopuz.AppHost
import moe.kopuz.kopuz.MediaReceiver
import moe.kopuz.kopuz.MediaSessionHelper
import moe.kopuz.kopuz.compose.ui.KopuzApp
import moe.kopuz.kopuz.compose.ui.KopuzTheme

class MainActivity : ComponentActivity(), AppHost {
    private val viewModel: KopuzViewModel by viewModels()
    var inPicture by androidx.compose.runtime.mutableStateOf(false)
        private set

    override fun onPictureInPictureModeChanged(active: Boolean, configuration: android.content.res.Configuration) {
        super.onPictureInPictureModeChanged(active, configuration)
        inPicture = active
    }

    private var resumed = false
    private var batteryExemptionPending = false

    private val mediaPermission =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
            val wanted = buildSet {
                add(audioPermission)
                if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.READ_MEDIA_IMAGES)
            }
            if (grants.keys.none { it in wanted }) return@registerForActivityResult
            val granted = MediaSessionHelper.hasMediaPermission(this)
            MediaReceiver.nativeOnAction(if (granted) "media-granted" else "media-denied")
            if (granted) viewModel.rescan()
        }

    /** The launcher shortcut this launch came from, until the UI has acted on it. */
    private val shortcut = androidx.compose.runtime.mutableStateOf<String?>(null)

    /** Set while the UI, not the daemon, is waiting on the folder picker. */
    private var pendingFolder: ((String?) -> Unit)? = null
    private var rustFolderPending = false

    private val folderPicker =
        registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
            val path = uri?.let(::treeUriToPath)
            if (uri != null && path == null) Log.w(TAG, "picked folder has no filesystem path: $uri")
            val reply = pendingFolder
            pendingFolder = null
            if (reply != null) {
                rustFolderPending = false
                reply(path)
            } else {
                rustFolderPending = false
                MediaReceiver.nativeOnAction(if (path != null) "folder-picked:$path" else "folder-cancelled")
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        AppHost.current = this
        KopuzCore.load()
        I18n.load(this, null)
        moe.kopuz.kopuz.compose.ui.UiStyles.load(this)
        MediaSessionHelper.init(this)
        askForPermissions()
        rustFolderPending = savedInstanceState?.getBoolean(RUST_FOLDER, false) ?: false
        if (savedInstanceState == null) shortcut.value = intent?.let(::shortcutOf)
        publishShortcuts()
        setContent {
            val config by viewModel.config.collectAsStateWithLifecycle()
            val style by moe.kopuz.kopuz.compose.ui.UiStyles.style.collectAsStateWithLifecycle()
            KopuzTheme(config, style, viewModel) {
                val dark = MaterialTheme.colorScheme.background.luminance() < 0.179f
                LaunchedEffect(dark) {
                    val bars = if (dark) {
                        SystemBarStyle.dark(Color.TRANSPARENT)
                    } else {
                        SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
                    }
                    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
                }
                val prefs = remember { getSharedPreferences(PREFS, MODE_PRIVATE) }
                val onboarded = remember { prefs.getBoolean(ONBOARDED, false) }
                KopuzApp(
                    viewModel = viewModel,
                    onboarded = onboarded,
                    onOnboarded = { prefs.edit().putBoolean(ONBOARDED, true).apply() },
                    pickFolder = { reply ->
                        if (rustFolderPending) {
                            rustFolderPending = false
                            MediaReceiver.nativeOnAction("folder-cancelled")
                        }
                        pendingFolder = reply
                        folderPicker.launch(null)
                    },
                    shortcut = shortcut.value,
                    onShortcut = { shortcut.value = null },
                )
            }
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean(RUST_FOLDER, rustFolderPending)
        super.onSaveInstanceState(outState)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        shortcutOf(intent)?.let { shortcut.value = it }
    }

    /** A launcher shortcut, or text shared to Kopuz from another app. */
    private fun shortcutOf(intent: Intent): String? = when (intent.action) {
        android.provider.MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH -> "voice:" + intent.getStringExtra(android.app.SearchManager.QUERY).orEmpty()
        Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)?.takeIf { it.isNotBlank() }?.let { SHARED + it.trim() }
        else -> intent.getStringExtra(SHORTCUT)
    }

    /** Long-press shortcuts on the launcher icon, labelled in the app's own language. */
    private fun publishShortcuts() {
        val manager = getSystemService(android.content.pm.ShortcutManager::class.java) ?: return
        fun entry(id: String, label: String, icon: Int) = android.content.pm.ShortcutInfo.Builder(this, id)
            .setShortLabel(label)
            .setIcon(android.graphics.drawable.Icon.createWithResource(this, icon))
            .setIntent(Intent(this, MainActivity::class.java).setAction(Intent.ACTION_VIEW).putExtra(SHORTCUT, id))
            .build()
        runCatching {
            manager.dynamicShortcuts = listOf(
                entry("search", I18n.t("search"), android.R.drawable.ic_menu_search),
                entry("shuffle", I18n.t("shuffle"), android.R.drawable.ic_media_play),
                entry("library", I18n.t("library"), android.R.drawable.ic_menu_agenda),
            )
        }.onFailure { Log.w(TAG, "shortcuts", it) }
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        viewModel.onForeground()
        if (batteryExemptionPending) askBatteryExemption()
    }

    override fun onPause() {
        resumed = false
        super.onPause()
    }

    override fun onDestroy() {
        if (AppHost.current === this) AppHost.current = null
        super.onDestroy()
    }

    private val audioPermission: String
        get() = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE

    private fun askForPermissions() {
        val wanted = buildList {
            add(audioPermission)
            if (Build.VERSION.SDK_INT >= 33) {
                add(Manifest.permission.READ_MEDIA_IMAGES)
                add(Manifest.permission.POST_NOTIFICATIONS)
            }
        }.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (wanted.isNotEmpty()) mediaPermission.launch(wanted.toTypedArray())
    }

    /** Asked once ever, when playback first starts, so the screen-off player is not put to sleep. */
    override fun askBatteryExemption() = runOnUiThread {
        batteryExemptionPending = true
        if (!resumed) return@runOnUiThread
        batteryExemptionPending = false
        val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
        if (prefs.getBoolean(ASKED_BATTERY, false)) return@runOnUiThread
        prefs.edit().putBoolean(ASKED_BATTERY, true).apply()
        val power = getSystemService(PowerManager::class.java)
        if (power.isIgnoringBatteryOptimizations(packageName)) return@runOnUiThread
        try {
            startActivity(
                Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS)
                    .setData(Uri.parse("package:$packageName")),
            )
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "no battery optimization settings", error)
        }
    }

    override fun sendToBack() = runOnUiThread { moveTaskToBack(true) }

    override fun openFolderPicker(): Boolean {
        runOnUiThread {
            pendingFolder?.invoke(null)
            pendingFolder = null
            rustFolderPending = true
            folderPicker.launch(null)
        }
        return true
    }

    /** A document tree's storage path, for trees on the device's own storage. */
    private fun treeUriToPath(uri: Uri): String? {
        val docId = runCatching { DocumentsContract.getTreeDocumentId(uri) }.getOrNull() ?: return null
        if (docId.startsWith("raw:")) {
            val raw = docId.removePrefix("raw:")
            if (!raw.startsWith('/') || ".." in raw.split('/')) return null
            val allowed = listOf("/storage", "/mnt", "/sdcard").any { raw == it || raw.startsWith("$it/") }
            return raw.takeIf { allowed }
        }
        if (uri.authority != "com.android.externalstorage.documents" || ':' !in docId) return null
        val volume = docId.substringBefore(':')
        if (volume.isEmpty() || '/' in volume || volume == ".." || volume == ".") return null
        val relative = docId.substringAfter(':', "").trim('/')
        if (relative.split('/').any { it == ".." }) return null
        val primary = Environment.getExternalStorageDirectory().absolutePath
        val root = when {
            volume.equals("primary", ignoreCase = true) -> primary
            volume.equals("home", ignoreCase = true) -> "$primary/Documents"
            else -> "/storage/$volume"
        }
        val candidate = if (relative.isEmpty()) root else "$root/$relative"
        val canonical = runCatching { File(candidate).canonicalPath }.getOrNull() ?: return null
        val rootCanonical = runCatching { File(root).canonicalPath }.getOrNull() ?: return null
        return canonical.takeIf { it == rootCanonical || it.startsWith(rootCanonical + File.separator) }
    }

    private companion object {
        const val TAG = "kopuz-ui"
        const val PREFS = "kopuz"
        const val ASKED_BATTERY = "asked_battery_exemption"
        const val SHORTCUT = "shortcut"
        const val SHARED = "shared:"
        const val ONBOARDED = "onboarded"
        const val RUST_FOLDER = "rust_folder_pending"
    }
}
