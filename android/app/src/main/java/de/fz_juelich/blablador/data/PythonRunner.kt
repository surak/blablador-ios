package de.fz_juelich.blablador.data

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.webkit.JavascriptInterface
import android.webkit.WebSettings
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.util.UUID
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * Runs Python on the device with Pyodide (CPython compiled to WebAssembly) in a hidden WebView, for the
 * run_python tool. The browser sandbox keeps code away from the user's files and apps; matplotlib figures
 * come back as PNG images.
 */
class PythonRunner(context: Context) {
    data class Result(val output: String, val value: String?, val error: String?, val images: List<ByteArray>,
                      val files: List<Pair<String, ByteArray>> = emptyList())

    companion object {
        /** Longest run, including the first download of Pyodide and packages. */
        const val TIMEOUT_MS = 600_000L

        const val SYSTEM_PROMPT = "You can run Python with run_python for calculations, data analysis and plots; use it instead of computing by hand. Files the user attached are in /data: data files (CSV, Excel, JSON…) as they are, PDFs and other documents as .txt text. Figures you create with matplotlib are shown to the user automatically, so don't save them to files or include image links. Documents you save (PowerPoint, Word, Excel, PDF, CSV…) in the current folder or /out are given to the user as attachments, so say their name rather than a path; files stay in the folder for later runs in this session but variables don't; python-pptx, python-docx, openpyxl and xlsxwriter are installed when imported. The code has no internet access, except to install packages with micropip."

        private val PAGE = """
<body><script nonce="%NONCE%">
let pyodideReady = null;
const handedBack = {};
// python-pptx adds a notes master for speaker notes but never lists it in presentation.xml; PowerPoint shrugs,
// Keynote calls the whole file invalid. Saving adds the missing <p:notesMasterIdLst>.
const pptxFix = `
import pptx.presentation
if not getattr(pptx.presentation.Presentation, "_blablador_fixed", False):
    from pptx.oxml.ns import qn
    from lxml import etree
    _save = pptx.presentation.Presentation.save
    def _fixed_save(self, file):
        pres = self.part._element
        if pres.find(qn("p:notesMasterIdLst")) is None:
            rid = next((r.rId for r in self.part.rels.values() if r.reltype.endswith("/notesMaster")), None)
            if rid:
                lst = etree.Element(qn("p:notesMasterIdLst"))
                etree.SubElement(lst, qn("p:notesMasterId"), {qn("r:id"): rid})
                pres.find(qn("p:sldMasterIdLst")).addnext(lst)
        return _save(self, file)
    pptx.presentation.Presentation.save = _fixed_save
    pptx.presentation.Presentation._blablador_fixed = True
`;
// Models name cells L, r, N, dx, dt…: Numbers and LibreOffice take them, Microsoft Excel says the workbook is
// damaged and drops them with every formula using them, because a name may not read as a cell, a column (DX),
// R1C1 (r, c) or a function (N). Every workbook handed back is fixed in the file itself, whichever library wrote it
// (openpyxl, xlsxwriter, pandas): names of at most three letters (plus digits) become name_v in workbook.xml and
// in every formula of the sheets and charts; cell references like L$3 and text in quotes stay. (No backslashes:
// this text passes through a Swift and a JavaScript string.)
const xlsxFix = `
def _blablador_fix_xlsx(path):
    import zipfile, re, io
    try:
        with zipfile.ZipFile(path) as src:
            parts = {i.filename: src.read(i.filename) for i in src.infolist()}
            infos = src.infolist()
        book = parts["xl/workbook.xml"].decode("utf-8")
        names = re.findall('<definedName[^>]* name="([^"]+)"', book)
        taken = {n.lower() for n in names}
        mapping = {}
        for n in dict.fromkeys(names):
            if re.fullmatch("[A-Za-z]{1,3}[0-9]*", n) or re.fullmatch("[RrCc][0-9]*([Cc][0-9]*)?", n):
                new = n + "_v"
                while new.lower() in taken:
                    new += "_"
                taken.add(new.lower())
                mapping[n] = new
        if not mapping:
            return
        def formula(text):
            bits = re.split('(&quot;.*?&quot;|"[^"]*")', text)
            for i in range(0, len(bits), 2):
                for old, new in mapping.items():
                    bits[i] = re.sub("(?<![A-Za-z0-9_.!$:'])" + old + "(?![A-Za-z0-9_(!$:])", new, bits[i], flags=re.I)
            return "".join(bits)
        def formulas(xml):
            return re.sub("(<(?:c:)?f(?: [^>]*)?>)([^<]*)(</(?:c:)?f>)", lambda m: m.group(1) + formula(m.group(2)) + m.group(3), xml)
        book = re.sub('(<definedName[^>]* name=")([^"]+)(")', lambda m: m.group(1) + mapping.get(m.group(2), m.group(2)) + m.group(3), book)
        book = re.sub("(<definedName[^>]*>)([^<]*)(</definedName>)", lambda m: m.group(1) + formula(m.group(2)) + m.group(3), book)
        parts["xl/workbook.xml"] = book.encode("utf-8")
        for name in parts:
            if re.match("xl/(worksheets|charts)/[^/]+[.]xml$", name):
                parts[name] = formulas(parts[name].decode("utf-8")).encode("utf-8")
        out = io.BytesIO()
        with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
            for i in infos:
                dst.writestr(i, parts[i.filename])
        with open(path, "wb") as f:
            f.write(out.getvalue())
    except Exception as e:
        print("Note: could not check the workbook's names:", e)
`;
function boot() {
  if (!pyodideReady) {
    pyodideReady = loadPyodide({ indexURL: pyodideURL }).then(py => {
      py.runPython(xlsxFix);
      py.runPython("import os, warnings; os.environ['MPLBACKEND'] = 'AGG'; warnings.filterwarnings('ignore', message='The NumPy module was reloaded')");
      return py;
    });
    pyodideReady.catch(() => { pyodideReady = null; });
  }
  return pyodideReady;
}
async function runPython(code, files) {
  const py = await boot();
  let out = '';
  const append = s => { if (out.length < 200000) out += s + '\n'; };
  py.setStdout({ batched: append });
  py.setStderr({ batched: append });
  try { py.FS.mkdirTree('/data'); } catch (e) {}
  for (const [name, base64] of Object.entries(files || {})) {
    try { py.FS.writeFile('/data/' + name, Uint8Array.from(atob(base64), c => c.charCodeAt(0))); } catch (e) {}
  }
  let error = null, result = null, images = [], saved = [];
  try { py.FS.mkdirTree('/out'); } catch (e) {}
  // Where models save: the current folder, /out, /tmp, /mnt/data (and one level of folders below them).
  const listing = () => {
    const found = {};
    const walk = (dir, depth) => {
      let names = [];
      try { names = py.FS.readdir(dir); } catch (e) { return; }
      for (const name of names) {
        if (name === '.' || name === '..') continue;
        const path = dir.replace(/\/$/, '') + '/' + name;
        try {
          const stat = py.FS.stat(path);
          if (py.FS.isFile(stat.mode)) found[path] = stat.mtime.getTime() + ':' + stat.size;
          else if (py.FS.isDir(stat.mode) && depth > 0) walk(path, depth - 1);
        } catch (e) {}
      }
    };
    for (const dir of new Set([py.FS.cwd(), '/out', '/tmp', '/mnt/data'])) walk(dir, 1);
    return found;
  };
  const before = listing();
  const globals = py.toPy({});
  try {
    await py.loadPackagesFromImports(code, { messageCallback: () => {} });
    // Office formats aren't bundled with Pyodide; they come from PyPI on first use.
    const wanted = [];
    if (/read_excel|to_excel|openpyxl|\.xlsx/.test(code)) wanted.push('openpyxl');
    if (/^\s*(from|import)\s+pptx\b/m.test(code)) wanted.push('python-pptx');
    if (/^\s*(from|import)\s+docx\b/m.test(code)) wanted.push('python-docx');
    if (/^\s*(from|import)\s+xlsxwriter\b/m.test(code)) wanted.push('xlsxwriter');
    if (wanted.length) await installOffice(py, wanted);
    out = ''; // installing prints "Loading …" lines that aren't the code's output
    if (wanted.includes('python-pptx')) py.runPython(pptxFix);
    const value = await py.runPythonAsync(code, { globals });
    if (value !== undefined && value !== null) {
      result = String(value);
      if (value.destroy) value.destroy();
    }
  } catch (e) {
    error = String(e.message || e);
  }
  try {
    const figures = py.runPython(`
import sys
_figures = []
if 'matplotlib.pyplot' in sys.modules:
    import io, base64
    import matplotlib.pyplot as plt
    for _number in plt.get_fignums():
        _buffer = io.BytesIO()
        plt.figure(_number).savefig(_buffer, format='png', dpi=144, bbox_inches='tight')
        _figures.append(base64.b64encode(_buffer.getvalue()).decode())
    plt.close('all')
_figures
`);
    images = figures.toJs();
    figures.destroy();
  } catch (e) {}
  globals.destroy();
  // Files stay for later runs (a model often writes a helper module or figures first); documents that are new or
  // changed since they were last handed back go to the user. Scratch images and code stay behind.
  const after = listing();
  let total = 0;
  for (let [path, stamp] of Object.entries(after)) {
    if (before[path] === stamp || handedBack[path] === stamp || saved.length >= 10) continue;
    if (!/\.(pptx|docx|xlsx|pdf|csv|tsv|zip|svg|ply|stl|obj)$/i.test(path)) continue;
    // A model checking its work saves tmp.pptx or test.pptx first; those aren't for the user.
    if (/^(tmp|temp|test|scratch|draft|_)/i.test(path.split('/').pop())) continue;
    try {
      if (/\.xlsx$/i.test(path)) {
        const fix = py.globals.get('_blablador_fix_xlsx');
        fix(path); fix.destroy();
        const stat = py.FS.stat(path);
        stamp = stat.mtime.getTime() + ':' + stat.size;
      }
      const bytes = py.FS.readFile(path);
      if (bytes.length > 50 * 1024 * 1024 || total + bytes.length > 100 * 1024 * 1024) continue;
      total += bytes.length;
      let binary = '';
      for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
      saved.push({ name: path.split('/').pop(), data: btoa(binary) });
      handedBack[path] = stamp;
    } catch (e) {}
  }
  return JSON.stringify({ out, error, result, images, files: saved });
}
function start(id, code, files) {
  runPython(code, files)
    .then(json => Bridge.done(id, json))
    .catch(e => Bridge.done(id, JSON.stringify({ out: '', error: String(e.message || e), result: null, images: [], files: [] })));
}
boot();
</script></body></html>
"""
    }

