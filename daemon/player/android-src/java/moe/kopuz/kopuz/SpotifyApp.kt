package moe.kopuz.kopuz

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.media.browse.MediaBrowser
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log

/** The official Spotify app as kopuz's Spotify player on Android, where the Web Playback SDK does not run. */
object SpotifyApp {
    private const val TAG = "kopuz-spotify"
    private const val PACKAGE = "com.spotify.music"

    @Volatile
    private var browser: MediaBrowser? = null

    @JvmStatic
    fun isInstalled(context: Context): Boolean =
        context.packageManager.getLaunchIntentForPackage(PACKAGE) != null

    /** Binding Spotify's media browser starts its process, which registers it as a Connect device without taking the screen. */
    @JvmStatic
    fun wakeQuietly(context: Context): Boolean {
        val service = context.packageManager
            .queryIntentServices(Intent("android.media.browse.MediaBrowserService").setPackage(PACKAGE), 0)
            .firstOrNull()?.serviceInfo ?: return false
        val app = context.applicationContext
        Handler(Looper.getMainLooper()).post {
            try {
                browser?.disconnect()
                val next = MediaBrowser(
                    app,
                    ComponentName(service.packageName, service.name),
                    object : MediaBrowser.ConnectionCallback() {
                        override fun onConnectionFailed() {
                            Log.i(TAG, "spotify media browser refused the bind; its process is up anyway")
                        }
                    },
                    null,
                )
                browser = next
                next.connect()
            } catch (error: Throwable) {
                Log.w(TAG, "spotify media browser bind failed", error)
            }
        }
        return true
    }

    /** Last resort when the quiet wake does not register a device: Spotify opens on the track itself. */
    @JvmStatic
    fun open(context: Context, uri: String): Boolean {
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(uri))
            .setPackage(PACKAGE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(intent)
            true
        } catch (error: Throwable) {
            Log.w(TAG, "spotify would not open $uri", error)
            false
        }
    }
}
