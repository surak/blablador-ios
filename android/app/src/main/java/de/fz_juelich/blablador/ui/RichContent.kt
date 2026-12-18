package de.fz_juelich.blablador.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.SaveAlt
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import de.fz_juelich.blablador.data.WebViewNetwork
import java.util.UUID
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive

/** What a web block shows. */
enum class WebBlockKind {
    /** Markdown with inline or display maths (marked + KaTeX). */
    Markdown,
    /** A Mermaid diagram. */
    Mermaid,
    /** A complete HTML or SVG document written by the model. */
    Document,
}

/** Inline maths like $x^2$ or \(x\), but not prices like "$5 and $10". */
object MathDetection {
    private val parens = Regex("""\\\(.+?\\\)""")
    private val dollars = Regex("""(?<![\\$\w])\$(?![\s\d])[^$\n]+?(?<![\s\\])\$(?![\w$])""")
    fun hasInlineMath(text: String) = parens.containsMatchIn(text) || dollars.containsMatchIn(text)
}

/** Whether this phone's WebView can keep a document the model wrote offline; without it only the code is shown. */
fun canPreviewDocuments() = WebViewNetwork.canLock()

/**
 * The model's document behind the policy that keeps it offline. Its scripts are marked as the ones that may run, so a
 * `javascript:` address can't: in a frame that would start with a clean window.
 */
fun documentPage(policy: String, content: String): String {
    val nonce = UUID.randomUUID().toString()
    return policy.replace("%NONCE%", nonce) + markScripts(content, nonce)
}