    private val appContext = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private var webView: WebView? = null
    private val runs = ConcurrentHashMap<Int, CompletableDeferred<String>>()
    private val nextId = AtomicInteger(1)

    /** Answers from the page, one per run. */
    private inner class Bridge {
        @JavascriptInterface
        fun done(id: Int, json: String) { runs.remove(id)?.complete(json) }
    }

    /** The chat whose Python session the page holds: each chat gets its own, so files and imports don't leak. */
    private var session: String? = null
    private val lock = kotlinx.coroutines.sync.Mutex()

    /** Runs code with the given files placed in /data, in the chat's own session. Cancelling stops the code. */
    suspend fun run(code: String, files: Map<String, ByteArray> = emptyMap(), session: String? = null): Result = lock.withLock {
        // Without these the page can't be kept to Pyodide and PyPI: model code could reach any host.
        if (!WebViewNetwork.canLock()) throw IllegalStateException("Python needs a newer Android System WebView; update it from the Play Store.")
        val limited = CompletableDeferred<Unit>()
        withContext(Dispatchers.Main) { WebViewNetwork.limit { limited.complete(Unit) } }
        limited.await()
        return@withLock runLocked(code, files, session)
    }

    private suspend fun runLocked(code: String, files: Map<String, ByteArray>, session: String?): Result {
        if (session != this.session) {
            withContext(Dispatchers.Main) { reset() }
            this.session = session
        }
        val id = nextId.getAndIncrement()
        val answer = CompletableDeferred<String>()
        runs[id] = answer
        val args = BlabladorApi.json.encodeToString(JsonArray.serializer(), JsonArray(listOf(
            kotlinx.serialization.json.JsonPrimitive(code),
            buildJsonObject { files.forEach { (name, bytes) -> put(name, Base64.encodeToString(bytes, Base64.NO_WRAP)) } },
        )))
        // One deadline for loading the page and running the code; a page that never loads ends like a runaway run.
        val json = try {
            withTimeout(TIMEOUT_MS) {
                withContext(Dispatchers.Main) {
                    // The script runs once pyodide.js and start() exist.
                    val view = webView()
                    pageLoaded.await()
                    if (webView === view) view.evaluateJavascript("(function wait(){ if (typeof start === 'function') { const a = $args; start($id, a[0], a[1]); } else setTimeout(wait, 100); })();", null)
                }
                answer.await()
            }
        } catch (e: TimeoutCancellationException) {
            runs.remove(id)
            // A runaway loop blocks the page; start over with a fresh one next time.
            withContext(Dispatchers.Main + kotlinx.coroutines.NonCancellable) { reset() }
            throw IllegalStateException("The code ran too long and was stopped. Try a simpler approach.")
        } catch (e: kotlinx.coroutines.CancellationException) {
            // Stop: the page is still busy with the code, so it goes.
            runs.remove(id)
            withContext(Dispatchers.Main + kotlinx.coroutines.NonCancellable) { reset() }
            throw e
        }
        val result = BlabladorApi.json.parseToJsonElement(json).jsonObject
        val images = (result["images"] as? JsonArray).orEmpty().mapNotNull {
            runCatching { Base64.decode(it.jsonPrimitive.content, Base64.DEFAULT) }.getOrNull()
        }
        val saved = (result["files"] as? JsonArray).orEmpty().mapNotNull { file ->
            runCatching {
                val o = file.jsonObject
                o["name"]!!.jsonPrimitive.content to Base64.decode(o["data"]!!.jsonPrimitive.content, Base64.DEFAULT)
            }.getOrNull()
        }
        return Result(
            output = result["out"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            value = result["result"]?.jsonPrimitive?.contentOrNull,
            error = result["error"]?.jsonPrimitive?.contentOrNull,
            images = images,
            files = saved,
        )
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun webView(): WebView = webView ?: WebView(appContext).also { view ->
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true // lets Pyodide cache its packages
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }
        view.addJavascriptInterface(Bridge(), "Bridge")
        val finished = CompletableDeferred<Unit>()
        pageLoaded = finished
        // Only the page itself loads: an address the code goes to could carry what it knows.
        view.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true
            // The page's policy can be got round with its own nonce, which the code can read: nothing outside
            // Pyodide's folder and PyPI loads, whatever the policy lets through.
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): android.webkit.WebResourceResponse? {
                val url = request.url.toString()
                // The page itself comes as data: under its own address.
                if (url.startsWith("data:") || url.startsWith("blob:") || url.startsWith("https://blablador.local/")) return null
                // The web view itself connects nowhere (WebViewNetwork): the app fetches what the page may load.
                if (request.method == "GET" && reachable.any { url.startsWith(it) }) return fetch(request)
                return refused()
            }
            override fun onPageFinished(view: WebView, url: String?) { finished.complete(Unit) }
        }
        WebViewCompat.addDocumentStartJavaScript(view, WebViewNetwork.NO_PEERS, setOf("*"))
        val head = appContext.assets.open("python-head.html").use { it.readBytes().decodeToString() }
        reachable = listOfNotNull(Regex("const pyodideURL = '([^']+)'").find(head)?.groupValues?.get(1)) +
            listOf("https://pypi.org/", "https://files.pythonhosted.org/")
        val page = (head + PAGE).replace("%NONCE%", UUID.randomUUID().toString())
        webView = view
        // run() has set the dead proxy already.
        view.loadDataWithBaseURL("https://blablador.local/", page, "text/html", "utf-8", null)
    }

    private var pageLoaded = CompletableDeferred<Unit>()

    /** Pyodide's files and packages, kept between runs: the web view's own cache is out of the way. */
    private val client by lazy {
        okhttp3.OkHttpClient.Builder()
            .cache(okhttp3.Cache(java.io.File(appContext.cacheDir, "pyodide"), 400L * 1024 * 1024))
            .callTimeout(java.time.Duration.ofMinutes(5))
            // Each hop is checked before it is asked for (fetch), never after.
            .followRedirects(false).followSslRedirects(false)
            .build()
    }

    private fun refused() = android.webkit.WebResourceResponse("text/plain", "utf-8", 403, "Forbidden", emptyMap(), java.io.ByteArrayInputStream(ByteArray(0)))

    /** Fetches a file the page may load; one that is redirected elsewhere isn't handed over. On the web view's IO thread. */
    private fun fetch(request: WebResourceRequest): android.webkit.WebResourceResponse {
        val headers = request.requestHeaders.filterKeys { it.lowercase() in setOf("accept", "range") }
        val call = okhttp3.Request.Builder().url(request.url.toString()).apply { headers.forEach { (k, v) -> header(k, v) } }.build()
        var next = call
        var response: okhttp3.Response? = null
        for (hop in 0..5) {
            if (next.url.scheme != "https" || reachable.none { next.url.toString().startsWith(it) }) break
            val got = runCatching { client.newCall(next).execute() }.getOrNull() ?: break
            if (!got.isRedirect) { response = got; break }
            val to = got.header("Location")?.let { got.request.url.resolve(it) }
            got.close()
            next = next.newBuilder().url(to ?: break).build()
        }
        if (response == null) return refused()
        if (reachable.none { response.request.url.toString().startsWith(it) }) { response.close(); return refused() }
        val body = response.body ?: run { response.close(); return refused() }
        val type = body.contentType()
        val out = response.headers.names().associateWith { response.header(it).orEmpty() }
            .filterKeys { it.lowercase() !in setOf("set-cookie", "content-encoding", "content-length", "transfer-encoding", "content-type") }
        return android.webkit.WebResourceResponse(
            // WebAssembly compiles only as application/wasm, whatever the server or its cache said.
            if (response.request.url.encodedPath.endsWith(".wasm")) "application/wasm" else type?.let { "${it.type}/${it.subtype}" } ?: "application/octet-stream",
            type?.charset()?.name(),
            response.code, response.message.ifEmpty { "OK" }, out, body.byteStream(),
        )
    }

    /** What the page may load: Pyodide's folder, as python-head.html names it, and PyPI. */
    @Volatile private var reachable = emptyList<String>()

    private fun reset() {
        webView?.destroy()
        webView = null
        runs.values.forEach { it.completeExceptionally(IllegalStateException("Python was restarted.")) }
        runs.clear()
    }
}

