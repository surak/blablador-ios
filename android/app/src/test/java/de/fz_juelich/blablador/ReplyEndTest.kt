package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.ChatMessage
import de.fz_juelich.blablador.data.ChatRole
import de.fz_juelich.blablador.data.Conversation
import de.fz_juelich.blablador.data.ReplyEnd
import de.fz_juelich.blablador.data.StepState
import de.fz_juelich.blablador.data.Trace
import de.fz_juelich.blablador.data.TraceCall
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReplyEndTest {
    @Test fun cutOffForGoodSaysSo() {
        assertEquals("The reply was cut off at the model's output limit.", ReplyEnd.notice(ReplyEnd.cutOff, "Once upon a"))
        assertEquals(null, ReplyEnd.notice(ReplyEnd.complete, "The end."))
        assertEquals(null, ReplyEnd.notice(ReplyEnd.empty, ""))
    }

    @Test fun cutOffWhileThinkingIsNotNoResponse() {
        val notice = ReplyEnd.notice(ReplyEnd.cutOff, "  ")
        assertEquals("The reply was cut off at the model's output limit while the model was still thinking.", notice)
        val reply = ChatMessage(role = ChatRole.assistant, content = "", reasoning = "Let me think", notice = notice)
        assertFalse(ReplyEnd.unanswered(reply))
        assertTrue(ReplyEnd.unanswered(reply.copy(notice = null)))
        // After a restart it is not mistaken for an interrupted reply, and it still goes with the next question.
        val chat = markingInterrupted(Conversation(title = "Story", model = "m", messages = listOf(reply)))
        assertFalse(chat.messages.single().isError)
        assertEquals(notice, chat.messages.single().notice)
    }

    @Test fun finalRoundWithoutAnAnswerIsAskedOnceMore() {
        assertTrue(ReplyEnd.retriesFinal(isFinalRound = true, answer = " ", retried = false))
        assertFalse(ReplyEnd.retriesFinal(isFinalRound = true, answer = " ", retried = true))
        assertFalse(ReplyEnd.retriesFinal(isFinalRound = true, answer = "Found it.", retried = false))
        assertFalse(ReplyEnd.retriesFinal(isFinalRound = false, answer = "", retried = false))
    }

    @Test fun outOfToolRoundsIsANoticeNotNoResponseAndContinueGetsTheResults() {
        val notice = ReplyEnd.stoppedNotice(8)
        assertEquals("Stopped after 8 rounds of tools without writing an answer. Say \"continue\" to go on.", notice)
        val calls = listOf(TraceCall(tool = "search_chats", arguments = """{"query":"zebra"}""", result = "No chats about zebras.", state = StepState.done))
        val reply = ChatMessage(role = ChatRole.assistant, content = "", notice = notice, trace = Trace(model = "m", calls = calls))
        assertFalse(ReplyEnd.unanswered(reply))
        val carried = ReplyEnd.carried(reply)
        assertTrue(carried, carried.contains("search_chats") && carried.contains("zebra") && carried.contains("No chats about zebras."))
        // Other replies go back as they are.
        assertEquals("Hi.", ReplyEnd.carried(reply.copy(content = "Hi.", notice = null)))
        assertEquals("Part", ReplyEnd.carried(reply.copy(content = "Part", notice = ReplyEnd.CUT_OFF_NOTICE)))
    }

    @Test fun noticeIsSaved() {
        val reply = ChatMessage(role = ChatRole.assistant, content = "Once upon a", notice = ReplyEnd.CUT_OFF_NOTICE)
        val json = kotlinx.serialization.json.Json { ignoreUnknownKeys = true }
        val saved = json.decodeFromString(ChatMessage.serializer(), json.encodeToString(ChatMessage.serializer(), reply))
        assertEquals(ReplyEnd.CUT_OFF_NOTICE, saved.notice)
        assertFalse(saved.isError)
    }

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
