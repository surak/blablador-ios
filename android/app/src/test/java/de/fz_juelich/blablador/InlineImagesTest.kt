package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.InlineImages
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Base64

class InlineImagesTest {
    private val jpeg = ByteArray(5000) { (it * 7).toByte() }.also { it[0] = 0xFF.toByte(); it[1] = 0xD8.toByte() }
    private val b64 = Base64.getEncoder().encodeToString(jpeg)
    // What the FLUX.2 chat API sends: a progress line, the picture, a caption.
    private val answer = "🎨 Rendering with FLUX.2 (28 steps, 1024x1024)…\n\n⏳ still rendering — 20s…\n" +
        "![generated image](data:image/jpeg;base64,$b64)\n\n*FLUX.2 — 28 steps, 1024x1024, 31s on replica-1*"

    @Test fun cutsThePictureOutOfTheText() {
        val (text, images) = InlineImages.extract(answer)
        assertEquals(1, images.size)
        assertArrayEquals(jpeg, images[0])
        assertFalse(text.contains("base64"))
        assertTrue(text.contains("Rendering with FLUX.2"))
        assertTrue(text.endsWith("31s on replica-1*"))
    }

    @Test fun showsNothingOfAPictureStillArriving() {
        val partial = answer.substring(0, answer.indexOf("base64,") + 2000)
        assertTrue(InlineImages.arriving(partial))
        val shown = InlineImages.visible(partial)
        assertFalse(shown.contains("data:image"))
        assertTrue(shown.endsWith("still rendering — 20s…"))
        assertEquals(0, InlineImages.extract(partial).second.size)
    }

    @Test fun leavesOrdinaryTextAndLinksAlone() {
        val text = "See ![chart](https://example.org/a.png) and [docs](https://example.org)."
        assertEquals(text to emptyList<ByteArray>(), InlineImages.extract(text))
        assertEquals(text, InlineImages.visible(text))
        assertFalse(InlineImages.arriving(text))
    }

    @Test fun keepsTwoPicturesInOrder() {
        val other = Base64.getEncoder().encodeToString(ByteArray(100) { 1 })
        val (text, images) = InlineImages.extract("a ![x](data:image/png;base64,$b64) b ![y](data:image/png;base64,$other) c")
        assertEquals(2, images.size)
        assertEquals(100, images[1].size)
        assertEquals("a  b  c", text)
    }
}
