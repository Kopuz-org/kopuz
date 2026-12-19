package moe.kopuz.kopuz.compose

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/**
 * A hidden WebView the core runs YouTube's BotGuard in, to mint the playback tokens free and
 * signed-out YouTube Music streams need. BotGuard checks it is in a real browser, which the
 * [JsSandbox] isolate is not. The core drives it from its own thread; the view lives on the main one.
 */
object BotguardWebView {
    @Volatile
    var context: Context? = null

    private val main = Handler(Looper.getMainLooper())
    private val pending = ConcurrentHashMap<Int, CompletableFuture<String>>()
    private val ids = AtomicInteger()
    // The calls handed to the current page. A reset fails these only: a call queued after it belongs to the next page.
    private val sent = ConcurrentHashMap.newKeySet<Int>()

    // Main thread only.
    private var view: WebView? = null
    private var loaded = false
    private val queued = ArrayDeque<String>()

    /** The WebView's user agent, which the token requests have to match. */
    @JvmStatic
    fun userAgent(): String = WebSettings.getDefaultUserAgent(checkNotNull(context) { "no context yet" })

    /**
     * Runs [body] as an async function on the page and answers `+` and what it returned, or `-` and
     * why it failed. Blocks, so never call it on the main thread.
     */
    @JvmStatic
    fun run(body: String): String {
        val id = ids.incrementAndGet()
        val answer = CompletableFuture<String>()
        pending[id] = answer
        val script = "(async () => { $body })().then(" +
            "v => $BRIDGE.done($id, String(v)), " +
            "e => $BRIDGE.fail($id, String((e && e.stack) || e)))"
        main.post {
            try {
                sent.add(id)
                evaluate(script)
            } catch (error: Throwable) {
                // No WebView, or one mid-update: fail this call rather than the main thread.
                Log.w(TAG, "BotGuard WebView unavailable", error)
                answer.completeExceptionally(error)
            }
        }
        return try {
            "+" + answer.get(TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (error: Exception) {
            "-" + ((error.cause ?: error).message ?: error.toString())
        } finally {
            pending.remove(id)
            sent.remove(id)
        }
    }

    /** Throws the page away; the next [run] loads a fresh one. */
    @JvmStatic
    fun reset() {
        main.post { discard() }
    }

    // Main thread only.
    private fun discard() {
        view?.destroy()
        view = null
        loaded = false
        queued.clear()
        failSent(IllegalStateException("the BotGuard WebView was reset"))
    }

    // Main thread only.
    private fun failSent(error: Exception) {
        sent.toList().forEach { id -> pending[id]?.completeExceptionally(error) }
        sent.clear()
    }

    private fun evaluate(script: String) {
        val current = view ?: open()
        if (loaded) current.evaluateJavascript(script, null) else queued.addLast(script)
    }

    @SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
    private fun open(): WebView {
        val created = WebView(checkNotNull(context) { "no context yet" })
        created.settings.javaScriptEnabled = true
        created.settings.safeBrowsingEnabled = false
        created.addJavascriptInterface(Bridge, BRIDGE)
        created.webViewClient = object : WebViewClient() {
            override fun onPageFinished(page: WebView, url: String?) {
                if (page !== view || loaded) return
                loaded = true
                while (queued.isNotEmpty()) page.evaluateJavascript(queued.removeFirst(), null)
            }

            // The default ends the whole process, daemon and playback with it, when Android reclaims the renderer.
            override fun onRenderProcessGone(page: WebView, detail: RenderProcessGoneDetail): Boolean {
                Log.w(TAG, "BotGuard renderer gone; crashed: ${detail.didCrash()}")
                if (page === view) {
                    view = null
                    loaded = false
                    queued.clear()
                    failSent(IllegalStateException("the BotGuard renderer went away"))
                }
                page.destroy()
                return true
            }
        }
        view = created
        created.loadDataWithBaseURL(ORIGIN, PAGE, "text/html", "utf-8", null)
        return created
    }

    private object Bridge {
        @JavascriptInterface
        fun done(id: Int, value: String) {
            pending[id]?.complete(value)
        }

        @JavascriptInterface
        fun fail(id: Int, error: String) {
            Log.w(TAG, "BotGuard script failed: $error")
            pending[id]?.completeExceptionally(IllegalStateException(error))
        }
    }

    private const val BRIDGE = "KopuzBotguard"
    private const val ORIGIN = "https://www.youtube.com/"
    private const val PAGE = "<!DOCTYPE html><html lang=\"en\"><head><title></title></head><body></body></html>"
    private const val TAG = "kopuz-botguard"
    // Under the core's 20 s wait for a token, so a wedged page is given up before the caller gives up on it.
    private const val TIMEOUT_SECONDS = 15L
}