/** Data files attached to a chat (CSV, Excel, JSON…), kept encrypted and handed to Python as real files in /data. */
object DataFiles {
    val EXTENSIONS = setOf("csv", "tsv", "json", "jsonl", "xlsx", "xls", "parquet", "txt", "xml", "yaml", "yml", "dat", "npy", "npz")
    private val BINARY = setOf("xlsx", "xls", "parquet", "npy", "npz")
    const val MAX_SIZE = 25 * 1024 * 1024
    private const val PREVIEW_LINES = 40

    /** For the file picker. */
    val MIME_TYPES = arrayOf(
        "text/csv", "text/comma-separated-values", "text/tab-separated-values", "application/json", "text/plain",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "application/vnd.ms-excel",
        "application/xml", "text/xml", "application/x-yaml", "application/octet-stream",
    )

    /** A file name without emoji or symbols: letters, digits, spaces and -_. kept, the extension lowercased. */
    fun safeName(name: String): String {
        val dot = name.lastIndexOf('.')
        val ext = if (dot > 0) name.substring(dot + 1).filter { it.code < 128 && it.isLetterOrDigit() } else ""
        val base = if (dot > 0 && ext.isNotEmpty()) name.substring(0, dot) else name
        val kept = StringBuilder()
        var i = 0
        while (i < base.length) {
            val cp = base.codePointAt(i)
            val emoji = Character.getType(cp) == Character.OTHER_SYMBOL.toInt() || Character.isSupplementaryCodePoint(cp) && !Character.isLetterOrDigit(cp)
            kept.append(if ((Character.isLetterOrDigit(cp) && !emoji) || "-_.".indexOf(cp.toChar()) >= 0) String(Character.toChars(cp)) else " ")
            i += Character.charCount(cp)
        }
        var clean = kept.toString().split(" ").filter { it.isNotEmpty() }.joinToString(" ").trim(' ', '.', '_', '-')
        if (clean.isEmpty()) clean = "file"
        clean = clean.take(100)
        return if (ext.isEmpty()) clean else clean + "." + ext.lowercase()
    }