private val rawText = setOf("script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "noscript")

/**
 * Marks the script elements of a page with a nonce: only real start tags, as a browser reads them, so "<script" in a
 * comment, an attribute or the text of a script, style or textarea stays as it was. The same on Apple.
 */
fun markScripts(html: String, nonce: String): String {
    val out = StringBuilder(html.length + 64)
    var i = 0
    while (i < html.length) {
        if (html.startsWith("<!--", i)) {
            val end = html.indexOf("-->", i + 4).let { if (it < 0) html.length else it + 3 }
            out.append(html, i, end); i = end; continue
        }
        if (html[i] != '<' || i + 1 >= html.length || !html[i + 1].isLetter()) { out.append(html[i]); i++; continue }
        var j = i + 1
        while (j < html.length && (html[j].isLetterOrDigit() || html[j] == '-')) j++
        val name = html.substring(i + 1, j).lowercase()
        // The end of the tag, past quoted attribute values.
        var k = j
        var quote: Char? = null
        while (k < html.length) {
            val c = html[k]
            if (quote != null) { if (c == quote) quote = null } else if (c == '"' || c == '\'') quote = c else if (c == '>') break
            k++
        }
        val end = minOf(k + 1, html.length)
        out.append(html, i, j)
        if (name == "script") out.append(" nonce=\"").append(nonce).append('"')
        out.append(html, j, end)
        i = end
        if (name in rawText) {
            // Only a real end tag ends it: </script followed by a space, / or >, not </scriptx.
            var close = html.length
            var from = i
            while (true) {
                val at = html.indexOf("</$name", from, ignoreCase = true)
                if (at < 0) break
                val next = at + 2 + name.length
                if (next >= html.length || html[next].isWhitespace() || html[next] == '/' || html[next] == '>') { close = at; break }
                from = at + 1
            }
            out.append(html, i, close); i = close
        }
    }
    return out.toString()
}

/** Where a document is served from: by the app itself, so it can come with a header. */
private const val DOCUMENT_URL = "https://document.invalid/"

/** A sandbox can only be set by a header: with it a document can't reach into a frame it made and use what is missing in its own. */
private const val DOCUMENT_SANDBOX = "sandbox allow-scripts allow-modals"

private fun Context.asset(name: String) = assets.open(name).use { it.readBytes().decodeToString() }

/** Keeps track of what the web view shows, so streaming text is pushed in with JavaScript instead of reloading. */
private class WebBlockState {
    var shown: String? = null
    var loaded = false
    var pageLoaded = false
    var pending: String? = null
    /** Read on the web view's own thread. */
    @Volatile var document = ""
}

private fun hex(color: Color) = String.format("#%06X", 0xFFFFFF and color.toArgb())

/**
 * Maths, diagrams and HTML previews in a web view sized to its content. The model writes what is shown, so nothing here
 * reaches the network: the libraries come with the app (shared/web). Links open in the browser, only http(s) and mailto;
 * the web view has no file access and keeps no storage.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun WebBlock(kind: WebBlockKind, content: String, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var height by remember { mutableIntStateOf(24) }
    val state = remember { WebBlockState() }
    var asked by remember { mutableStateOf<String?>(null) }
    val dark = isSystemInDarkTheme()
    val textColor = hex(MaterialTheme.colorScheme.onSurface)
    val fontSize = (MaterialTheme.typography.bodyLarge.fontSize.value).toInt().coerceAtLeast(12)

    fun run(view: WebView, text: String) {
        val json = JsonArray(listOf(JsonPrimitive(text))).toString()
        view.evaluateJavascript("render($json[0], '${if (kind == WebBlockKind.Mermaid) "mermaid" else "markdown"}')", null)
    }

    fun open(url: String) { runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } }

    asked?.let { url ->
        AlertDialog(
            onDismissRequest = { asked = null },
            title = { Text("Open this address in the browser?") },
            text = { Text(url.take(1_000)) },
            confirmButton = { TextButton(onClick = { asked = null; open(url) }) { Text("Open") } },
            dismissButton = { TextButton(onClick = { asked = null }) { Text("Cancel") } },
        )
    }

    AndroidView(
        modifier = modifier.fillMaxWidth().height(height.dp),
        factory = { ctx ->
            WebView(ctx).apply {
                settings.javaScriptEnabled = true
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                settings.domStorageEnabled = false
                settings.databaseEnabled = false
                // A document comes from shouldInterceptRequest, which this would stop too; there every other request is refused.
                settings.blockNetworkLoads = kind != WebBlockKind.Document
                if (canPreviewDocuments()) WebViewCompat.addDocumentStartJavaScript(this, WebViewNetwork.NO_PEERS, setOf("*"))
                setBackgroundColor(if (kind == WebBlockKind.Document) android.graphics.Color.WHITE else android.graphics.Color.TRANSPARENT)
                isVerticalScrollBarEnabled = kind == WebBlockKind.Document
                val main = Handler(Looper.getMainLooper())
                addJavascriptInterface(object {
                    @JavascriptInterface
                    fun size(value: Double) { if (value > 0) main.post { height = value.toInt().coerceAtMost(4_000) } }
                }, "Bridge")
                webViewClient = object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                        // Only the page itself loads in place. Links open in the browser after a tap, and a document's are
                        // shown first: its scripts can turn any tap into a link that carries what the document knows.
                        val url = request.url.toString()
                        if (isSafeLink(url) && request.hasGesture()) { if (kind == WebBlockKind.Document) asked = url else open(url) }
                        return true
                    }

                    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
                        if (kind == WebBlockKind.Document && request.isForMainFrame && request.url.toString() == DOCUMENT_URL)
                            WebResourceResponse("text/html", "utf-8", 200, "OK", mapOf("Content-Security-Policy" to DOCUMENT_SANDBOX, "Cache-Control" to "no-store"),
                                documentPage(view.context.asset("document.html"), state.document).byteInputStream())
                        else if (request.url.scheme?.lowercase() in setOf("data", "blob", "about")) null
                        else WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), "".byteInputStream())

                    override fun onPageFinished(view: WebView, url: String?) {
                        state.pageLoaded = true
                        if (kind == WebBlockKind.Document) {
                            view.evaluateJavascript("new ResizeObserver(() => Bridge.size(Math.ceil(document.documentElement.scrollHeight))).observe(document.documentElement);", null)
                        } else state.pending?.let { state.pending = null; run(view, it) }
                    }
                }
            }
        },
        update = { view ->
            if (content == state.shown) return@AndroidView
            state.shown = content
            when {
                kind == WebBlockKind.Document -> {
                    state.pageLoaded = false
                    state.document = content
                    WebViewNetwork.limit { view.loadUrl(DOCUMENT_URL) }
                }
                !state.loaded -> {
                    state.loaded = true
                    state.pending = content
                    val nonce = UUID.randomUUID().toString()
                    val libraries = if (kind == WebBlockKind.Mermaid) listOf("mermaid.min.js")
                        else listOf("katex.min.js", "auto-render.min.js", "marked.min.js", "purify.min.js")
                    val scripts = libraries.joinToString("\n") { "<script nonce=\"$nonce\">${view.context.asset(it)}</script>" }
                    val style = if (kind == WebBlockKind.Markdown) "<style>${view.context.asset("katex.min.css")}</style>\n" else ""
                    val template = view.context.asset("webblock.html")
                        .replace("%NONCE%", nonce)
                        .replace("%FONT%", fontSize.toString())
                        .replace("%COLOR%", textColor)
                        .replace("%LINK%", hex(Brand.blue))
                        .replace("%SCHEME%", if (dark) "dark" else "light")
                        .replace("%SCRIPTS%", style + scripts)
                    WebViewNetwork.limit { view.loadDataWithBaseURL(null, template, "text/html", "utf-8", null) }
                }
                state.pageLoaded -> run(view, content)
                else -> state.pending = content
            }
        },
    )
}

/** A fenced block the model wrote as HTML, SVG or Mermaid: shown rendered, with the code a tap away. */
@Composable
fun ArtifactBlock(language: String, code: String) {
    var showCode by remember { mutableStateOf(false) }
    val kind = if (language == "mermaid") WebBlockKind.Mermaid else WebBlockKind.Document
    // A diagram renders offline from the bundled script like Markdown; only a document needs the locks.
    val previews = kind != WebBlockKind.Document || canPreviewDocuments()
    val document = if (language == "svg" && !code.contains("<html", ignoreCase = true))
        "<!doctype html><html><head><meta name=viewport content='width=device-width'><style>body{margin:0}svg{max-width:100%;height:auto}</style></head><body>$code</body></html>"
    else code
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceVariant)) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            if (previews) {
                FilterChip(selected = !showCode, onClick = { showCode = false }, label = { Text("Preview") })
                androidx.compose.foundation.layout.Spacer(Modifier.padding(4.dp))
            }
            FilterChip(selected = showCode || !previews, onClick = { showCode = true }, label = { Text("Code") })
            androidx.compose.foundation.layout.Spacer(Modifier.weight(1f))
            CodeActions(language, code)
        }
        if (showCode || !previews) {
            Text(code, fontFamily = FontFamily.Monospace, fontSize = 13.sp,
                modifier = Modifier.horizontalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, bottom = 12.dp))
        } else {
            WebBlock(kind, if (kind == WebBlockKind.Mermaid) code else document,
                Modifier.padding(8.dp).heightIn(max = 600.dp).clip(RoundedCornerShape(8.dp)))
        }
    }
}

