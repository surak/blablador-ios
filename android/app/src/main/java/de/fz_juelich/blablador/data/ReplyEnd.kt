package de.fz_juelich.blablador.data

/**
 * How a model's reply ended. A reply cut off for length may hold a half-written tool call, which must not run;
 * an empty reply (thinking only, or nothing) is nudged once instead of being shown as "No response".
 */
enum class ReplyEnd {
    complete, cutOff, empty;

    companion object {
        /** Times a turn continues after a cut-off reply, and nudges after an empty one. */
        const val MAX_CONTINUATIONS = 2
        const val MAX_EMPTY_NUDGES = 1

        const val CUT_OFF_NOTE = "Your reply was cut off because it was too long, and any tool call in it was not run. " +
            "Continue exactly where you stopped. If you were writing a tool call, send it again with shorter arguments or split the work into smaller steps."
        const val EMPTY_NOTE = "Your reply was empty. Answer the user now, or call a tool if you need one."

        fun of(finishReason: String?, text: String, hasCalls: Boolean): ReplyEnd = when {
            finishReason == "length" -> cutOff
            !hasCalls && text.isBlank() -> empty
            else -> complete
        }
    }
}
