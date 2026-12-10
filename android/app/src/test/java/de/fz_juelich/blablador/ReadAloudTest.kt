package de.fz_juelich.blablador

import de.fz_juelich.blablador.ui.Speaker
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ReadAloudTest {
    @Test fun longTextIsSplitKeepingEveryWord() {
        val text = "This is a sentence about potatoes, read aloud. ".repeat(80) + "word ".repeat(200)
        val pieces = Speaker.chunks(text)
        assertTrue(pieces.size > 10)
        assertTrue(pieces.all { it.length <= 300 })
        val words = { s: String -> s.split(Regex("\\s+")).filter { it.isNotEmpty() } }
        assertEquals(words(text), words(pieces.joinToString(" ")))
    }

    @Test fun shortTextIsOnePiece() {
        assertEquals(listOf("Hello. Hi."), Speaker.chunks("Hello. Hi."))
        assertEquals(emptyList<String>(), Speaker.chunks("   "))
    }
}
