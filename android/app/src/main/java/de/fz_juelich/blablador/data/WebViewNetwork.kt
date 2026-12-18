package de.fz_juelich.blablador.data

import android.os.Handler
import android.os.Looper
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.WebViewFeature

/**
 * Sends every connection of the app's web views to a proxy that isn't there: a page can ask for an early connection to
 * any host, and neither its policy nor the web view's own network block stops that. While Python runs, the hosts it loads
 * from are let through; the setting is for the whole app, so a preview open at that moment could reach those three hosts
 * too, without sending anything (its policy and request block still hold). The app's own requests don't use a web view.
 */
object WebViewNetwork {
    /** Pyodide and its packages, and PyPI for the others. */
    private val hosts = listOf("cdn.jsdelivr.net", "pypi.org", "files.pythonhosted.org")
    /** A connection that isn't a page load (WebRTC) passes every other lock, so pages don't get it. Set in each frame before its scripts. */
    const val NO_PEERS = "for (const n of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport']) { try { Object.defineProperty(window, n, { value: undefined, configurable: false, writable: false }); } catch (e) {} }"

    private val main = Handler(Looper.getMainLooper())
    /** What is set: null for nothing, false for no host, true for Python's hosts. */
    private var set: Boolean? = null
    private var pythonRuns = 0

    /** For the test that shows what a page does without the limit. */
    internal fun lift(then: () -> Unit) {
        ProxyController.getInstance().clearProxyOverride({ main.post(it) }) { set = null; then() }
    }

    fun canLimit() = WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)

    /** Whether a page the model wrote can be kept offline here; Python and previews need it. */
    fun canLock() = canLimit() && WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)

    /** Runs [then] on the main thread once the limit holds; at once where the web view can't be limited. Main thread only. */
    fun limit(then: () -> Unit) = apply(pythonRuns > 0, then)

    /** Lets Python's hosts through until [pythonDone]; [then] runs once that holds. Main thread only. */
    fun forPython(then: () -> Unit) {
        pythonRuns++
        apply(true, then)
    }

    /** A Python run is over: with none left, no host gets through. Main thread only. */
    fun pythonDone() {
        if (pythonRuns > 0 && --pythonRuns == 0) apply(false) {}
    }

    private fun apply(python: Boolean, then: () -> Unit) {
        if (!canLimit() || set == python) return then()
        val config = ProxyConfig.Builder().addProxyRule("127.0.0.1:9").removeImplicitRules()
        if (python) hosts.forEach { config.addBypassRule(it) }
        ProxyController.getInstance().setProxyOverride(config.build(), { main.post(it) }) { set = python; then() }
    }
}
