package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.ReplyEnd
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReplyEndTest {
    @Test fun lengthIsCutOffEvenWithCalls() {
        assertEquals(ReplyEnd.cutOff, ReplyEnd.of("length", "Here is the first half", hasCalls = false))
        assertEquals(ReplyEnd.cutOff, ReplyEnd.of("length", "", hasCalls = true))
    }

    @Test fun emptyOnlyWithoutCalls() {
        assertEquals(ReplyEnd.empty, ReplyEnd.of("stop", "  \n", hasCalls = false))
        assertEquals(ReplyEnd.empty, ReplyEnd.of(null, "", hasCalls = false))
        assertEquals(ReplyEnd.complete, ReplyEnd.of("tool_calls", "", hasCalls = true))
        assertEquals(ReplyEnd.complete, ReplyEnd.of("stop", "Done.", hasCalls = false))
    }

    @Test fun finishReasonIsReadFromChunks() {
        assertEquals("length", BlabladorApi.finishReason("""{"choices":[{"delta":{},"finish_reason":"length"}]}"""))
        assertEquals(null, BlabladorApi.finishReason("""{"choices":[{"delta":{"content":"a"},"finish_reason":null}]}"""))
    }

    @Test fun cutOffCallsNeverRun() {
        // Also once the continuations are used up, and in a self-check round.
        assertEquals(emptyList<String>(), ReplyEnd.runnable(ReplyEnd.cutOff, listOf("half-written call")))
        assertEquals(listOf("call"), ReplyEnd.runnable(ReplyEnd.complete, listOf("call")))
    }

    @Test fun cutOffVerdictKeepsTheCheckedAnswer() {
        assertFalse(ReplyEnd.verdictReplaces(ReplyEnd.cutOff, passed = false))
        assertFalse(ReplyEnd.verdictReplaces(ReplyEnd.empty, passed = false))
        assertTrue(ReplyEnd.verdictReplaces(ReplyEnd.complete, passed = false))
        assertFalse(ReplyEnd.verdictReplaces(ReplyEnd.complete, passed = true))
    }

    @Test fun unfinishedPictureIsNotKept() {
        assertEquals("Here it is:", ReplyEnd.kept("Here it is: ![](data:image/png;base64,iVBORw0KGgo"))
        assertEquals("Plain text", ReplyEnd.kept("Plain text "))
    }
}
