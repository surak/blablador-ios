package de.fz_juelich.blablador.data

import com.tom_roush.pdfbox.pdmodel.PDDocument
import com.tom_roush.pdfbox.text.PDFTextStripper
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import java.util.concurrent.TimeUnit

/** Fetches a web page (or PDF) and reduces it to readable text, for the read_page tool. */
object WebPage {
    /** Characters of page text handed to the model. */
    const val MAX_CHARACTERS = 24_000
    /** The most of a page (or export) read into memory; a bigger one is refused. */
    const val MAX_BYTES = 3_000_000

    data class Page(val title: String, val url: String, val text: String)

    class PageException(message: String) : Exception(message)

    /** Refuses local addresses, so a page or prompt can't make the app read from the user's own network. Only https. */
    fun isPublic(address: String): Boolean {
        val url = address.toHttpUrlOrNull() ?: return false
        return url.isHttps && PublicNet.isPublicHost(url.host)
    }

    /** Most redirects followed; each is checked before it is requested. */
    private const val MAX_REDIRECTS = 5

    /** Pages: names looked up by [PublicNet.PublicDns], no proxy (it would look names up itself), redirects by hand. */
    private val client by lazy {
        BlabladorApi.client.newBuilder().callTimeout(30, TimeUnit.SECONDS)
            .dns(PublicNet.PublicDns).proxy(java.net.Proxy.NO_PROXY)
            .followRedirects(false).followSslRedirects(false)
            .build()
    }

    /** GETs a public https address, checking every redirect before following it. */
    private suspend fun fetch(start: String): okhttp3.Response {
        var url = start.toHttpUrlOrNull() ?: throw PageException("Only public http(s) pages can be read.")
        repeat(MAX_REDIRECTS + 1) {
            if (!isPublic(url.toString())) throw PageException("Only public https pages can be read; ${url.host} is not one.")
            val request = Request.Builder().url(url)
                .header("User-Agent", "Mozilla/5.0 (compatible; Blablador)")
                .header("Accept", "text/html,application/xhtml+xml,application/pdf,text/plain;q=0.9,*/*;q=0.5")
                .build()
            val response = client.newCall(request).await()
            if (!response.isRedirect) return response
            val next = response.header("Location")?.let { url.resolve(it) }
            response.close()
            url = next ?: throw PageException("A redirect without a destination.")
        }
        throw PageException("Too many redirects.")
    }

    suspend fun read(address: String): Page = withContext(Dispatchers.IO) {
        GoogleDocs.link(address.trim())?.let { return@withContext GoogleDocs.read(it, address.trim()) }
        var url = address.trim()
        if (url.startsWith("http://", ignoreCase = true)) url = "https://" + url.substring(7)
        if (!url.startsWith("https://", ignoreCase = true) || !isPublic(url)) throw PageException("Only public http(s) pages can be read.")
        fetch(url).use { response ->
            val final = response.request.url.toString()
            if (!response.isSuccessful) throw BlabladorException(response.code, "The page could not be loaded.")
            val type = response.header("Content-Type").orEmpty().lowercase()
            val (data, cut) = response.body!!.byteStream().use { it.readBounded(MAX_BYTES) }
            if (cut) throw PageException("This page is over ${MAX_BYTES / 1_000_000} MB and was not read.")
            val name = final.substringBefore('?').trimEnd('/').substringAfterLast('/').ifEmpty { final }
            if (type.startsWith("application/pdf") || (data.size > 4 && String(data, 0, 4) == "%PDF")) {
                val text = PDDocument.load(data).use { PDFTextStripper().getText(it) }.trim()
                return@use Page(name, final, text.take(MAX_CHARACTERS))
            }
            if (type.isNotEmpty() && !(type.startsWith("text/") || "html" in type || "xml" in type || "json" in type)) {
                throw PageException("This link is not a web page or PDF (${type.substringBefore(';')}).")
            }
            val html = data.decodeToString()
            if ("html" !in type && !html.contains("<html", ignoreCase = true)) return@use Page(name, final, html.take(MAX_CHARACTERS))
            Page(title(html) ?: response.request.url.host, final, readableText(html).take(MAX_CHARACTERS))
        }
    }

