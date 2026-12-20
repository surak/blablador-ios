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

        /** The final round answered with only tool calls, markup or thinking: asked once more with this, tools refused. */
        const val FINAL_ANSWER_NOTE = "You have no tool calls left and must not call any tool. Write your final answer to the user now, " +
            "in plain text, using the tool results above. If something is missing, say what."
        private const val STOPPED = "Stopped after "

        /** Shown, instead of "No response", when the tool rounds ran out without an answer. Same wording as bla and Apple. */
        fun stoppedNotice(rounds: Int) = "$STOPPED$rounds rounds of tools without writing an answer. Say \"continue\" to go on."

        /** Whether the final round's empty answer gets one more request. */
        fun retriesFinal(isFinalRound: Boolean, answer: String, retried: Boolean) = isFinalRound && !retried && answer.isBlank()

        /** A reply stopped before answering goes back with the tools it used, so "continue" carries on from them. */
        fun carried(m: ChatMessage): String {
            val calls = m.trace?.calls.orEmpty()
            if (m.notice?.startsWith(STOPPED) != true || calls.isEmpty()) return m.content
            val results = calls.map { "- ${it.tool} ${it.arguments.take(300)}: ${it.result.take(Compaction.PRUNED_LENGTH)}" }
            return (listOf("[Tools used so far, without an answer yet:") + results + "]").joinToString("\n") +
                (if (m.content.isEmpty()) "" else "\n" + m.content)
        }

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
