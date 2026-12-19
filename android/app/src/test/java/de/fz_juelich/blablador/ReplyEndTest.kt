package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.ReplyEnd
import org.junit.Assert.assertEquals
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
}
