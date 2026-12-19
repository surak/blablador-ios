package de.fz_juelich.blablador.data

/**
 * Every tool's definition and prompt line costs tokens on each request, and unrelated tools distract the model.
 * The core tools always go out; these extras only when the user's recent messages ask for what they do.
 */
object ToolChoice {
    data class Extras(val documents: Boolean, val schedule: Boolean, val skills: Boolean)

    private fun words(vararg patterns: String) = Regex(patterns.joinToString("|", "(?i)(", ")"))

    private val documents = words("document", "docx", "\\bword\\b", "excel", "xlsx", "spreadsheet", "powerpoint", "pptx",
        "slides?\\b", "presentation", "\\bdeck\\b", "\\bfile\\b", "report", "dokument", "datei", "tabelle", "präsentation", "folien", "bericht")
    private val schedule = words("remind", "schedul", "later", "every ", "daily", "weekly", "monthly", "tomorrow", "tonight",
        "\\bin \\d+ ?(min|minutes?|hours?|days?)", "\\bat \\d", "erinner", "später", "jeden ", "täglich", "wöchentlich", "morgen")
    private val skills = words("skill", "procedure", "workflow", "routine", "next time", "every time", "same way")

    /** Which extras the last few user messages call for; [recent] is newest last. */
    fun extras(recent: List<String>): Extras {
        val text = recent.takeLast(3).joinToString("\n")
        return Extras(documents.containsMatchIn(text), schedule.containsMatchIn(text), skills.containsMatchIn(text))
    }
}
