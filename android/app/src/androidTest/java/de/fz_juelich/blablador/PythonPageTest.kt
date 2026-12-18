package de.fz_juelich.blablador

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import de.fz_juelich.blablador.data.PythonRunner
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Downloads Pyodide, so it only runs when asked: -Pandroid.testInstrumentationRunnerArguments.live=1 */
@RunWith(AndroidJUnit4::class)
class PythonPageTest {
    @Test fun pythonLoadsItsPackagesAndNothingElse() = runBlocking {
        assumeTrue(InstrumentationRegistry.getArguments().getString("live") == "1")
        val python = PythonRunner(InstrumentationRegistry.getInstrumentation().targetContext)
        val office = python.run("from pptx import Presentation\nfrom docx import Document\nimport openpyxl\np = Presentation(); p.save('a.pptx')\nd = Document(); d.save('a.docx')\nw = openpyxl.Workbook(); w.save('a.xlsx')\n6*7")
        assertNull(office.error)
        assertEquals("42", office.value)
        assertEquals(setOf("a.pptx", "a.docx", "a.xlsx"), office.files.map { it.first }.toSet())
        val pip = python.run("import micropip\nawait micropip.install('cowsay')\nimport cowsay\ncowsay.__name__")
        assertNull(pip.error)
        val out = python.run("""
            from js import fetch
            import js
            said = []
            for url in ['https://example.org/?q=secret', 'https://cdn.jsdelivr.net/npm/marked@12.0.2/package.json']:
                try:
                    await fetch(url)
                    said.append('reached')
                except BaseException as e:
                    said.append('refused')
            js.eval("location.href = 'https://example.org/?q=secret'")
            ' '.join(said) + ' ' + str(js.eval("typeof RTCPeerConnection"))
        """.trimIndent())
        assertEquals("refused refused undefined", out.value)
        assertTrue(python.run("1").value == "1")
        // A script from elsewhere on the CDN, with or without the page's own nonce, doesn't load.
        val script = python.run("""
            import asyncio
            from js import document, window
            for src, nonce in [('https://cdn.jsdelivr.net/npm/marked@4.3.0/marked.min.js', None),
                               ('https://cdn.jsdelivr.net/npm/dompurify@3.0.0/dist/purify.min.js', document.querySelector('script[nonce]').nonce)]:
                s = document.createElement('script')
                if nonce: s.setAttribute('nonce', nonce)
                s.src = src
                document.head.appendChild(s)
            await asyncio.sleep(3)
            'loaded' if hasattr(window, 'marked') or hasattr(window, 'DOMPurify') else 'refused'
        """.trimIndent())
        assertEquals("refused", script.value)
    }

    /** Runs that overlap get Python's hosts until the last one ends, and the setting changes one step at a time. */
    @Test fun overlappingRunsKeepTheHostsUntilTheLastEnds() {
        assumeTrue(de.fz_juelich.blablador.data.WebViewNetwork.canLock())
        val net = de.fz_juelich.blablador.data.WebViewNetwork
        val done = java.util.concurrent.CountDownLatch(3)
        val seen = mutableListOf<Boolean?>()
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            net.forPython { seen += net.current; done.countDown() }
            net.pythonDone()
            net.forPython { seen += net.current; done.countDown() }
            net.limit { seen += net.current; done.countDown() }
        }
        assertTrue(done.await(10, java.util.concurrent.TimeUnit.SECONDS))
        assertEquals(listOf<Boolean?>(true, true, true), seen)
        val closed = java.util.concurrent.CountDownLatch(1)
        var after: Boolean? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            net.pythonDone()
            net.limit { after = net.current; closed.countDown() }
        }
        assertTrue(closed.await(10, java.util.concurrent.TimeUnit.SECONDS))
        assertEquals(false, after)
    }
}
