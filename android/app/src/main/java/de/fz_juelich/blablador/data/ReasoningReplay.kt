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

    /** Asked once in a turn's final round, also when that round is asked again without reasoning. */
    const val STOP_PROMPT = "Stop using tools now and write the final answer using the results above."

    /**
     * Endpoint and model pairs (see [key]) whose request carrying reasoning failed with 400/422 and then succeeded
     * without it; asked without it while the app runs. One endpoint serves models with different chat templates.
     */
    val rejected: MutableSet<String> = java.util.Collections.synchronizedSet(mutableSetOf())

    fun key(endpoint: String, model: String) = "$endpoint|$model"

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

    /**
     * One request of a turn and its retry without reasoning. The refusal is recorded only when the retry succeeds, so
     * an unrelated 400 (context length, a broken tool call) does not turn reasoning off for the rest of the run.
     */
    class Attempt(private val key: String) {
        var retrying = false
            private set

        /** The messages to send again without reasoning, or null when [status] is not a refusal to retry. */
        fun retry(status: Int, messages: List<JsonObject>): List<JsonObject>? {
            if (retrying || status !in setOf(400, 422) || !carries(messages) || key in rejected) return null
            retrying = true
            return stripped(messages)
        }

        /** The request went through: if it was the retry, the server refuses reasoning. */
        fun succeeded() {
            if (retrying) rejected += key
            retrying = false
        }
    }
}
