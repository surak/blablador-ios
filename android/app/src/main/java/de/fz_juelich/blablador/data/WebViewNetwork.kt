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
    private var state: Boolean? = null
    /** For tests: what is set now. */
    internal val current: Boolean? get() = state
    /** A change is under way; the next one waits for it. */
    private var changing = false
    /** Callers waiting for the setting the runs need now. */
    private val waiting = mutableListOf<() -> Unit>()
    private var pythonRuns = 0

    /** For the test that shows what a page does without the limit. */
    internal fun lift(then: () -> Unit) {
        ProxyController.getInstance().clearProxyOverride({ main.post(it) }) { state = null; pythonRuns = 0; then() }
    }

    fun canLimit() = WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)

    /** Whether a page the model wrote can be kept offline here; Python and previews need it. */
    fun canLock() = canLimit() && WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)

    /** Runs [then] on the main thread once the limit holds; at once where the web view can't be limited. Main thread only. */
    fun limit(then: () -> Unit) {
        waiting += then
        settle()
    }

    /** Lets Python's hosts through until [pythonDone]; [then] runs once that holds. Main thread only. */
    fun forPython(then: () -> Unit) {
        pythonRuns++
        limit(then)
    }

    /** A Python run is over: with none left, no host gets through. Main thread only. */
    fun pythonDone() {
        if (pythonRuns > 0) pythonRuns--
        settle()
    }

    /**
     * Brings the setting to what the runs need now, one change at a time, and only then lets the waiting callers go: a
     * change asked for while another is under way can't be overtaken by the older one finishing.
     */
    private fun settle() {
        if (changing) return
        val python = pythonRuns > 0
        if (canLimit() && state != python) {
            changing = true
            val config = ProxyConfig.Builder().addProxyRule("127.0.0.1:9").removeImplicitRules()
            if (python) hosts.forEach { config.addBypassRule(it) }
            ProxyController.getInstance().setProxyOverride(config.build(), { main.post(it) }) {
                state = python
                changing = false
                settle()
            }
            return
        }
        val ready = waiting.toList()
        waiting.clear()
        ready.forEach { it() }
    }
}
