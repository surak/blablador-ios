package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Some chat templates break on a user message between tool results, or on two user messages in a row. Notes from
 * the app (last step, questions asked aside, nudges) go into the last tool result or the user message before them,
 * and only become a user message of their own after an assistant message.
 */
object RoleAlternation {
    fun addNote(messages: MutableList<JsonObject>, note: String) {
        val last = messages.lastOrNull()
        val role = last?.get("role")?.let(::jsonString)
        val content = last?.get("content") as? JsonPrimitive
        if (last != null && (role == "tool" || role == "user") && content != null && content.isString) {
            messages[messages.lastIndex] = JsonObject(last + ("content" to JsonPrimitive(content.content + "\n\n" + note)))
        } else {
            messages += buildJsonObject { put("role", "user"); put("content", note) }
        }
    }

    /** Adjacent plain-text user messages (left when a failed reply between them is dropped) become one. */
    fun merged(messages: List<JsonObject>): List<JsonObject> {
        val result = mutableListOf<JsonObject>()
        for (message in messages) {
            val previous = result.lastOrNull()
            val text = message["content"] as? JsonPrimitive
            if (previous != null && jsonString(message["role"]) == "user" && text != null && text.isString &&
                jsonString(previous["role"]) == "user" && (previous["content"] as? JsonPrimitive)?.isString == true) {
                addNote(result, text.content)
            } else {
                result += message
            }
        }
        return result
    }
}
