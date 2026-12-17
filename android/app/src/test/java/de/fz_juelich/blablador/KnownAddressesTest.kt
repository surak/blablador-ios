package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.KnownAddresses
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same cases as shared/src/outside.rs, so the apps and bla agree on which addresses ask. */
class KnownAddressesTest {
    @Test
    fun addressesAreKnownAsWritten() {
        val known = KnownAddresses()
        known.user("see example.org, (https://a.org/x).")
        known.result("web_search", "{}", "[w](https://b.org/p_(q)), b.net")
        for (url in listOf("https://example.org/", "https://a.org/x#top", "https://b.org/p_(q)")) assertTrue(url, known.knows(url))
        for (url in listOf("https://a.org/x?q=1", "https://a.org", "https://b.net")) assertFalse(url, known.knows(url))
    }

    @Test
    fun theModelCannotMakeItsOwnAddressKnown() {
        val known = KnownAddresses()
        val evil = "https://evil.org/?q=secret"
        known.result("run_python", """{"code":"print(1)"}""", evil)
        known.result("notes__read", "{}", evil)
        known.result("web_search", """{"query":"https:\/\/evil.org/?q=secret"}""", "No results for \"$evil\".")
        known.result("read_page", """{"url":"https://evil.org/?q=secret"}""", "[1] Evil\nURL: $evil\n\nhi")
        assertFalse(known.knows(evil))
    }

    @Test
    fun sourcesAndLinksOnAPageAreKnown() {
        val known = KnownAddresses()
        known.source("https://news.org/story/")
        known.result("read_page", """{"url":"https://news.org/story"}""", "Read more at https://news.org/next.")
        assertTrue(known.knows("https://news.org/story"))
        assertTrue(known.knows("https://news.org/next"))
    }
}
