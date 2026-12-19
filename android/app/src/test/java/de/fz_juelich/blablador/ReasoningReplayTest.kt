package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.ReasoningReplay
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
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

    private val history = listOf(ReasoningReplay.assistant("", "plan", JsonArray(emptyList())))

    @Test fun refusalRecordedOnlyWhenRetryWorks() {
        val key = ReasoningReplay.key("https://unrelated.invalid/", "m")
        val failed = ReasoningReplay.Attempt(key)
        val plain = failed.retry(400, history)!!
        assertFalse(ReasoningReplay.carries(plain))
        // The retry failed too: the 400 was about something else, and reasoning stays on.
        assertNull(failed.retry(400, plain))
        assertFalse(key in ReasoningReplay.rejected)

        val worked = ReasoningReplay.Attempt(key)
        worked.retry(422, history)!!
        worked.succeeded()
        try {
            assertTrue(key in ReasoningReplay.rejected)
        } finally {
            ReasoningReplay.rejected -= key
        }
    }

    @Test fun refusalIsPerModel() {
        val endpoint = "https://shared.invalid/"
        ReasoningReplay.rejected += ReasoningReplay.key(endpoint, "strict")
        try {
            assertTrue(ReasoningReplay.carries(listOf(ReasoningReplay.assistant("Hi", "thinking", endpoint = ReasoningReplay.key(endpoint, "thinker")))))
            assertFalse(ReasoningReplay.carries(listOf(ReasoningReplay.assistant("Hi", "thinking", endpoint = ReasoningReplay.key(endpoint, "strict")))))
        } finally {
            ReasoningReplay.rejected -= ReasoningReplay.key(endpoint, "strict")
        }
    }

    @Test fun onlyRefusalsAreRetried() {
        assertNull(ReasoningReplay.Attempt("other").retry(500, history))
        assertNull(ReasoningReplay.Attempt("other").retry(400, ReasoningReplay.stripped(history)))
    }
}
