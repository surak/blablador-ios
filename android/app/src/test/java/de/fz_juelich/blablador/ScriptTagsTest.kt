package de.fz_juelich.blablador

import de.fz_juelich.blablador.ui.markScripts
import org.junit.Assert.assertEquals
import org.junit.Test

class ScriptTagsTest {
    @Test
    fun onlyRealScriptTagsAreMarked() {
        val page = """<!-- <script>no</script> --><p title="<script>">a</p><SCRIPT src=a.js></SCRIPT><script>var t = "<script src=x>";</script><textarea><script></textarea><script/>"""
        assertEquals(
            """<!-- <script>no</script> --><p title="<script>">a</p><SCRIPT nonce="N" src=a.js></SCRIPT><script nonce="N">var t = "<script src=x>";</script><textarea><script></textarea><script nonce="N"/>""",
            markScripts(page, "N"),
        )
    }

    @Test
    fun onlyARealEndTagEndsAScript() {
        assertEquals("""<script nonce="N">var s = "</scriptx><script>y</scriptx>";</script>""",
            markScripts("""<script>var s = "</scriptx><script>y</scriptx>";</script>""", "N"))
    }

    @Test
    fun anUnfinishedPageIsKeptAsItIs() {
        assertEquals("""<script nonce="N">a""", markScripts("<script>a", "N"))
        assertEquals("a < b <!-- open", markScripts("a < b <!-- open", "N"))
    }
}
