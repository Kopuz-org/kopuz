package moe.kopuz.kopuz.compose

import android.content.Context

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

    @JvmStatic
    private external fun nativeStart(context: Context): String?
}
