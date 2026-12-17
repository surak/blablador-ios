package de.fz_juelich.blablador.data

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * The web addresses a chat knows from somebody other than the model, as in `bla` and the desktop app
 * (shared/src/outside.rs). Once a chat has read something from outside, the model may be steered into an address it
 * put together and filled with what it knows; one that appears nowhere in the chat asks first.
 */
class KnownAddresses {
    private val known = mutableSetOf<String>()

    /**
     * Something from outside is already in the chat: a search, a page, a document or a connected server's answer.
     * Kept apart from the reply's own flag, which a lifted memory lock or a disappearing chat starts afresh.
     */
    var read = false
        private set

    /** Takes in what the user wrote. */
    fun user(text: String) { known += addresses(text, bare = true) }

    /** Takes in a source shown with a reply: the search found it. */
    fun source(url: String) { known += normal(url) }

    /**
     * Takes in what a tool returned. Only a search or a page adds addresses, and not those the model put in the call:
     * a page or a search can repeat what it was asked for, which would make the model's own address look found.
     */
    fun result(tool: String, arguments: String, output: String) {
        if (tool != "read_page" && tool != "web_search") return
        known += addresses(output, bare = false) - named(arguments)
    }

    /** Whether this address was written in the chat by somebody other than the model. */
    fun knows(url: String) = normal(url.trim()) in known

    /** The addresses a chat knows from its messages: the user's words (not attached files), sources and found pages. */
    fun chat(messages: List<ChatMessage>) = apply {
        for (message in messages) {
            if (message.role == ChatRole.user) user(message.content)
            // A page the model asked for is kept as a source too; it doesn't become known by having been opened once.
            val opened = message.trace?.calls.orEmpty().filter { it.tool == "read_page" }.flatMap { named(it.arguments) }.toSet()
            message.sources.filter { normal(it.url) !in opened }.forEach { source(it.url) }
            if (message.sources.isNotEmpty() || message.documents.isNotEmpty() || message.citations.isNotEmpty()) read = true
            message.trace?.calls?.forEach {
                result(it.tool, it.arguments, it.result)
                if (readsOutside(it.tool)) read = true
            }
        }
    }

    /**
     * The chat a side question was asked in, kept with it. Attached documents were folded into the user's text there,
     * so they are left out: somebody else wrote them.
     */
    fun context(messages: List<ChatMessage>) = apply {
        if (messages.isEmpty()) return@apply
        read = true
        messages.filter { it.role == ChatRole.user }.forEach { user(it.content.replace(Regex("<document name=\"[^\"]*\">[\\s\\S]*?</document>"), "")) }
    }

    companion object {
        /**
         * Whether what this tool returned may have been written by somebody outside: any tool but those that only keep,
         * plan, make or write something. A new tool counts as reading until it is put here.
         */
        fun readsOutside(tool: String) = tool !in quiet

        /** The tools whose answers come from the app alone, the same on Apple. */
        val quiet = setOf(
            "remember", "forget", "use_skill", "goal_status", "update_plan", "schedule_task",
            "generate_image", "edit_image", "generate_speech", "drive_save",
            "create_event", "update_event", "delete_event", "create_reminder", "set_timer", "set_alarm",
        )

        /** The addresses written in a call's arguments. */
        fun named(arguments: String): Set<String> {
            val asked = StringBuilder()
            runCatching { strings(Json.parseToJsonElement(arguments), asked) }
            return addresses(asked.toString(), bare = true) + addresses(asked.toString().replace("\\/", "/"), bare = true)
        }

        /** An address as compared: without its fragment, which is never sent, and without a closing slash. */
        fun normal(url: String) = url.substringBefore('#').trimEnd('/')

        /** The web addresses written in a text. Where one ends is a guess in prose and Markdown, so each reading counts. */
        fun addresses(text: String, bare: Boolean): Set<String> {
            val out = mutableSetOf<String>()
            for (word in text.split(Regex("[\\s<>\"`|]+"))) {
                if (word.isEmpty()) continue
                var found = false
                var at = word.indexOf("http")
                while (at >= 0) {
                    val url = word.substring(at)
                    if (url.startsWith("http://") || url.startsWith("https://")) {
                        found = true
                        out += normal(url.split(')', ']').first())
                        var shorter = url
                        out += normal(shorter)
                        while (shorter.isNotEmpty() && shorter.last() in ".,;:!?)]}'*_") {
                            shorter = shorter.dropLast(1)
                            out += normal(shorter)
                        }
                    }
                    at = word.indexOf("http", at + 4)
                }
                // People write example.org for https://example.org.
                if (bare && !found && '.' in word) out += normal("https://" + word.trim { it in ".,;:!?()[]'" })
            }
            return out
        }

        private fun strings(value: JsonElement, out: StringBuilder) {
            when (value) {
                is JsonPrimitive -> if (value.isString) out.append(value.content).append('\n')
                is JsonArray -> value.forEach { strings(it, out) }
                is JsonObject -> value.values.forEach { strings(it, out) }
            }
        }
    }
}
