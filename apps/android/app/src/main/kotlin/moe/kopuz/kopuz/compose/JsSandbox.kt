package moe.kopuz.kopuz.compose

import android.content.Context
import android.util.Log
import androidx.javascriptengine.IsolateStartupParameters
import androidx.javascriptengine.JavaScriptIsolate
import androidx.javascriptengine.JavaScriptSandbox
import java.util.concurrent.TimeUnit

/**
 * The JavaScript engine the core's YouTube signature solver runs in: one long-lived isolate in the
 * system WebView's sandboxed V8, so globals the solver installs survive between tracks.
 */
object JsSandbox {
    @Volatile
    var context: Context? = null

    /** The solver library, loaded into each new isolate after the prelude; the core hands it over at startup. */
    private var bootstrap: String? = null

    @JvmStatic
    @Synchronized
    fun setBootstrap(script: String) {
        bootstrap = script
    }

    private var sandbox: JavaScriptSandbox? = null
    private var isolate: JavaScriptIsolate? = null

    /** Runs [program] and answers what it printed, one line per call to `print`; null when it failed. */
    @JvmStatic
    @Synchronized
    fun run(program: String): String? = try {
        val wrapped = "globalThis.__kopuzOut=[];\n$program\n;globalThis.__kopuzOut.join('\\n')"
        (isolate ?: open()).evaluateJavaScriptAsync(wrapped).get(TIMEOUT_SECONDS, TimeUnit.SECONDS)
    } catch (error: Exception) {
        Log.w(TAG, "solver failed", error)
        if (error is InterruptedException) Thread.currentThread().interrupt()
        isolate?.close()
        isolate = null
        null
    }

    private fun open(): JavaScriptIsolate {
        check(JavaScriptSandbox.isSupported()) { "this WebView has no JavaScript sandbox" }
        val app = checkNotNull(context) { "no context yet" }
        val box = sandbox ?: JavaScriptSandbox.createConnectedInstanceAsync(app).get(TIMEOUT_SECONDS, TimeUnit.SECONDS).also { sandbox = it }
        val created = try {
            val parameters = IsolateStartupParameters()
            if (box.isFeatureSupported(JavaScriptSandbox.JS_FEATURE_ISOLATE_MAX_HEAP_SIZE)) parameters.maxHeapSizeBytes = HEAP_BYTES
            val isolate = box.createIsolate(parameters)
            try {
                isolate.evaluateJavaScriptAsync(PRELUDE).get(TIMEOUT_SECONDS, TimeUnit.SECONDS)
                bootstrap?.let { isolate.evaluateJavaScriptAsync("$it\n;true").get(TIMEOUT_SECONDS, TimeUnit.SECONDS) }
            } catch (error: Exception) {
                isolate.close()
                throw error
            }
            isolate
        } catch (error: Exception) {
            // A dead sandbox would otherwise fail every later isolate; start over on the next call.
            if (sandbox === box) {
                runCatching { box.close() }
                sandbox = null
            }
            throw error
        }
        return created.also { isolate = it }
    }

    /** The browser globals YouTube's player script reads, which a bare isolate lacks; the desktop engine's prelude. */
    private val PRELUDE = """
        globalThis.__kopuzOut = [];
        globalThis.print = function(s) { globalThis.__kopuzOut.push(String(s)); };
        globalThis.console = {
          log: globalThis.print, info: globalThis.print,
          warn: globalThis.print, error: globalThis.print, debug: function() {}
        };
        if (typeof globalThis.URL !== 'function') {
          globalThis.URL = function(u) {
            u = String(u);
            this.href = u;
            var m = u.match(/^([a-z][a-z0-9+.-]*):\/\/([^\/?#]*)/i);
            this.protocol = (m ? m[1] : 'https') + ':';
            this.host = m ? m[2] : '';
            this.hostname = this.host.split(':')[0];
            this.origin = m ? (this.protocol + '//' + this.host) : 'null';
            var rest = u.replace(/^[a-z][a-z0-9+.-]*:\/\/[^\/?#]*/i, '');
            this.pathname = (rest.match(/^[^?#]*/) || [''])[0] || '/';
            this.search = (rest.match(/\?[^#]*/) || [''])[0];
            this.hash = (rest.match(/#.*/) || [''])[0];
          };
        }
        globalThis.location = new globalThis.URL('https://www.youtube.com/watch?v=yt-dlp-wins');
        true
    """.trimIndent()

    private const val TAG = "kopuz-js"
    private const val TIMEOUT_SECONDS = 60L
    private const val HEAP_BYTES = 512L * 1024 * 1024
}
