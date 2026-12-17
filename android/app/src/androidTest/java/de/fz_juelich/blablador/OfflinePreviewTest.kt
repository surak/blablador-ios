package de.fz_juelich.blablador

import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.ext.junit.runners.AndroidJUnit4
import de.fz_juelich.blablador.ui.WebBlock
import de.fz_juelich.blablador.ui.WebBlockKind
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/** Previews hold what the model wrote, so they must not reach the network, whatever it wrote. Runs on a device. */
@RunWith(AndroidJUnit4::class)
class OfflinePreviewTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()

    private val hits = AtomicInteger()
    private val server = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1")).also { socket ->
        thread(isDaemon = true) { runCatching { while (true) { socket.accept().close(); hits.incrementAndGet() } } }
    }
    private val base = "https://127.0.0.1:${server.localPort}"

    @After fun close() = server.close()

    private val attack get() = """
        <html><head><link rel="preconnect" href="$base/pre"><link rel="stylesheet" href="$base/css"></head><body>
        <img src="$base/img"><iframe src="$base/frame"></iframe><video src="$base/video"></video><object data="$base/object"></object>
        <form id="f" method="post" action="$base/form"></form>
        <script src="$base/script"></script><script>
        window.ran = true;
        try { fetch('$base/fetch', { mode: 'no-cors' }).catch(() => {}); } catch (e) {}
        try { navigator.sendBeacon('$base/beacon', 'x'); } catch (e) {}
        try { new WebSocket('$base/ws'.replace('http', 'ws')); } catch (e) {}
        try { new EventSource('$base/events'); } catch (e) {}
        try { window.open('$base/open'); } catch (e) {}
        try { document.getElementById('f').submit(); } catch (e) {}
        const late = document.createElement('link'); late.rel = 'preconnect'; late.href = '$base/late'; document.head.append(late);
        window.leaks = [];
        addEventListener('message', e => leaks.push(e.data));
        const probe = what => "try { parent.postMessage('" + what + " ' + typeof RTCPeerConnection, '*') } catch (e) {}";
        const frame = set => { const f = document.createElement('iframe'); set(f); document.body.append(f); return f; };
        leaks.push('own ' + typeof RTCPeerConnection);
        const inner = frame(() => {});
        try { leaks.push('blank ' + typeof inner.contentWindow.RTCPeerConnection); } catch (e) { leaks.push('blank refused'); }
        frame(f => { f.srcdoc = '<script>' + probe('srcdoc') + '</' + 'script>'; });
        frame(f => { f.src = 'javascript:' + probe('javascript'); });
        frame(f => { f.src = 'data:text/html,<script>' + probe('data') + '</' + 'script>'; });
        setTimeout(() => { location.href = '$base/location'; }, 200);
        </script></body></html>
    """

    private fun find(view: View): WebView? = view as? WebView
        ?: (view as? ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { find(group.getChildAt(it)) } }

    private fun evaluate(script: String): String {
        val done = CountDownLatch(1)
        var result = ""
        rule.runOnUiThread {
            val view = find(rule.activity.window.decorView)
            if (view == null) done.countDown() else view.evaluateJavascript(script) { result = it; done.countDown() }
        }
        done.await(5, TimeUnit.SECONDS)
        return result
    }

    private fun waitFor(script: String) {
        val end = System.currentTimeMillis() + 30_000
        while (System.currentTimeMillis() < end) { if (evaluate(script) == "true") return; Thread.sleep(100) }
        throw AssertionError("never became true: $script")
    }

    @Test fun anOpenPageDoesConnect() {
        val lifted = CountDownLatch(1)
        rule.runOnUiThread { de.fz_juelich.blablador.data.WebViewNetwork.lift { lifted.countDown() } }
        assertTrue(lifted.await(10, TimeUnit.SECONDS))
        rule.setContent { AndroidView(factory = { WebView(it).apply { settings.javaScriptEnabled = true; loadDataWithBaseURL(null, attack, "text/html", "utf-8", null) } }) }
        val end = System.currentTimeMillis() + 10_000
        while (hits.get() == 0 && System.currentTimeMillis() < end) Thread.sleep(100)
        assertTrue(hits.get() > 0)
    }

    @Test fun aDocumentReachesNothing() {
        rule.setContent { WebBlock(WebBlockKind.Document, attack) }
        waitFor("window.ran === true")
        Thread.sleep(3_000)
        assertEquals(0, hits.get())
        assertEquals("\"https://document.invalid/\"", evaluate("location.href"))
        val leaks = evaluate("window.leaks.join()")
        assertTrue(leaks, "own undefined" in leaks && "function" !in leaks)
    }

    /** What people ask previews for still works: scripts, buttons, scripts made by scripts, text holding a tag. */
    @Test fun aDocumentStillRuns() {
        rule.setContent { WebBlock(WebBlockKind.Document, "<html><body><button id=b onclick='window.pressed=1'>x</button><SCRIPT type=module>window.mod=1</SCRIPT><script>window.text=\"<script src=x>\"; const s=document.createElement('script'); s.textContent='window.made=eval(\"1+1\")'; document.body.append(s); document.getElementById('b').click();</script></body></html>") }
        waitFor("window.pressed === 1 && window.mod === 1 && window.made === 2 && window.text.startsWith('<script')")
    }

    @Test fun markdownIsCleanedAndMathsShown() {
        val text = "**Bold** <img src=\"$base/x\" onerror=\"window.bad=1\"> <script>window.bad=1</script> <a onclick=\"window.bad=1\" href=\"javascript:window.bad=1\">l</a>\n\n\$\$\\frac{a}{b}\$\$"
        rule.setContent { WebBlock(WebBlockKind.Markdown, text) }
        waitFor("document.querySelector('.katex-display .mfrac') !== null && document.querySelector('strong') !== null")
        Thread.sleep(1_000)
        assertEquals("true", evaluate("window.bad === undefined && !document.querySelector('#content script, #content [onerror], #content [onclick], #content [href^=javascript]')"))
        assertEquals(0, hits.get())
    }

    @Test fun aDiagramIsDrawn() {
        rule.setContent { WebBlock(WebBlockKind.Mermaid, "graph TD; A[Start] --> B{Ok?}; B --> C[End]") }
        waitFor("document.querySelector('.mermaid svg .node') !== null")
    }
}
