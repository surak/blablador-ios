package de.fz_juelich.blablador.data

/** The app's own instructions, before the user's system prompt. Keep the wording the same on every platform. */
object AgentPrompt {
    const val BASE = "Use your tools whenever they help instead of guessing, and look far enough to answer well. " +
        "Check results before you report them, and say plainly when something failed. " +
        "Don't contradict what you said or found earlier without saying what changed. " +
        "Never end with a promise to do something later: do it now, or say what is left for the user."

    /** For the open-weight families Blablador serves, which tend to describe a tool call instead of making it. */
    const val TOOL_USE = "When a tool can do part of the task, call it in this reply: describing a call is not making one. " +
        "Act instead of asking when the request is clear, and check the result before you answer."

    /** Extra guidance per model family, after [TOOL_USE]. Keep the table the same on every platform. */
    private val families = listOf(
        "gpt-oss" to "Keep working until the task is done before you write the final answer.",
        "qwen" to "Make tool calls only through the tool interface, never as text in your reply.",
        "deepseek" to "",
        "glm" to "",
        "kimi" to "",
        "minimax" to "",
    )

    /** Guidance for [model]'s family, or null for other models. */
    fun guidance(model: String): String? {
        val id = model.lowercase()
        val extra = families.firstOrNull { it.first in id }?.second ?: return null
        return listOf(TOOL_USE, extra).filter { it.isNotEmpty() }.joinToString(" ")
    }

    /** The base instructions, guidance for [model]'s family, then the user's own system prompt, if any. */
    fun system(userPrompt: String, model: String = ""): String =
        listOfNotNull(BASE, guidance(model), userPrompt.trim()).filter { it.isNotEmpty() }.joinToString("\n\n")
}
