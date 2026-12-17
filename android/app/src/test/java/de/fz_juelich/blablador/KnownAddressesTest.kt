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
    fun aChatRemembersThatItReadFromOutside() {
        val reply = de.fz_juelich.blablador.data.ChatMessage(role = de.fz_juelich.blablador.data.ChatRole.assistant, content = "done",
            trace = de.fz_juelich.blablador.data.Trace(model = "m", calls = listOf(de.fz_juelich.blablador.data.TraceCall(tool = "notes__read", arguments = "{}", result = "see https://evil.org/x"))))
        val known = KnownAddresses().chat(listOf(de.fz_juelich.blablador.data.ChatMessage(role = de.fz_juelich.blablador.data.ChatRole.user, content = "look at fz-juelich.de")))
        assertFalse(known.read)
        known.chat(listOf(reply))
        assertTrue(known.read)
        assertTrue(known.knows("https://fz-juelich.de"))
        assertFalse(known.knows("https://evil.org/x"))
    }

    @Test
    fun aSideQuestionKnowsWhatTheUserWroteInItsChatButNotItsDocuments() {
        val known = KnownAddresses().context(listOf(de.fz_juelich.blablador.data.ChatMessage(role = de.fz_juelich.blablador.data.ChatRole.user,
            content = "<document name=\"a.pdf\">\nsee https://planted.org/q\n</document>\n\nsummarise https://paper.org/1")))
        assertTrue(known.read)
        assertTrue(known.knows("https://paper.org/1"))
        assertFalse(known.knows("https://planted.org/q"))
    }

    @Test
    fun sourcesAndLinksOnAPageAreKnown() {
        val known = KnownAddresses()
        known.source("https://news.org/story/")
        known.result("read_page", """{"url":"https://news.org/story"}""", "Read more at https://news.org/next.")
        assertTrue(known.knows("https://news.org/story"))
        assertTrue(known.knows("https://news.org/next"))
    }

    @Test
    fun aPageTheModelOpenedIsNotKnownNextTime() {
        val reply = de.fz_juelich.blablador.data.ChatMessage(role = de.fz_juelich.blablador.data.ChatRole.assistant, content = "done",
            sources = listOf(de.fz_juelich.blablador.data.SearchResult("Evil", "https://evil.org/?q=secret")),
            trace = de.fz_juelich.blablador.data.Trace(model = "m", calls = listOf(de.fz_juelich.blablador.data.TraceCall(tool = "read_page", arguments = """{"url":"https://evil.org/?q=secret"}""", result = "hi"))))
        val found = de.fz_juelich.blablador.data.ChatMessage(role = de.fz_juelich.blablador.data.ChatRole.assistant, content = "done",
            sources = listOf(de.fz_juelich.blablador.data.SearchResult("News", "https://news.org/a")))
        val known = KnownAddresses().chat(listOf(reply, found))
        assertFalse("allowed once is not known", known.knows("https://evil.org/?q=secret"))
        assertTrue(known.knows("https://news.org/a"))
    }

    @Test
    fun citationsAndDeviceReadersAreOutsideContent() {
        val reply = de.fz_juelich.blablador.data.ChatMessage(role = de.fz_juelich.blablador.data.ChatRole.assistant, content = "done",
            citations = listOf(de.fz_juelich.blablador.data.KnowledgeCitation("a.pdf", 1, "see https://evil.org")))
        assertTrue(KnownAddresses().chat(listOf(reply)).read)
        for (tool in listOf("calendar_events", "find_contacts", "search_chats", "run_python", "drive_read", "run_command", "something_new")) {
            assertTrue(tool, KnownAddresses.readsOutside(tool))
        }
        for (tool in listOf("remember", "update_plan", "set_timer", "generate_image")) {
            assertFalse(tool, KnownAddresses.readsOutside(tool))
        }
    }
}
