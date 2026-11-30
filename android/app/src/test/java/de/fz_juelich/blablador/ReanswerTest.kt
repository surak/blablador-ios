package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.ChatMessage
import de.fz_juelich.blablador.data.ChatRole
import de.fz_juelich.blablador.data.Tools
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * Asking for a picture, a voice or a video again makes another one instead of answering it as a question: the
 * reply carries the request and what it is, and `ChatViewModel.regenerate` reads both. JSON is the same round
 * trip that saving a chat makes.
 */
class ReanswerTest {
    /** What an edit's prompt is: the ask, a newline, and the change. */
    @Test fun anEditKeepsTheAskAndTheChange() {
        val request = "A red boat on a lake\nMake it blue"
        assertEquals("Make it blue", Tools.imagePrompt(request))
        assertEquals("A red boat on a lake", Tools.imagePrompt("A red boat on a lake"))
    }

    /** Without the two fields a saved reply would come back not knowing what it was. */
    @Test fun aReplyRemembersWhatItIs() {
        val reply = ChatMessage(role = ChatRole.assistant, content = "", request = "Make it blue", task = "edit_image")
        val back = Json.decodeFromString<ChatMessage>(Json.encodeToString(ChatMessage.serializer(), reply))
        assertEquals("edit_image", back.task)
        assertEquals("Make it blue", back.request)
    }

    /** Replies from older versions have neither field, and are regenerated as before. */
    @Test fun anOlderReplyHasNoTask() {
        val back = Json.decodeFromString<ChatMessage>(
            """{"id":"1","role":"assistant","content":"Hello","date":1}""")
        assertNull(back.task)
        assertNull(back.request)
    }

    /** The source picture of an edit is the one attached to the question just before, not a picture the reply made. */
    @Test fun anEditFindsItsSource() {
        val messages = listOf(
            ChatMessage(role = ChatRole.user, content = "A red boat", images = listOf("boat.jpg")),
            ChatMessage(role = ChatRole.assistant, content = "", images = listOf("made.jpg"), task = "edit_image"),
        )
        val before = messages.dropLast(1)
        assertEquals("boat.jpg", before.lastOrNull { it.role == ChatRole.user && it.images.isNotEmpty() }?.images?.lastOrNull())
    }
}
