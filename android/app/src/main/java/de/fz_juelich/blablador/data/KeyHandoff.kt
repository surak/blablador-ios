package de.fz_juelich.blablador.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.time.LocalDate
import java.util.concurrent.TimeUnit

/**
 * The key hand-off with the Blablador Token Generator, modelled on the OAuth device flow (RFC 8628): the app starts a
 * request, the user approves it in the browser with one click, and the app collects the key by polling. The same
 * requests and answers are `KeyHandoff.swift` on Apple and `blablador_models::handoff` in Rust.
 */
object KeyHandoff {
    /** The approval page's "Back to the app" link; it only brings the app forward. */
    const val RETURN_URL = "blablador://key"

    data class Started(val requestId: String, val userCode: String, val approveUrl: String, val expiresIn: Int, val interval: Int)

    sealed interface Poll {
        data object Pending : Poll
        data class Approved(val token: String) : Poll
        data object Denied : Poll
        /** Also a request already collected, or unknown. */
        data object Expired : Poll
        /** 429: polled too fast. */
        data object SlowDown : Poll
        /** A 5xx, a broken answer, no network: try again at the next interval. */
        data object Failed : Poll
    }

    /** What Settings shows. */
    sealed interface State {
        data object Idle : State
        data object Starting : State
        data class Waiting(val code: String, val url: String) : State
        /** Denied or expired, with Try again. */
        data class Ended(val message: String) : State
        data object Saved : State
    }

    fun startBody(name: String, date: LocalDate = LocalDate.now(), days: Int = 365, returnUrl: String? = RETURN_URL): String =
        buildJsonObject {
            put("name", name)
            put("description", "API key for $name, made $date")
            put("days", days)
            if (returnUrl != null) put("return_url", returnUrl)
        }.toString()

    fun pollBody(requestId: String): String = buildJsonObject { put("request_id", requestId) }.toString()

    private fun obj(body: String): JsonObject? = runCatching { Json.parseToJsonElement(body).jsonObject }.getOrNull()
    private fun JsonObject.text(key: String) = (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }

    /** Null for an older token generator (404/405) or a broken answer: then the prefilled form. */
    fun parseStarted(status: Int, body: String): Started? {
        if (status !in 200..299) return null
        val o = obj(body) ?: return null
        val url = o.text("approve_url") ?: return null
        if (!url.startsWith("https://") && !url.startsWith("http://")) return null
        return Started(
            requestId = o.text("request_id") ?: return null,
            userCode = formatUserCode(o.text("user_code") ?: return null),
            approveUrl = url,
            expiresIn = o["expires_in"]?.jsonPrimitive?.intOrNull ?: 600,
            interval = (o["interval"]?.jsonPrimitive?.intOrNull ?: 2).coerceIn(1, 60),
        )
    }

    fun formatUserCode(code: String): String {
        val clean = code.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' }
        return if (clean.length == 8) "${clean.take(4)}-${clean.drop(4)}" else clean
    }

    fun parsePoll(status: Int, body: String): Poll {
        if (status == 429) return Poll.SlowDown
        if (status != 200) return Poll.Failed
        val o = obj(body) ?: return Poll.Failed
        return when (o.text("status")) {
            "pending" -> Poll.Pending
            "denied" -> Poll.Denied
            "expired" -> Poll.Expired
            "approved" -> o.text("token")?.let { Poll.Approved(it) } ?: Poll.Failed
            else -> Poll.Failed
        }
    }

    /** The wait after a poll: the interval, doubled after a 429 (up to a minute), which stays the new pace. */
    fun nextInterval(interval: Int, answer: Poll): Int =
        if (answer == Poll.SlowDown) (interval.coerceAtLeast(1) * 2).coerceAtMost(60) else interval.coerceAtLeast(1)

    /** After a key arrives: Settings stays open only when the user opened it; opened for a missing key, it closes. */
    fun settingsStaysOpen(openedForMissingKey: Boolean) = !openedForMissingKey

    private val client = OkHttpClient.Builder().callTimeout(15, TimeUnit.SECONDS).build()

    private suspend fun post(url: String, body: String): Pair<Int, String>? = withContext(Dispatchers.IO) {
        runCatching {
            client.newCall(Request.Builder().url(url).post(body.toRequestBody("application/json".toMediaType())).build()).execute().use {
                it.code to (it.body?.string() ?: "")
            }
        }.getOrNull()
    }

    suspend fun start(base: String, name: String, returnUrl: String? = RETURN_URL): Started? {
        val (status, body) = post("$base/api/v1/key-requests", startBody(name, returnUrl = returnUrl)) ?: return null
        return parseStarted(status, body)
    }

    /** Polls every `interval` × [unitMs] until approved, denied or expired. */
    suspend fun wait(base: String, started: Started, unitMs: Long = 1000): Poll {
        var interval = started.interval
        val deadline = System.currentTimeMillis() + (started.expiresIn + 30) * unitMs
        while (true) {
            delay(interval * unitMs)
            val answer = if (System.currentTimeMillis() > deadline) Poll.Expired
            else post("$base/api/v1/key-requests/poll", pollBody(started.requestId))?.let { parsePoll(it.first, it.second) } ?: Poll.Failed
            if (answer is Poll.Approved || answer == Poll.Denied || answer == Poll.Expired) return answer
            interval = nextInterval(interval, answer)
        }
    }

    /**
     * The whole hand-off: start, open the approval page (or, when the token generator can't, the prefilled form),
     * wait, and hand an approved key to [save] — the same path a pasted key takes. Reports each [State].
     */
    suspend fun run(base: String, name: String, openUrl: (String) -> Unit, save: (String) -> Unit, state: (State) -> Unit, unitMs: Long = 1000) {
        state(State.Starting)
        val started = start(base, name)
        if (started == null) {
            state(State.Idle)
            openUrl(BlabladorApi.newKeyUrl(name))
            return
        }
        state(State.Waiting(started.userCode, started.approveUrl))
        openUrl(started.approveUrl)
        when (val answer = wait(base, started, unitMs)) {
            is Poll.Approved -> { save(answer.token); state(State.Saved) }
            Poll.Denied -> state(State.Ended("The request was denied in the browser."))
            else -> state(State.Ended("The request expired before it was approved."))
        }
    }
}
