package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.ToolOutput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ToolOutputTest {
    @Test fun shortOutputIsUnchanged() = assertEquals("ok", ToolOutput.headTail("ok"))

    @Test fun longOutputKeepsFirstErrorAndResult() {
        val text = "Traceback: first error\n" + "noise\n".repeat(10_000) + "Result: 42"
        val kept = ToolOutput.headTail(text)
        assertTrue(kept.startsWith("Traceback: first error"))
        assertTrue(kept.endsWith("Result: 42"))
        assertTrue("left out" in kept)
        assertTrue(kept.length < ToolOutput.LIMIT + 100)
    }
}
