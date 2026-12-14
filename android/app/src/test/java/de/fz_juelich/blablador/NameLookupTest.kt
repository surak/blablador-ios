package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Only Blablador keys are looked up at the Token Generator and Codebase; a foreign endpoint's key stays there. */
class NameLookupTest {
    @Test fun blabladorEndpointIsRecognised() {
        assertTrue(BlabladorApi.isBlabladorEndpoint(BlabladorApi.DEFAULT_ENDPOINT))
        assertTrue(BlabladorApi.isBlabladorEndpoint(BlabladorApi.DEFAULT_ENDPOINT + "/"))
        assertTrue(BlabladorApi.isBlabladorEndpoint("  " + BlabladorApi.DEFAULT_ENDPOINT + " "))
    }

    @Test fun foreignEndpointIsNot() {
        assertFalse(BlabladorApi.isBlabladorEndpoint("https://api.openai.com/v1"))
        assertFalse(BlabladorApi.isBlabladorEndpoint(""))
        assertFalse(BlabladorApi.isBlabladorEndpoint(BlabladorApi.DEFAULT_ENDPOINT + ".example.org"))
    }
}
