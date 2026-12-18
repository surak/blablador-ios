import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// Runs Python on the device with Pyodide (CPython compiled to WebAssembly) in a hidden web view, for the
/// run_python tool. The browser sandbox keeps code away from the user's files and apps; matplotlib figures
/// come back as PNG images.
@MainActor
final class PythonRunner: NSObject, WKNavigationDelegate {
    static let shared = PythonRunner()
    /// 0.26 and 0.27 hang forever on any dashed or dotted matplotlib line in WebKit (a lecture plot with the exact
    /// solution dashed spun the Mac at 100% CPU); 0.28.3 and 0.29.0 draw it at once.
    /// The version and its hashes are in shared/web/python-head.html.
    /// Longest run, including the first download of Pyodide and packages.
    static var timeout: Duration = .seconds(600)

    struct Result {
        var output = ""
        var value: String?
        var error: String?
        var images: [Data] = []
        /// Files the code saved (a .pptx, .docx, .xlsx, .csv…), by name, for the user.
        var files: [(name: String, data: Data)] = []
    }

    enum RunnerError: LocalizedError {
        case timedOut, failed(String)
        var errorDescription: String? {
            switch self {
            case .timedOut: "The code ran too long and was stopped. Try a simpler approach."
            case let .failed(message): message
            }
        }
    }

    static let tool: [String: Any] = [
        "type": "function",
        "function": [
            "name": "run_python",
            "description": "Run Python code on the user's device (Pyodide: numpy, pandas, matplotlib, scipy, sympy, scikit-learn and more; other pure-Python packages via micropip). Use it for calculations, data analysis and plots. Print what you need to see; the value of the last line is returned too. Matplotlib figures are shown to the user automatically. Variables don't persist between calls.",
            "parameters": [
                "type": "object",
                "properties": [
                    "code": ["type": "string", "description": "The Python code to run."]
                ],
                "required": ["code"]
            ]
        ]
    ]

    static let systemPrompt = "You can run Python with run_python for calculations, data analysis and plots; use it instead of computing by hand. Files the user attached are in /data: data files (CSV, Excel, JSON…) as they are, PDFs and other documents as .txt text. Figures you create with matplotlib are shown to the user automatically, so don't save them to files or include image links. Documents you save (PowerPoint, Word, Excel, PDF, CSV…) in the current folder or /out are given to the user as attachments, so say their name rather than a path; files stay in the folder for later runs in this session but variables don't; python-pptx, python-docx, openpyxl and xlsxwriter are installed when imported. The code has no internet access, except to install packages with micropip."

    private var webView: WKWebView?
    private var ready = false
    private var readyWaiters: [CheckedContinuation<Void, Error>] = []

