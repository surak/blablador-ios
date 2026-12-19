package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Tool calls a model wrote as text because the server's tool parser missed them: Hermes/Qwen
 * `<tool_call>{"name": …, "arguments": {…}}</tool_call>` and Qwen's XML
 * `<function=name><parameter=key>value</parameter></function>`. Only well-formed calls of tools that were offered
 * count; anything else stays text.
 */
object TextToolCalls {
    private val jsonBlock = Regex("""<tool_call>\s*(\{[\s\S]*?\})\s*</tool_call>""")
    private val xmlBlock = Regex("""(?:<tool_call>\s*)?<function=([\w.\-]+)>([\s\S]*?)</function>(?:\s*</tool_call>)?""")
    private val xmlParameter = Regex("""<parameter=([\w.\-]+)>\n?([\s\S]*?)\n?</parameter>""")

    /** The text without the call blocks and the calls, or null when it holds none for [known] tools. */
    fun parse(text: String, known: Set<String>): Pair<String, List<BlabladorApi.ToolCall>>? {
        val calls = mutableListOf<BlabladorApi.ToolCall>()
        var rest = text
        for (match in jsonBlock.findAll(text)) {
            val obj = runCatching { BlabladorApi.json.parseToJsonElement(match.groupValues[1]).jsonObject }.getOrNull() ?: return null
            val name = runCatching { obj["name"]!!.jsonPrimitive.content }.getOrNull() ?: return null
            if (name !in known) return null
            val arguments = when (val a = obj["arguments"] ?: obj["parameters"]) {
                null -> "{}"
                is JsonPrimitive -> a.content
                else -> a.toString()
            }
            if (runCatching { BlabladorApi.json.parseToJsonElement(arguments).jsonObject }.isFailure) return null
            calls += BlabladorApi.ToolCall("text_call_${calls.size + 1}", name, arguments)
            rest = rest.replace(match.value, "")
        }
        if (calls.isEmpty()) for (match in xmlBlock.findAll(text)) {
            val name = match.groupValues[1]
            if (name !in known) return null
            val arguments = JsonObject(xmlParameter.findAll(match.groupValues[2]).associate { p ->
                val raw = p.groupValues[2].trim()
                // Numbers, booleans and objects are written as JSON; anything else is a string.
                val looksJson = raw in setOf("true", "false", "null") || raw.firstOrNull()?.let { it in "{[-" || it.isDigit() } == true
                p.groupValues[1] to ((if (looksJson) runCatching { BlabladorApi.json.parseToJsonElement(raw) }.getOrNull() else null) ?: JsonPrimitive(raw))
            })
            calls += BlabladorApi.ToolCall("text_call_${calls.size + 1}", name, arguments.toString())
            rest = rest.replace(match.value, "")
        }
        return if (calls.isEmpty()) null else rest.trim() to calls
    }
}
