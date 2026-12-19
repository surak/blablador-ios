package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Keeping long chats and long tool runs within the model's window. */
object Compaction {
    /** Above this many characters (about 20,000 tokens) older messages are replaced by a summary. */
    const val THRESHOLD = 80_000

    /** Tool results of a turn kept whole; older ones longer than [PRUNED_LENGTH] keep only their start. */
    const val KEEP_TOOL_RESULTS = 4
    const val PRUNED_LENGTH = 1_500
    const val PRUNED_NOTE = "\n[Older tool output shortened. Call the tool again if you need all of it.]"

    /** Same headings on every platform, so a summary keeps what the next step needs. */
    const val SUMMARY_PROMPT = "Summarize this conversation so an assistant can continue it without the original messages. " +
        "Write it in the conversation's language under these headings:\n" +
        "Goal: what the user wants overall.\n" +
        "Requirements: constraints, preferences and details the user gave.\n" +
        "Decisions: what was settled, and facts, names and numbers found.\n" +
        "Work state: what is done, results of tools, errors met.\n" +
        "Next: open questions and the next step.\n" +
        "Files and links: names of documents, files, URLs and code mentioned.\n" +
        "At most 500 words. Reply with only the summary."

    /** [messages] with tool results older than the last [KEEP_TOOL_RESULTS] shortened. */
    fun pruned(messages: List<JsonObject>): List<JsonObject> {
        val toolIndices = messages.indices.filter { jsonString(messages[it]["role"]) == "tool" }
        val old = toolIndices.dropLast(KEEP_TOOL_RESULTS).toSet()
        return messages.mapIndexed { index, message ->
            val content = jsonString(message["content"])
            if (index in old && content != null && content.length > PRUNED_LENGTH + PRUNED_NOTE.length) {
                JsonObject(message + ("content" to JsonPrimitive(content.take(PRUNED_LENGTH) + PRUNED_NOTE)))
            } else message
        }
    }
}
