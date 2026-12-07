package moe.kopuz.kopuz.compose

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.PowerManager
import android.provider.DocumentsContract
import android.provider.Settings
import android.util.Log
import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.luminance
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
    private var resumed = false
    private var batteryExemptionPending = false

    private val mediaPermission =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
            val granted = grants[Manifest.permission.READ_MEDIA_AUDIO] == true
            MediaReceiver.nativeOnAction(if (granted) "media-granted" else "media-denied")
            if (granted) viewModel.rescan()
        }

    /** Set while the UI, not the daemon, is waiting on the folder picker. */
    private var pendingFolder: ((String?) -> Unit)? = null

    private val folderPicker =
        registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
            val path = uri?.let(::treeUriToPath)
            if (uri != null && path == null) Log.w(TAG, "picked folder has no filesystem path: $uri")
            val reply = pendingFolder
            pendingFolder = null
            if (reply != null) {
                reply(path)
            } else {
                MediaReceiver.nativeOnAction(if (path != null) "folder-picked:$path" else "folder-cancelled")
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        AppHost.current = this
        KopuzCore.load()
        I18n.load(this, null)
        MediaSessionHelper.init(this)
        askForPermissions()
        setContent {
            val config by viewModel.config.collectAsStateWithLifecycle()
            KopuzTheme(config) {
                val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
                LaunchedEffect(dark) {
                    val bars = if (dark) {
                        SystemBarStyle.dark(Color.TRANSPARENT)
                    } else {
                        SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
                    }
                    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
                }
                val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
                KopuzApp(
                    viewModel = viewModel,
                    onboarded = prefs.getBoolean(ONBOARDED, false),
                    onOnboarded = { prefs.edit().putBoolean(ONBOARDED, true).apply() },
                    pickFolder = { reply ->
                        pendingFolder = reply
                        folderPicker.launch(null)
                    },
                )
            }
        }
    }

    override fun onResume() {
        super.onResume()
        resumed = true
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

    private fun askForPermissions() {
        val wanted = listOf(Manifest.permission.READ_MEDIA_AUDIO, Manifest.permission.POST_NOTIFICATIONS)
            .filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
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
        runOnUiThread { folderPicker.launch(null) }
        return true
    }

    /** A document tree's storage path, for trees on the device's own storage. */
    private fun treeUriToPath(uri: Uri): String? {
        val docId = runCatching { DocumentsContract.getTreeDocumentId(uri) }.getOrNull() ?: return null
        if (docId.startsWith("raw:")) return docId.removePrefix("raw:")
        if (uri.authority != "com.android.externalstorage.documents") return null
        val volume = docId.substringBefore(':')
        val relative = docId.substringAfter(':', "").trim('/')
        val primary = Environment.getExternalStorageDirectory().absolutePath
        val root = when {
            volume.equals("primary", ignoreCase = true) -> primary
            volume.equals("home", ignoreCase = true) -> "$primary/Documents"
            else -> "/storage/$volume"
        }
        return if (relative.isEmpty()) root else "$root/$relative"
    }

    private companion object {
        const val TAG = "kopuz-ui"
        const val PREFS = "kopuz"
        const val ASKED_BATTERY = "asked_battery_exemption"
        const val ONBOARDED = "onboarded"
    }
}