    /// Runs code with the given files placed in /data.
    ///
    /// The timeout must not wait for the code: a task group waits for every child before it returns, and
    /// `callAsyncJavaScript` never returns while Python spins, so a runaway loop used to hold the reply open
    /// forever and keep the web view (and its WebContent process, at 100% CPU) alive. Instead the run and the
    /// timer race for one continuation, and on timeout the page's process is killed.
    func run(_ code: String, files: [String: Data] = [:], session: UUID? = nil) async throws -> Result {
        // Each chat gets a Python of its own: modules a model patched or broke in one chat (numpy, once) and the
        // files it wrote must not turn up in another.
        // A run of another chat finishes first rather than being killed by the switch.
        while inFlight, let session, session != self.session { try await Task.sleep(for: .milliseconds(200)) }
        if let session, session != self.session {
            if webView != nil { AppLog.python.info("new chat: starting a fresh Python") }
            kill()
            self.session = session
        }
        let webView = try await loadedWebView()
        let encoded = files.mapValues { $0.base64EncodedString() }
        runID += 1
        let id = runID
        inFlight = true
        defer { inFlight = false }
        let started = Date()
        AppLog.python.info("run \(id) started: \(code.count) characters, \(files.count) input files, Pyodide process \(self.processIdentifier ?? 0)")
        AppLog.python.debug("run \(id) code: \(code.prefix(8000), privacy: .private)")
        var stop: (@MainActor () -> Void)?
        return try await withTaskCancellationHandler {
          try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Result, Error>) in
            var settled = false
            let finish: @MainActor (Swift.Result<Result, Error>) -> Void = { outcome in
                guard !settled else { return }
                settled = true
                let seconds = String(format: "%.1f", Date().timeIntervalSince(started))
                switch outcome {
                case let .success(result):
                    AppLog.python.info("run \(id) finished in \(seconds, privacy: .public) s: \(result.output.count) characters out, \(result.images.count) figures, files \(result.files.map(\.name).joined(separator: ", "), privacy: .public)")
                    if let error = result.error { AppLog.python.error("run \(id) raised: \(error.suffix(800), privacy: .public)") }
                case let .failure(error):
                    AppLog.python.error("run \(id) ended after \(seconds, privacy: .public) s: \(error.localizedDescription, privacy: .public)")
                }
                continuation.resume(with: outcome)
            }
            let timer = Task { @MainActor [weak self] in
                try? await Task.sleep(for: Self.timeout)
                guard !Task.isCancelled else { return }
                finish(.failure(RunnerError.timedOut))
                if self?.runID == id { self?.kill() }
            }
            webView.callAsyncJavaScript("return await runPython(code, files);",
                                        arguments: ["code": code, "files": encoded],
                                        in: nil, in: .page) { outcome in
                timer.cancel()
                finish(outcome.flatMap(Self.parse))
            }
            // Stopping the reply stops the code too, however long it was allowed to run.
            stop = { [weak self] in
                timer.cancel()
                if self?.runID == id { self?.kill() }
                finish(.failure(CancellationError()))
            }
            if Task.isCancelled { stop?() }
          }
        } onCancel: {
            Task { @MainActor in stop?() }
        }
    }

    private nonisolated static func parse(_ raw: Any?) -> Swift.Result<Result, Error> {
        guard let json = raw as? String, let object = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] else {
            return .failure(RunnerError.failed("Python returned no result."))
        }
        var result = Result()
        result.output = object["out"] as? String ?? ""
        result.value = object["result"] as? String
        result.error = object["error"] as? String
        result.images = (object["images"] as? [String] ?? []).compactMap { Data(base64Encoded: $0) }
        for file in object["files"] as? [[String: String]] ?? [] {
            if let name = file["name"], let data = file["data"].flatMap({ Data(base64Encoded: $0) }) { result.files.append((name, data)) }
        }
        return .success(result)
    }

    private var runID = 0
    private var session: UUID?
    private var inFlight = false

    /// The WebContent process running Python now, for tests.
    var processIdentifier: Int32? {
        guard let webView else { return nil }
        let selector = NSSelectorFromString("_webProcessIdentifier")
        guard webView.responds(to: selector) else { return nil }
        typealias Getter = @convention(c) (AnyObject, Selector) -> Int32
        return unsafeBitCast(webView.method(for: selector), to: Getter.self)(webView, selector)
    }

    /// Stops a runaway page for good: its JavaScript thread is busy, so neither navigating away nor dropping the
    /// view stops it promptly; the WebContent process has to go.
    private func kill() {
        AppLog.python.error("killing the Pyodide process \(self.processIdentifier ?? 0)")
        if let webView {
            webView.navigationDelegate = nil
#if os(macOS)
            // WebKit's own _killWebContentProcess leaves a busy process running (tested on macOS 27), and dropping
            // the view doesn't end it either; the app isn't sandboxed, so it ends the process itself.
            if let pid = processIdentifier, pid > 0 { Darwin.kill(pid, SIGKILL) }
#else
            let selector = NSSelectorFromString("_killWebContentProcessAndResetState")
            if webView.responds(to: selector) { webView.perform(selector) }
#endif
        }
        reset()
    }

    private func loadedWebView() async throws -> WKWebView {
        if let webView, ready { return webView }
        // Compiled before the check below, so no other run can get in between the check and the new web view.
        let rules = try await Self.rules()
        if webView == nil {
            let configuration = WKWebViewConfiguration()
            let store = WKWebsiteDataStore.default() // caches Pyodide between runs
            store.proxyConfigurations = [OfflineRules.nowhere(except: Self.hosts)]
            configuration.websiteDataStore = store
            configuration.userContentController.addUserScript(OfflineRules.noPeers)
            // The page's policy can be got round with its own nonce, which the code can read: the web view itself
            // loads nothing outside Pyodide's folder and PyPI.
            configuration.userContentController.add(rules)
            let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 400, height: 300), configuration: configuration)
            webView.navigationDelegate = self
#if os(iOS)
            // Off-screen web views may be suspended; keep it in the window, invisible.
            webView.alpha = 0.01
            webView.isUserInteractionEnabled = false
            if let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first {
                webView.frame = CGRect(x: 0, y: 0, width: 2, height: 2)
                window.addSubview(webView)
            }
