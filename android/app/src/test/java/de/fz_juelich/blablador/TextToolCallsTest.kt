package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.TextToolCalls
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TextToolCallsTest {
    private val known = setOf("web_search", "read_page")

    @Test fun hermesJsonBlock() {
        val (rest, calls) = TextToolCalls.parse("Let me look.\n<tool_call>\n{\"name\": \"web_search\", \"arguments\": {\"query\": \"Jülich weather\"}}\n</tool_call>", known)!!
        assertEquals("Let me look.", rest)
        assertEquals("web_search", calls.single().name)
        assertEquals("Jülich weather", BlabladorApi.json.parseToJsonElement(calls.single().arguments).jsonObject["query"]!!.jsonPrimitive.content)
    }

    @Test fun qwenXmlBlock() {
        val (_, calls) = TextToolCalls.parse("<tool_call>\n<function=read_page>\n<parameter=url>\nhttps://example.org\n</parameter>\n</function>\n</tool_call>", known)!!
        assertEquals("read_page", calls.single().name)
        assertEquals("https://example.org", BlabladorApi.json.parseToJsonElement(calls.single().arguments).jsonObject["url"]!!.jsonPrimitive.content)
    }

    @Test fun unknownToolsAndBrokenJsonStayText() {
        assertNull(TextToolCalls.parse("<tool_call>{\"name\": \"rm_rf\", \"arguments\": {}}</tool_call>", known))
        assertNull(TextToolCalls.parse("<tool_call>{\"name\": \"web_search\", \"arguments\": {\"query\": </tool_call>", known))
        assertNull(TextToolCalls.parse("Use <tool_call> tags to call tools.", known))
    }
}
