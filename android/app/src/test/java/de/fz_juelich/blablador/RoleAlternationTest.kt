package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.RoleAlternation
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Test

class RoleAlternationTest {
    private fun message(role: String, content: String) = buildJsonObject { put("role", role); put("content", content) }
    private fun roles(messages: List<JsonObject>) = messages.map { it["role"]!!.jsonPrimitive.content }

    @Test fun noteAfterToolResultGoesIntoIt() {
        val messages = mutableListOf(message("user", "Weather?"), message("assistant", ""), message("tool", "Sunny"))
        RoleAlternation.addNote(messages, "Stop using tools now.")
        assertEquals(listOf("user", "assistant", "tool"), roles(messages))
        assertEquals("Sunny\n\nStop using tools now.", messages.last()["content"]!!.jsonPrimitive.content)
    }

    @Test fun noteAfterAssistantIsAUserMessage() {
        val messages = mutableListOf(message("user", "Hi"), message("assistant", "Hello"))
        RoleAlternation.addNote(messages, "Check your answer.")
        assertEquals(listOf("user", "assistant", "user"), roles(messages))
    }

    @Test fun adjacentUserMessagesMerge() {
        val merged = RoleAlternation.merged(listOf(message("system", "s"), message("user", "first"), message("user", "second"), message("assistant", "ok")))
        assertEquals(listOf("system", "user", "assistant"), roles(merged))
        assertEquals("first\n\nsecond", merged[1]["content"]!!.jsonPrimitive.content)
    }
}