#endif
            self.webView = webView
            webView.loadHTMLString(Self.page, baseURL: URL(string: "https://blablador.local/"))
            Task { @MainActor [weak self, weak webView] in
                try? await Task.sleep(for: Self.timeout)
                guard let self, let webView, self.webView === webView, !self.ready else { return }
                self.kill()
                self.readyWaiters.forEach { $0.resume(throwing: RunnerError.timedOut) }
                self.readyWaiters = []
            }
        }
        try await withCheckedThrowingContinuation { readyWaiters.append($0) }
        guard let webView else { throw RunnerError.failed("Python could not start.") }
        return webView
    }

    private func reset() {
        webView?.removeFromSuperview()
        webView = nil
        ready = false
    }

    /// Only the page itself loads: an address the code goes to could carry what it knows. (The page's own address leads
    /// nowhere: its host goes to the proxy that isn't there.)
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(action.request.url?.host == "blablador.local" || action.request.url?.scheme == "about" ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard webView === self.webView else { return }
        ready = true
        readyWaiters.forEach { $0.resume() }
        readyWaiters = []
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { if webView === self.webView { fail(error) } }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { if webView === self.webView { fail(error) } }

    private func fail(_ error: Error) {
        reset()
        readyWaiters.forEach { $0.resume(throwing: error) }
        readyWaiters = []
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard webView === self.webView else { return }
        fail(RunnerError.failed("Python stopped unexpectedly."))
    }

    /// Where Pyodide and packages come from; the web view reaches no other host.
    private static let hosts = ["cdn.jsdelivr.net", "pypi.org", "files.pythonhosted.org"]

    /// The addresses the page may load: Pyodide's folder, as python-head.html names it, and PyPI.
    static var reachable: [String] {
        let head = WebBlock.asset("python-head.html")
        let folder = head.range(of: #"const pyodideURL = '([^']+)'"#, options: .regularExpression)
            .map { String(head[$0]).components(separatedBy: "'")[1] }
        return (folder.map { [$0] } ?? []) + ["https://pypi.org/", "https://files.pythonhosted.org/"]
    }

    private static var compiledRules: WKContentRuleList?

    /// Blocks every load but those from [reachable], whatever the page's policy lets through.
    private static func rules() async throws -> WKContentRuleList {
        if let compiledRules { return compiledRules }
        let escape = { (url: String) in NSRegularExpression.escapedPattern(for: url) }
        let allowed = ["^about:", "^data:", "^blob:", "^https://blablador\\.local/"] + reachable.map { "^" + escape($0) }
        let entries: [[String: Any]] = [["trigger": ["url-filter": ".*"], "action": ["type": "block"]]]
            + allowed.map { ["trigger": ["url-filter": $0], "action": ["type": "ignore-previous-rules"]] }
        let json = String(decoding: try JSONSerialization.data(withJSONObject: entries), as: UTF8.self)
        guard let list = try await WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "python", encodedContentRuleList: json) else {
            throw CocoaError(.featureUnsupported)
        }
        compiledRules = list
        return list
    }

    private static var page: String {
        (WebBlock.asset("python-head.html") + body).replacingOccurrences(of: "%NONCE%", with: UUID().uuidString)
    }

    private static let body = """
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
      const append = s => { if (out.length < 200000) out += s + '\\n'; };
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
            const path = dir.replace(/\\/$/, '') + '/' + name;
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
        if (/read_excel|to_excel|openpyxl|\\.xlsx/.test(code)) wanted.push('openpyxl');
        if (/^\\s*(from|import)\\s+pptx\\b/m.test(code)) wanted.push('python-pptx');
        if (/^\\s*(from|import)\\s+docx\\b/m.test(code)) wanted.push('python-docx');
        if (/^\\s*(from|import)\\s+xlsxwriter\\b/m.test(code)) wanted.push('xlsxwriter');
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
        if (!/\\.(pptx|docx|xlsx|pdf|csv|tsv|zip|svg|ply|stl|obj)$/i.test(path)) continue;
        // A model checking its work saves tmp.pptx or test.pptx first; those aren't for the user.
        if (/^(tmp|temp|test|scratch|draft|_)/i.test(path.split('/').pop())) continue;
        try {
          if (/\\.xlsx$/i.test(path)) {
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
    boot();
    </script></body></html>
    """
}

/// Data files attached to a chat (CSV, Excel, JSON…), kept encrypted and handed to Python as real files in /data.
enum DataFiles {
    static let extensions: Set<String> = ["csv", "tsv", "json", "jsonl", "xlsx", "xls", "parquet", "txt", "xml", "yaml", "yml", "dat", "npy", "npz"]
    static let maxSize = 25 * 1024 * 1024
    private static let previewLines = 40