    fun title(html: String): String? {
        val match = Regex("<title[^>]*>([\\s\\S]*?)</title>", RegexOption.IGNORE_CASE).find(html) ?: return null
        return decodeEntities(match.groupValues[1].replace(Regex("<[^>]+>"), "")).trim().ifEmpty { null }
    }

    private fun Regex.replaceIn(text: String, with: String) = replace(text, with)
    private fun ci(pattern: String) = Regex(pattern, RegexOption.IGNORE_CASE)

    /**
     * The page's main text: the <article> or <main> element when there is one, without scripts, menus and footers;
     * headings, list items and paragraphs kept on their own lines.
     */
    fun readableText(html: String): String {
        var body = html
        for (tag in listOf("article", "main")) {
            val match = ci("<$tag[\\s>][\\s\\S]*</$tag>").find(html)
            if (match != null && match.value.length > 500) { body = match.value; break }
        }
        for (tag in listOf("script", "style", "noscript", "svg", "nav", "footer", "header", "aside", "form", "template", "iframe")) {
            body = ci("<$tag[\\s>][\\s\\S]*?</$tag>").replaceIn(body, " ")
        }
        body = Regex("<!--[\\s\\S]*?-->").replaceIn(body, " ")
        body = ci("<h[1-6][^>]*>").replaceIn(body, "\n\n## ")
        body = ci("<li[^>]*>").replaceIn(body, "\n- ")
        body = ci("<(br|/p|/div|/h[1-6]|/tr|/li|/section|/table|p|div|tr)[^>]*>").replaceIn(body, "\n")
        body = ci("<(td|th)[^>]*>").replaceIn(body, " | ")
        body = Regex("<[^>]+>").replaceIn(body, "")
        body = decodeEntities(body)
        val lines = body.split("\n").map { Regex("[ \\t\\u00A0]+").replace(it, " ").trim() }
        val result = mutableListOf<String>()
        for (line in lines) {
            if (line.isEmpty() && (result.isEmpty() || result.last().isEmpty())) continue
            // A list marker whose text ended up on a later line: join them.
            if (line.isNotEmpty() && result.isNotEmpty()) {
                val last = result.lastIndex
                val previous = if (result[last].isEmpty() && last > 0) last - 1 else last
                if (result[previous] == "-" || result[previous] == "##") {
                    result[previous] = result[previous] + " " + line
                    while (result.size > previous + 1) result.removeAt(result.lastIndex)
                    continue
                }
            }
            result += line
        }
        return result.joinToString("\n").trim()
    }

    fun decodeEntities(text: String): String {
        var result = text
        for ((entity, character) in listOf("&nbsp;" to " ", "&amp;" to "&", "&lt;" to "<", "&gt;" to ">", "&quot;" to "\"", "&#39;" to "'",
            "&apos;" to "'", "&mdash;" to "—", "&ndash;" to "–", "&hellip;" to "…", "&rsquo;" to "’", "&lsquo;" to "‘", "&rdquo;" to "”", "&ldquo;" to "“")) {
            result = result.replace(entity, character)
        }
        return Regex("&#(x?)([0-9a-fA-F]+);").replace(result) { match ->
            val code = match.groupValues[2].toIntOrNull(if (match.groupValues[1] == "x") 16 else 10)
            if (code != null && Character.isValidCodePoint(code)) String(Character.toChars(code)) else match.value
        }
    }
}

/**
 * Reads at most [limit] bytes from a response body and says whether it was cut off, so a huge answer is
 * never held whole in memory. Shared with the Google export and voice download readers.
 */
internal fun java.io.InputStream.readBounded(limit: Int): Pair<ByteArray, Boolean> {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(16_384)
    while (out.size() <= limit) {
        val n = read(buffer, 0, minOf(buffer.size, limit + 1 - out.size()))
        if (n < 0) return out.toByteArray() to false
        out.write(buffer, 0, n)
    }
    return out.toByteArray().copyOf(limit) to true
}
