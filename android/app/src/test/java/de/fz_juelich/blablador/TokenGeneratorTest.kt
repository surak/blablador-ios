package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.LocalDate

/** The link to a new key and the greeting name, both from the Blablador Token Generator. */
class TokenGeneratorTest {
    @Test
    fun newKeyUrlIsFilledInAndEncoded() {
        assertEquals(
            "https://token.blablador.fz-juelich.de/tokens/new?name=Blablador%20for%20Android" +
                "&description=API%20key%20for%20Blablador%20for%20Android%2C%20made%202026-12-01&days=365",
            BlabladorApi.newKeyUrl(name = BlabladorApi.KEY_NAME, date = LocalDate.of(2026, 12, 1)),
        )
    }

    @Test
    fun readsTheUserName() {
        assertEquals("Ada Lovelace", BlabladorApi.tokenUserName("""{"user":{"name":" Ada Lovelace ","email":"a@b"}}"""))
        assertNull(BlabladorApi.tokenUserName("""{"user":{"name":""}}"""))
        assertNull(BlabladorApi.tokenUserName("""{"user":{"email":"a@b"}}"""))
        assertNull(BlabladorApi.tokenUserName("""{"name":"x"}"""))
        assertNull(BlabladorApi.tokenUserName("not json"))
    }
}
