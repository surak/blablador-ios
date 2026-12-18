package de.fz_juelich.blablador.data

import android.os.Handler
import android.os.Looper
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.WebViewFeature

/**
 * Sends every connection of the app's web views to a proxy that isn't there, with no exception: a page can ask for an
 * early connection to any host, and neither its policy nor the web view's own network block stops that. Python's page
 * gets Pyodide and PyPI through the app instead (PythonRunner fetches what it may load), so no web view connects anywhere.
 */
object WebViewNetwork {
    /** A connection that isn't a page load (WebRTC) passes every other lock, so pages don't get it. Set in each frame before its scripts. */
    const val NO_PEERS = "for (const n of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport']) { try { Object.defineProperty(window, n, { value: undefined, configurable: false, writable: false }); } catch (e) {} }"

    private val main = Handler(Looper.getMainLooper())
    private var limited = false
    private var changing = false
    private val waiting = mutableListOf<() -> Unit>()

    /** For the test that shows what a page does without the limit. */
    internal fun lift(then: () -> Unit) {
        ProxyController.getInstance().clearProxyOverride({ main.post(it) }) { limited = false; then() }
    }

    fun canLimit() = WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)

    /** Whether a page the model wrote can be kept offline here; Python and previews need it. */
    fun canLock() = canLimit() && WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)

    /** Runs [then] on the main thread once the limit holds; at once where the web view can't be limited. Main thread only. */
    fun limit(then: () -> Unit) {
        if (limited || !canLimit()) return then()
        waiting += then
        if (changing) return
        changing = true
        val config = ProxyConfig.Builder().addProxyRule("127.0.0.1:9").removeImplicitRules().build()
        ProxyController.getInstance().setProxyOverride(config, { main.post(it) }) {
            limited = true
            changing = false
            val ready = waiting.toList()
            waiting.clear()
            ready.forEach { it() }
        }
    }
}
