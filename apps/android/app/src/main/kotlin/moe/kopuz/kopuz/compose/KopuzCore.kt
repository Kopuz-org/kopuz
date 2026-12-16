package moe.kopuz.kopuz.compose

import android.content.Context
import android.util.Log
import moe.kopuz.kopuz.MediaReceiver
import moe.kopuz.kopuz.MediaSessionHelper

/** The daemon core in this process: [start] boots it once and answers the socket it serves on. */
object KopuzCore {
    init {
        System.loadLibrary("kopuz_compose")
    }

    @Volatile
    private var socket: String? = null

    /** Load the library without starting the core, so `MediaReceiver` actions can arrive first. */
    fun load() = Unit

    /** Blocks until the library is open, so call it off the main thread. */
    @Synchronized
    fun start(context: Context): String {
        socket?.let { return it }
        JsSandbox.context = context.applicationContext
        BotguardWebView.context = context.applicationContext
        NowPlayingSurfaces.install(context)
        val path = nativeStart(context.applicationContext)
            ?: error("the daemon core did not start; see logcat tag kopuz-core")
        socket = path
        return path
    }

    /**
     * Runs a widget, tile or notification action even when its broadcast started a fresh process.
     * Cold starts boot the core off the main thread; [done] runs on the main thread once it lands.
     */
    fun dispatch(context: Context, action: String, done: () -> Unit) {
        val app = context.applicationContext
        try {
            load()
            if (NowPlayingSurfaces.state != null) {
                MediaReceiver.nativeOnAction(action)
                done()
                return
            }
            // Nothing plays without the core, so these have nothing to act on; delivered after the
            // boot they could instead pause what the user has started in the meantime.
            if (action == "pause" || action == "stop") {
                done()
                return
            }
            MediaSessionHelper.init(app)
            Thread {
                try {
                    start(app)
                    MediaReceiver.nativeOnAction(action)
                } catch (error: Throwable) {
                    Log.w(TAG, "action $action could not start the core", error)
                } finally {
                    done()
                }
            }.apply { isDaemon = true }.start()
        } catch (error: Throwable) {
            Log.w(TAG, "action $action failed", error)
            done()
        }
    }

    @JvmStatic
    private external fun nativeStart(context: Context): String?

    private const val TAG = "kopuz-core"
}
