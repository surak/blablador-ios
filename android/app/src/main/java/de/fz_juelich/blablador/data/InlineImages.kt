package de.fz_juelich.blablador.data

import java.util.Base64

/**
 * Pictures a model writes into its answer as Markdown, `![generated image](data:image/jpeg;base64,…)`: the image
 * models reached through chat (FLUX.2, Qwen-Image) answer that way, a few megabytes of base64 sent in pieces.
 * Shown as text, it froze the reply and could take the app down; it is cut out and kept as a picture instead.
 */
object InlineImages {
    private const val START = "]("
    private const val DATA = "data:image/"

    /** The text without its inline pictures, and the pictures. A picture still arriving stays in the text. */
    fun extract(text: String): Pair<String, List<ByteArray>> {
        if (!text.contains(DATA)) return text to emptyList()
        val out = StringBuilder()
        val images = mutableListOf<ByteArray>()
        var from = 0
        while (true) {
            val image = find(text, from) ?: break
            val end = text.indexOf(')', image.data)
            if (end < 0) break
            val comma = text.indexOf(',', image.data)
            val bytes = if (comma in image.data until end) decode(text.substring(comma + 1, end)) else null
            out.append(text, from, image.alt)
            if (bytes != null) images += bytes else out.append(text, image.alt, end + 1)
            from = end + 1
        }
        out.append(text, from, text.length)
        return (if (images.isEmpty()) text else out.toString().replace(Regex("\n{3,}"), "\n\n").trim()) to images
    }

    /** What can be shown while the answer streams: no complete picture, and nothing of one still arriving. */
    fun visible(text: String): String {
        if (!text.contains(DATA)) return text
        val clean = extract(text).first
        val partial = find(clean, 0) ?: return clean
        return clean.substring(0, partial.alt).trimEnd()
    }

    /** Whether a picture is on its way, so the reply can say so instead of looking stuck. */
    fun arriving(text: String): Boolean {
        val image = find(text, 0) ?: return false
        return text.indexOf(')', image.data) < 0
    }

    private class Found(val alt: Int, val data: Int)

    private fun find(text: String, from: Int): Found? {
        var at = from
        while (true) {
            val data = text.indexOf(DATA, at)
            if (data < 0) return null
            val alt = text.lastIndexOf("![", data)
            if (alt >= from && text.regionMatches(data - START.length, START, 0, START.length)) return Found(alt, data)
            at = data + DATA.length
        }
    }

    private fun decode(encoded: String): ByteArray? =
        runCatching { Base64.getMimeDecoder().decode(encoded.trim()) }.getOrNull()?.takeIf { it.size > 8 }
}
