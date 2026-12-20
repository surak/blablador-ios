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
        /** Shown under a reply still cut off once the continuations ran out, as in bla and desktop. */
        const val CUT_OFF_NOTICE = "The reply was cut off at the model's output limit."
        const val CUT_OFF_THINKING_NOTICE = "The reply was cut off at the model's output limit while the model was still thinking."

        /** The notice for how a turn's last round ended: none unless it was cut off; [shown] is the reply's text so far. */
        fun notice(end: ReplyEnd, shown: String): String? = when {
            end != cutOff -> null
            shown.isBlank() -> CUT_OFF_THINKING_NOTICE
            else -> CUT_OFF_NOTICE
        }

        /** A finished reply with nothing in it and nothing to say about it: shown as "No response from the model." */
        fun unanswered(m: ChatMessage) = m.content.isEmpty() && m.notice == null && m.images.isEmpty() && m.audio.isEmpty() && m.videos.isEmpty()

        const val EMPTY_NOTE = "Your reply was empty. Answer the user now, or call a tool if you need one."

        fun of(finishReason: String?, text: String, hasCalls: Boolean): ReplyEnd = when {
            finishReason == "length" -> cutOff
            !hasCalls && text.isBlank() -> empty
            else -> complete
        }

        /** The calls that may run: none from a reply cut off for length, whose last call may be half-written. */
        fun <T> runnable(end: ReplyEnd, calls: List<T>): List<T> = if (end == cutOff) emptyList() else calls

        /** Whether a self-check verdict replaces the checked answer: not when it was cut off or empty, only a fragment. */
        fun verdictReplaces(end: ReplyEnd, passed: Boolean) = !passed && end == complete

        /** The part of a cut-off answer shown and sent back: without a picture whose data never finished. */
        fun kept(answer: String) = InlineImages.visible(answer).trim()
    }
}
