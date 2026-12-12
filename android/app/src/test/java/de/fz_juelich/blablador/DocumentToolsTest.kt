package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.DataFiles
import de.fz_juelich.blablador.data.DocumentTools
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.util.zip.ZipInputStream

class DocumentToolsTest {
    @Test fun fileNamesFromTheModelHaveNoEmoji() {
        assertEquals("Parabolic Equations.pptx", DataFiles.safeName("📈 Parabolic Equations 🔥.PPTX"))
        assertEquals("Wärmeleitung_1D.xlsx", DataFiles.safeName("Wärmeleitung_1D.xlsx"))
        assertEquals("file.docx", DataFiles.safeName("🎓🎓.docx"))
        assertEquals("a b", DataFiles.safeName("a/b"))
    }

    private fun entries(bytes: ByteArray) = buildList {
        ZipInputStream(ByteArrayInputStream(bytes)).use { zip -> while (true) add((zip.nextEntry ?: break).name) }
    }

    @Test fun saveDocumentMakesOfficeFiles() {
        val deck = DocumentTools.make("pptx", "Heat 🔥", "# Heat equation\n- u_t = α u_xx\n# Solutions\n- Fourier series").getOrThrow()
        assertEquals("Heat.pptx", deck.first)
        assertTrue(entries(deck.second).contains("ppt/presentation.xml"))
        val word = DocumentTools.make("word", "", "# Report\nSome text.").getOrThrow()
        assertTrue(word.first.endsWith(".docx"))
        assertTrue(entries(word.second).contains("word/document.xml"))
        val sheet = DocumentTools.make("xlsx", "Data", "| t | u |\n|---|---|\n| 0 | 1 |").getOrThrow()
        assertTrue(entries(sheet.second).contains("xl/workbook.xml"))
        assertTrue(DocumentTools.make("xlsx", "Data", "no table").isFailure)
        assertTrue(DocumentTools.make("odt", "x", "# a").isFailure)
    }
}
