package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Thinking models (DeepSeek, Kimi, GLM, Qwen thinking, gpt-oss) lose their plan between tool calls unless their
 * reasoning goes back with each assistant message; some reject a tool-call turn without it. It goes in
 * `reasoning_content`, which chat templates read, and in `reasoning`, which newer vLLM reads. A server that refuses
 * the fields gets them left out from then on (see [rejected]).
 */
object ReasoningReplay {
    val FIELDS = listOf("reasoning_content", "reasoning")

    /** Endpoints that answered 400/422 to a request carrying reasoning; asked without it while the app runs. */
    val rejected: MutableSet<String> = java.util.Collections.synchronizedSet(mutableSetOf())

    /** An assistant message for the request, with its tool calls and, unless [endpoint] refused it, its reasoning. */
    fun assistant(text: String, reasoning: String, calls: JsonArray? = null, endpoint: String = ""): JsonObject = buildJsonObject {
        put("role", "assistant")
        if (calls != null) {
            put("tool_calls", calls)
            put("content", if (text.isEmpty()) JsonNull else JsonPrimitive(text))
        } else {
            put("content", text)
        }
        if (reasoning.isNotBlank() && endpoint !in rejected) FIELDS.forEach { put(it, reasoning) }
    }

    fun carries(messages: List<JsonObject>) = messages.any { message -> FIELDS.any { it in message } }

    fun stripped(messages: List<JsonObject>): List<JsonObject> =
        messages.map { message -> if (FIELDS.any { it in message }) JsonObject(message - FIELDS.toSet()) else message }
}
