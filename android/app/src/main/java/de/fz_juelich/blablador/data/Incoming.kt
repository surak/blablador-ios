package de.fz_juelich.blablador.data

import java.io.File
import java.net.URI
import java.net.URLDecoder

/** Something handed to the app from outside: shared text and files, a blablador:// link, or a shortcut. */
sealed interface Incoming {
    /**
     * blablador://new?text=…&url=…, blablador://ask?q=… and shares: a new chat with this in the composer,
     * never sent by itself. [locked] means the text came from a link outside the app, so the chat starts with
     * memory changes refused.
     */
    data class Share(val text: String, val files: List<File> = emptyList(), val focus: Boolean = true, val locked: Boolean = false) : Incoming
    /** The "Add to memory" shortcut. */
    data object AddMemory : Incoming
    /** blablador://chat?id=… from a notification. */
    data class OpenChat(val id: String) : Incoming
    /** blablador://tasks from a task's notification: run tasks that are due. */
    data object Tasks : Incoming

    companion object {
        /** Parses a blablador:// link; null for anything else. */
        fun parse(link: String): Incoming? {
            val uri = runCatching { URI(link) }.getOrNull() ?: return null
            if (uri.scheme != "blablador") return null
            val query = uri.rawQuery.orEmpty().split("&").filter { "=" in it }.associate {
                val (key, value) = it.split("=", limit = 2)
                key to URLDecoder.decode(value, "UTF-8")
            }
            return when (uri.host) {
                // A link's text is shown in the composer and never sent: any page or app can open the scheme.
                "ask" -> query["q"]?.takeIf { it.isNotBlank() }?.let { Share(it, locked = true) }
                "new" -> Share(listOfNotNull(query["text"], query["url"]).filter { it.isNotBlank() }.joinToString("\n"))
                "memory" -> AddMemory
                "chat" -> query["id"]?.takeIf { it.isNotBlank() }?.let(::OpenChat)
                "tasks" -> Tasks
                // The approval page's "Back to the app" after a key hand-off: opening the link brought the app to
                // the front, which is all it does; the key arrives by the app's own polling, never in the link.
                "key" -> null
                else -> null
            }
        }
    }
}
