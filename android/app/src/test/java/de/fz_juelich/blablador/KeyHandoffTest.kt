package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.Incoming
import de.fz_juelich.blablador.data.KeyHandoff
import de.fz_juelich.blablador.data.KeyHandoff.Poll
import de.fz_juelich.blablador.data.KeyHandoff.State
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate

/** The key hand-off: the app asks the token generator for a key and collects it once the user approves. */
class KeyHandoffTest {
    private fun json(text: String) = Json.parseToJsonElement(text).jsonObject

    @Test
    fun startBodyCarriesNameDescriptionDaysAndReturnUrl() {
        val body = json(KeyHandoff.startBody("Blablador for Android (Pixel 8)", LocalDate.of(2026, 12, 1)))
        assertEquals("Blablador for Android (Pixel 8)", body["name"]!!.jsonPrimitive.content)
        assertEquals("API key for Blablador for Android (Pixel 8), made 2026-12-01", body["description"]!!.jsonPrimitive.content)
        assertEquals("365", body["days"]!!.jsonPrimitive.content)
        assertEquals("blablador://key", body["return_url"]!!.jsonPrimitive.content)
        assertEquals("""{"request_id":"abc"}""", KeyHandoff.pollBody("abc"))
    }

    @Test
    fun namesCarryTheDevice() {
        assertEquals("Blablador for Android (Pixel 8)", BlabladorApi.keyName("Pixel 8"))
        assertEquals("Blablador for Android", BlabladorApi.keyName(" "))
        assertEquals("Blablador for Android", BlabladorApi.keyName(null))
    }

    @Test
    fun parsesAnswers() {
        val s = KeyHandoff.parseStarted(201, """{"request_id":"r","user_code":"wdjbmjht","approve_url":"https://t/k","expires_in":600,"interval":2}""")!!
        assertEquals("WDJB-MJHT", s.userCode)
        assertEquals(2, s.interval)
        assertNull(KeyHandoff.parseStarted(404, "Not Found"))
        assertNull(KeyHandoff.parseStarted(201, """{"request_id":"r","user_code":"A","approve_url":"javascript:x"}"""))
        assertEquals(Poll.Pending, KeyHandoff.parsePoll(200, """{"status":"pending"}"""))
        assertEquals(Poll.Approved("blablador-k"), KeyHandoff.parsePoll(200, """{"status":"approved","token":"blablador-k"}"""))
        assertEquals(Poll.Failed, KeyHandoff.parsePoll(200, """{"status":"approved"}"""))
        assertEquals(Poll.Denied, KeyHandoff.parsePoll(200, """{"status":"denied"}"""))
        assertEquals(Poll.Expired, KeyHandoff.parsePoll(200, """{"status":"expired"}"""))
        assertEquals(Poll.SlowDown, KeyHandoff.parsePoll(429, ""))
        assertEquals(Poll.Failed, KeyHandoff.parsePoll(502, ""))
        assertEquals(4, KeyHandoff.nextInterval(2, Poll.SlowDown))
        assertEquals(60, KeyHandoff.nextInterval(40, Poll.SlowDown))
        assertEquals(2, KeyHandoff.nextInterval(2, Poll.Pending))
        // blablador://key only brings the app forward.
        assertNull(Incoming.parse("blablador://key"))
    }

    @Test
    fun approvedKeyIsSavedAndTheSetupCloses() = runBlocking {
        val server = MockWebServer()
        server.enqueue(MockResponse().setResponseCode(201).setBody("""{"request_id":"secret","user_code":"WDJB-MJHT","approve_url":"https://t/k/WDJB-MJHT","expires_in":600,"interval":1}"""))
        server.enqueue(MockResponse().setBody("""{"status":"pending"}"""))
        server.enqueue(MockResponse().setResponseCode(429))
        server.enqueue(MockResponse().setBody("""{"status":"approved","token":"blablador-new"}"""))
        server.start()
        val base = server.url("/").toString().trimEnd('/')
        val opened = mutableListOf<String>()
        val states = mutableListOf<State>()
        var saved: String? = null
        KeyHandoff.run(base, "Blablador for Android (Pixel 8)", { opened += it }, { saved = it }, { states += it }, unitMs = 5)
        assertEquals("blablador-new", saved)
        assertEquals(listOf(State.Starting, State.Waiting("WDJB-MJHT", "https://t/k/WDJB-MJHT"), State.Saved), states)
        assertEquals(listOf("https://t/k/WDJB-MJHT"), opened)
        val start = server.takeRequest()
        assertEquals("/api/v1/key-requests", start.path)
        assertTrue(start.body.readUtf8().contains("\"name\":\"Blablador for Android (Pixel 8)\""))
        assertEquals("""{"request_id":"secret"}""", server.takeRequest().body.readUtf8())
        assertEquals(4, server.requestCount)
        // Opened because there was no key: the setup closes; opened by the user: it stays.
        assertFalse(KeyHandoff.settingsStaysOpen(openedForMissingKey = true))
        assertTrue(KeyHandoff.settingsStaysOpen(openedForMissingKey = false))
        server.shutdown()
    }

    @Test
    fun deniedEndsWithTryAgainAndAnOlderServerFallsBack() = runBlocking {
        val server = MockWebServer()
        server.enqueue(MockResponse().setResponseCode(201).setBody("""{"request_id":"r","user_code":"AAAABBBB","approve_url":"https://t/k","interval":1}"""))
        server.enqueue(MockResponse().setBody("""{"status":"denied"}"""))
        server.enqueue(MockResponse().setResponseCode(404).setBody("Not Found"))
        server.start()
        val base = server.url("/").toString().trimEnd('/')
        val states = mutableListOf<State>()
        KeyHandoff.run(base, "x", {}, { error("no key") }, { states += it }, unitMs = 5)
        assertEquals(State.Ended("The request was denied in the browser."), states.last())
        val opened = mutableListOf<String>()
        states.clear()
        KeyHandoff.run(base, "Blablador for Android (Pixel 8)", { opened += it }, { error("no key") }, { states += it }, unitMs = 5)
        assertEquals(State.Idle, states.last())
        assertTrue(opened.single(), opened.single().startsWith("https://token.blablador.fz-juelich.de/tokens/new?name=Blablador%20for%20Android%20%28Pixel%208%29"))
        server.shutdown()
    }
}
