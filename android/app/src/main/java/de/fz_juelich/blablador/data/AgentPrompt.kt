package de.fz_juelich.blablador.data

/** The app's own instructions, before the user's system prompt. Keep the wording the same on every platform. */
object AgentPrompt {
    const val BASE = "Use your tools whenever they help instead of guessing, and look far enough to answer well. " +
        "Check results before you report them, and say plainly when something failed. " +
        "Don't contradict what you said or found earlier without saying what changed. " +
        "Never end with a promise to do something later: do it now, or say what is left for the user."

    /** The base instructions followed by the user's own system prompt, if any. */
    fun system(userPrompt: String): String = listOf(BASE, userPrompt.trim()).filter { it.isNotEmpty() }.joinToString("\n\n")
}
