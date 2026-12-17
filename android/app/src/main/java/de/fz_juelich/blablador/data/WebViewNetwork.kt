package de.fz_juelich.blablador.data

import android.os.Handler
import android.os.Looper
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.WebViewFeature

/**
 * Limits every web view of the app to the hosts Python loads from. A page can ask for an early connection to any host,
 * and neither its policy nor the web view's own network block stops that, so all other hosts go to a proxy that isn't there.
 * The app's own requests don't use a web view.
 */
object WebViewNetwork {
    /** Pyodide and its packages, and PyPI for the others. */
    private val hosts = listOf("cdn.jsdelivr.net", "pypi.org", "files.pythonhosted.org")
    /** A connection that isn't a page load (WebRTC) passes every other lock, so pages don't get it. Set in each frame before its scripts. */
    const val NO_PEERS = "for (const n of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport']) { try { Object.defineProperty(window, n, { value: undefined, configurable: false, writable: false }); } catch (e) {} }"

    private val main = Handler(Looper.getMainLooper())
    private var limited = false

    /** For the test that shows what a page does without the limit. */
    internal fun lift(then: () -> Unit) {
        ProxyController.getInstance().clearProxyOverride({ main.post(it) }) { limited = false; then() }
    }

    fun canLimit() = WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)

    /** Runs [then] on the main thread once the limit holds; at once where the web view can't be limited. Main thread only. */
    fun limit(then: () -> Unit) {
        if (limited || !canLimit()) return then()
        val config = ProxyConfig.Builder().addProxyRule("127.0.0.1:9").removeImplicitRules()
        hosts.forEach { config.addBypassRule(it) }
        ProxyController.getInstance().setProxyOverride(config.build(), { main.post(it) }) { limited = true; then() }
    }
}
