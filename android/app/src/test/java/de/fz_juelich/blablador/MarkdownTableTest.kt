package de.fz_juelich.blablador

import de.fz_juelich.blablador.ui.CELL_PADDING
import de.fz_juelich.blablador.ui.FLOOR
import de.fz_juelich.blablador.ui.columnWidths
import de.fz_juelich.blablador.ui.measuredWordWidth
import de.fz_juelich.blablador.ui.plainCell
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The widths a table gives its columns: all of it fits in a phone, and a too-wide table keeps a readable minimum. */
class MarkdownTableTest {
    private val header = listOf("Model", "Context", "Best for")
    private val rows = listOf(
        listOf("DeepSeek V4.1 Flash", "128k", "Fast chat, coding and long documents in many languages"),
        listOf("alias-fast", "small", "Titles, summaries and tiny single-step jobs"),
    )

    @Test
    fun columnsShareTheWidth() {
        for (width in listOf(328f, 640f)) {
            val widths = columnWidths(header, rows, width)
            assertEquals(width, widths.sum(), 1f)
            // The column of numbers stays narrow; the one with sentences takes the room.
            assertTrue("$width: $widths", widths[1] < widths[2] / 2)
            assertTrue("$width: $widths", widths[0] < widths[2])
            assertTrue("$width: $widths", widths[1] >= FLOOR)
        }
    }

    @Test
    fun tooManyColumnsKeepTheMinimumAndScroll() {
        val many = (1..7).map { "Column $it" }
        val widths = columnWidths(many, listOf(many.map { "a value" }), 360f)
        assertEquals(7, widths.size)
        // Seven columns cannot all have the minimum in 360 points: each gets it, and the table scrolls.
        assertEquals(7 * FLOOR, widths.sum(), 1f)
        // Four of them fit.
        assertEquals(360f, columnWidths(many.take(4), listOf(many.take(4).map { "a value" }), 360f).sum(), 1f)
    }

    @Test
    fun oneColumnTakesTheRoom() {
        assertEquals(listOf(300f), columnWidths(listOf("Only"), listOf(listOf("a long cell that has to wrap")), 300f))
    }

    /** The reported bug: a column narrower than its longest word broke the word in two ("Registrati / on fee"). */
    @Test
    fun aColumnIsNeverNarrowerThanItsLongestWord() {
        val header = listOf("Registration fee", "Recurring", "Notes")
        val rows = listOf(
            listOf("included in membership", "$99 / year", "Per membership year, individual or company"),
            listOf("$25 one-time (~€22)", "€0", "Never expires; no renewal"),
        )
        // A stand-in for the font: 8 points a character.
        val width: (String) -> Float = { it.length * 8f }
        val measured = header.indices.map { column ->
            maxOf(measuredWordWidth(listOf(header[column]), width),
                  measuredWordWidth(rows.map { it[column] }, width))
        }
        for (table in listOf(320f, 343f, 393f)) {
            val widths = columnWidths(header, rows, table) { measured[it] }
            for (column in header.indices) {
                assertTrue("$table: $widths", widths[column] - 2 * CELL_PADDING >= measured[column])
            }
        }
    }

    @Test
    fun aMarkerIsNotPartOfAWord() {
        // The brackets stay: they are drawn around the link's text.
        assertEquals("[bold link]", plainCell("[**bold** link](https://example.org)"))
        assertEquals("a b", plainCell("a<br>b"))
    }
}
