package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.AgentPrompt
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AgentPromptTest {
    @Test fun baseComesFirstThenTheUsersPrompt() {
        assertEquals(AgentPrompt.BASE, AgentPrompt.system(""))
        assertEquals(AgentPrompt.BASE + "\n\nAnswer in German.", AgentPrompt.system(" Answer in German. "))
    }

    @Test fun asksToVerifyAndNotToPromise() {
        assertTrue("Check results" in AgentPrompt.BASE)
        assertTrue("Never end with a promise" in AgentPrompt.BASE)
    }

    @Test fun guidancePerFamily() {
        assertEquals(null, AgentPrompt.guidance("some-unknown-model"))
        assertEquals(AgentPrompt.TOOL_USE, AgentPrompt.guidance("deepseek-v4.1-flash-at-hzdr"))
        assertTrue(AgentPrompt.guidance("Qwen3-32B")!!.endsWith("never as text in your reply."))
        assertTrue(AgentPrompt.guidance("alias-gpt-oss-120b")!!.startsWith(AgentPrompt.TOOL_USE))
        assertEquals(AgentPrompt.BASE + "\n\n" + AgentPrompt.TOOL_USE + "\n\nBe brief.", AgentPrompt.system("Be brief.", "GLM-4.6"))
    }
}