/** Copy and save buttons for a code block. */
@Composable
fun CodeActions(language: String, code: String) {
    val clipboard = LocalClipboardManager.current
    val context = LocalContext.current
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) runCatching { context.contentResolver.openOutputStream(uri)?.use { it.write(code.toByteArray()) } }
    }
    Row {
        IconButton(onClick = { clipboard.setText(AnnotatedString(code)) }) { Icon(Icons.Outlined.ContentCopy, "Copy code", Modifier.padding(2.dp)) }
        IconButton(onClick = { saver.launch("snippet.${CodeFile.fileExtension(language)}") }) { Icon(Icons.Outlined.SaveAlt, "Save as a file", Modifier.padding(2.dp)) }
    }
}

object CodeFile {
    fun fileExtension(language: String): String {
        val name = language.lowercase().trim()
        val known = mapOf("python" to "py", "py" to "py", "javascript" to "js", "js" to "js", "typescript" to "ts", "ts" to "ts", "swift" to "swift",
            "kotlin" to "kt", "java" to "java", "c" to "c", "cpp" to "cpp", "c++" to "cpp", "csharp" to "cs", "go" to "go", "rust" to "rs",
            "ruby" to "rb", "php" to "php", "html" to "html", "css" to "css", "svg" to "svg", "json" to "json", "yaml" to "yaml", "yml" to "yaml",
            "toml" to "toml", "xml" to "xml", "sql" to "sql", "bash" to "sh", "sh" to "sh", "zsh" to "sh", "shell" to "sh", "markdown" to "md",
            "md" to "md", "r" to "r", "julia" to "jl", "latex" to "tex", "tex" to "tex", "mermaid" to "mmd", "dockerfile" to "Dockerfile")
        return known[name] ?: if (name.isEmpty() || name.length > 10) "txt" else name
    }
}
