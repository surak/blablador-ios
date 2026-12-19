package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.ReasoningReplay
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReasoningReplayTest {
    @Test fun reasoningGoesBackWithToolCalls() {
        val message = ReasoningReplay.assistant("", "I should read the page first.", JsonArray(emptyList()), "https://test.invalid/")
        assertEquals("I should read the page first.", message["reasoning_content"]!!.jsonPrimitive.content)
        assertEquals("I should read the page first.", message["reasoning"]!!.jsonPrimitive.content)
        assertEquals(JsonNull, message["content"])
        assertTrue(ReasoningReplay.carries(listOf(message)))
    }

    @Test fun noFieldWithoutReasoning() {
        val message = ReasoningReplay.assistant("Done.", "")
        assertFalse(ReasoningReplay.carries(listOf(message)))
        assertEquals("Done.", message["content"]!!.jsonPrimitive.content)
    }

    @Test fun refusingServerGetsNone() {
        val endpoint = "https://refuses.invalid/"
        val sent = ReasoningReplay.assistant("Hi", "thinking", endpoint = endpoint)
        ReasoningReplay.rejected += endpoint
        try {
            assertFalse(ReasoningReplay.carries(ReasoningReplay.stripped(listOf(sent))))
            assertFalse(ReasoningReplay.carries(listOf(ReasoningReplay.assistant("Hi", "thinking", endpoint = endpoint))))
        } finally {
            ReasoningReplay.rejected -= endpoint
        }
    }
}