    fun supports(name: String) = name.substringAfterLast('.', "").lowercase() in EXTENSIONS

    /** The description the model sees: where the file is, its size and the first lines of text formats. */
    fun describe(name: String, bytes: ByteArray): String {
        var text = "Data file $name (${size(bytes.size.toLong())}), available to run_python as /data/$name."
        if (name.substringAfterLast('.', "").lowercase() in BINARY) {
            text += " Binary file; read it with Python (for Excel: pandas.read_excel)."
        } else {
            val lines = bytes.decodeToString().split("\n")
            text += " ${lines.size} lines; the first ${minOf(lines.size, PREVIEW_LINES)}:\n" + lines.take(PREVIEW_LINES).joinToString("\n") { it.take(500) }
        }
        return text
    }

    private fun size(bytes: Long): String = when {
        bytes < 1000 -> "$bytes bytes"
        bytes < 1_000_000 -> "${(bytes + 500) / 1000} KB"
        else -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / 1_000_000.0)
    }

    /** Stores the file encrypted and returns it as a document attachment. */
    fun attach(context: Context, name: String, bytes: ByteArray): DocumentAttachment {
        require(bytes.size <= MAX_SIZE) { "Data files can be at most 25 MB." }
        val clean = name.replace("/", "_")
        val stored = java.util.UUID.randomUUID().toString() + "." + clean.substringAfterLast('.', "dat").lowercase()
        EncryptedStorage.writeBytes(context, java.io.File(directory(context), stored), bytes)
        return DocumentAttachment(name = clean, text = describe(clean, bytes), pageCount = 0, dataFile = stored)
    }

    /** Keeps a file the app made with a chat (no size limit beyond memory; described by the caller). */
    fun store(context: Context, name: String, bytes: ByteArray, description: String): DocumentAttachment {
        val clean = name.replace("/", "_")
        val stored = java.util.UUID.randomUUID().toString() + "." + clean.substringAfterLast('.', "dat").lowercase()
        EncryptedStorage.writeBytes(context, java.io.File(directory(context), stored), bytes)
        return DocumentAttachment(name = clean, text = description, pageCount = 0, dataFile = stored)
    }

    fun data(context: Context, stored: String): ByteArray? =
        EncryptedStorage.readBytes(context, java.io.File(directory(context), stored)) { false }

    fun delete(context: Context, names: List<String>) = names.forEach { EncryptedStorage.delete(context, java.io.File(directory(context), it)) }

    private fun directory(context: Context) = java.io.File(context.filesDir, "datafiles").apply { mkdirs() }
}
