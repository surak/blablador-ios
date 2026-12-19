package de.fz_juelich.blablador.data

/** Long tool output keeps its start, where the first errors are, and its end, where the result is. */
object ToolOutput {
    const val LIMIT = 20_000
    const val HEAD = 6_000

    fun headTail(text: String, limit: Int = LIMIT, head: Int = HEAD): String {
        if (text.length <= limit) return text
        val tail = limit - head
        val omitted = text.length - head - tail
        val omittedLines = text.substring(head, text.length - tail).count { it == '\n' }
        return text.take(head) + "\n[… $omitted characters ($omittedLines lines) left out …]\n" + text.takeLast(tail)
    }
}
