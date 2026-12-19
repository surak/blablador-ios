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
}
