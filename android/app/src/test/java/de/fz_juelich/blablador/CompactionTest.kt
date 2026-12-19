package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.Compaction
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CompactionTest {
    private fun tool(content: String) = buildJsonObject { put("role", "tool"); put("tool_call_id", "c"); put("content", content) }

    @Test fun onlyOlderLongToolResultsAreShortened() {
        val long = "x".repeat(10_000)
        val messages = listOf(buildJsonObject { put("role", "user"); put("content", long) }) +
            List(Compaction.KEEP_TOOL_RESULTS + 2) { tool(long) } + tool("short")
        val pruned = Compaction.pruned(messages)
        val contents = pruned.map { it["content"]!!.jsonPrimitive.content }
        assertEquals(long, contents[0]) // the user's own text is never shortened
        assertTrue(contents[1].endsWith(Compaction.PRUNED_NOTE))
        assertTrue(contents[2].endsWith(Compaction.PRUNED_NOTE))
        assertTrue(contents[1].length < 2_000)
        // The last KEEP_TOOL_RESULTS tool results stay whole.
        assertEquals(List(Compaction.KEEP_TOOL_RESULTS - 1) { long } + "short", contents.takeLast(Compaction.KEEP_TOOL_RESULTS))
    }

    @Test fun summaryAsksForStructure() {
        listOf("Goal:", "Requirements:", "Decisions:", "Work state:", "Next:", "Files and links:").forEach {
            assertTrue(it, it in Compaction.SUMMARY_PROMPT)
        }
    }
}