    enum DataFileError: LocalizedError {
        case tooLarge
        var errorDescription: String? { "Data files can be at most 25 MB." }
    }

    static func supports(_ url: URL) -> Bool { extensions.contains(url.pathExtension.lowercased()) }

    /// For the file picker.
    static var contentTypes: [UTType] {
        extensions.compactMap { UTType(filenameExtension: $0) } + [.commaSeparatedText, .tabSeparatedText, .json, .plainText]
    }

    /// Stores the file encrypted and describes it for the model, with the first lines of text formats.
    static func attach(_ url: URL) throws -> DocumentAttachment {
        let accessing = url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }
        let data = try Data(contentsOf: url)
        guard data.count <= maxSize else { throw DataFileError.tooLarge }
        let name = url.lastPathComponent.replacingOccurrences(of: "/", with: "_")
        let stored = UUID().uuidString + "." + url.pathExtension.lowercased()
        EncryptedStorage.write(data, to: directory.appendingPathComponent(stored))
        let size = ByteCountFormatter.string(fromByteCount: Int64(data.count), countStyle: .file)
        var text = "Data file \(name) (\(size)), available to run_python as /data/\(name)."
        if let content = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1),
           !["xlsx", "xls", "parquet", "npy", "npz"].contains(url.pathExtension.lowercased()) {
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
            text += " \(lines.count) lines; the first \(min(lines.count, previewLines)):\n" + lines.prefix(previewLines).map { String($0.prefix(500)) }.joined(separator: "\n")
        } else {
            text += " Binary file; read it with Python (for Excel: pandas.read_excel)."
        }
        return DocumentAttachment(name: name, text: text, pageCount: 0, dataFile: stored)
    }

    /// Keeps a file the app made (a 3D model) with a chat, encrypted like attached ones.
    static func store(_ data: Data, name: String, description: String) -> DocumentAttachment {
        let ext = (name as NSString).pathExtension.lowercased()
        let stored = UUID().uuidString + (ext.isEmpty ? "" : "." + ext)
        EncryptedStorage.write(data, to: directory.appendingPathComponent(stored))
        return DocumentAttachment(name: name, text: description, pageCount: 0, dataFile: stored)
    }

    /// A plain file name for something a model named: no emoji, symbols or path characters (models like to put
    /// 📊 in a deck's name, which then trips up file systems, mail and Windows), spaces collapsed, extension kept.
    static func safeName(_ name: String) -> String {
        let ext = (name as NSString).pathExtension.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        let base = (name as NSString).deletingPathExtension
        let kept = base.unicodeScalars.map { scalar -> Character in
            let c = Character(scalar)
            return (CharacterSet.letters.contains(scalar) || CharacterSet.decimalDigits.contains(scalar)) && !scalar.properties.isEmojiPresentation
                || "-_.".contains(c) ? c : " "
        }
        var clean = String(kept).split(separator: " ").joined(separator: " ").trimmingCharacters(in: CharacterSet(charactersIn: " ._-"))
        if clean.isEmpty { clean = "file" }
        clean = String(clean.prefix(100))
        return ext.isEmpty ? clean : clean + "." + ext.lowercased()
    }

    /// A decrypted copy under the file's own name (not its stored UUID), for opening and sharing; cleared at launch
    /// with the other decrypted copies.
    static func namedCopy(of document: DocumentAttachment) -> URL? {
        guard let stored = document.dataFile else { return nil }
        let folder = EncryptedStorage.decryptedDirectory.appendingPathComponent((stored as NSString).deletingPathExtension, isDirectory: true)
        let copy = folder.appendingPathComponent(document.name.replacingOccurrences(of: "/", with: "_"))
        if FileManager.default.fileExists(atPath: copy.path) { return copy }
        guard let data = data(for: stored) else { return nil }
        guard (try? EncryptedStorage.writePrivate(data, to: copy)) != nil else { return nil }
        return copy
    }

    static func data(for stored: String) -> Data? {
        EncryptedStorage.readFile(directory.appendingPathComponent(stored), isPlain: { _ in false })
    }

    static func delete(_ names: [String]) {
        for name in names { EncryptedStorage.delete(directory.appendingPathComponent(name)) }
    }

    private static var directory: URL {
        let url = AppFolder.url.appendingPathComponent("DataFiles", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }
}
