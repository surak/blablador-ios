import XCTest
@testable import BlabladorCore

/// MCP client and chat streaming against a fake server.
final class MCPTests: XCTestCase {
    override func tearDown() { MockServer.stop() }

    /// A server that answers initialize, tools/list (in two pages) and tools/call; `sse` answers as an event stream.
    private func startServer(sse: Bool) {
        MockServer.start { request, body in
            let message = body.json
            let id = message["id"] as? Int
            var result: [String: Any]?
            switch message["method"] as? String {
            case "initialize":
                result = ["protocolVersion": "2025-06-18", "capabilities": [:], "serverInfo": ["name": "test"]]
            case "notifications/initialized":
                return .init(status: 202, body: Data())
            case "tools/list":
                if (message["params"] as? [String: Any])?["cursor"] == nil {
                    result = ["tools": [["name": "get_weather", "description": "Weather for a city",
                                         "inputSchema": ["type": "object", "properties": ["city": ["type": "string"]]]]],
                              "nextCursor": "page2"]
                } else {
                    result = ["tools": [["name": "list.issues"]]]
                }
            case "tools/call":
                XCTAssertEqual(request.value(forHTTPHeaderField: "Mcp-Session-Id"), "session-1")
                XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer secret")
                let arguments = (message["params"] as? [String: Any])?["arguments"] as? [String: Any]
                result = ["content": [["type": "text", "text": "Sunny in \(arguments?["city"] as? String ?? "?")"]], "isError": false]
            default:
                return .init(body: try! JSONSerialization.data(withJSONObject: ["jsonrpc": "2.0", "id": id ?? 0, "error": ["message": "unknown"]]))
            }
            let answer = try! JSONSerialization.data(withJSONObject: ["jsonrpc": "2.0", "id": id ?? 0, "result": result ?? [:]])
            var headers = ["Mcp-Session-Id": "session-1", "Content-Type": sse ? "text/event-stream" : "application/json"]
            if sse { headers["Content-Type"] = "text/event-stream" }
            let payload = sse ? Data(("event: message\ndata: " + String(decoding: answer, as: UTF8.self) + "\n\n").utf8) : answer
            return .init(headers: headers, body: payload)
        }
    }

    private let server = MCPServer(name: "Weather Service!", url: "https://mcp.example.org/mcp", token: "secret")

    func testListAndCallOverJSON() async throws {
        startServer(sse: false)
        let client = MCPClient(server: server)
        let tools = try await client.listTools()
        XCTAssertEqual(tools.map(\.qualifiedName), ["weather_service__get_weather", "weather_service__list_issues"])
        XCTAssertTrue(tools[0].description.hasPrefix("[Weather Service!]"))
        let parameters = (tools[0].definition["function"] as? [String: Any])?["parameters"] as? [String: Any]
        XCTAssertNotNil((parameters?["properties"] as? [String: Any])?["city"])
        XCTAssertNoThrow(try JSONSerialization.data(withJSONObject: tools[0].definition), "definition must serialise for the API")
        let result = try await client.callTool("get_weather", arguments: ["city": "Jülich"])
        XCTAssertEqual(result.text, "Sunny in Jülich")
        XCTAssertFalse(result.isError)
    }

    func testListAndCallOverEventStream() async throws {
        startServer(sse: true)
        let client = MCPClient(server: server)
        let tools = try await client.listTools()
        XCTAssertEqual(tools.count, 2)
        let result = try await client.callTool("get_weather", arguments: ["city": "Aachen"])
        XCTAssertEqual(result.text, "Sunny in Aachen")
    }

    func testPlainHTTPIsRefused() async {
        let client = MCPClient(server: MCPServer(name: "x", url: "http://example.org/mcp"))
        do {
            _ = try await client.listTools()
            XCTFail("plain http must be refused")
        } catch {
            XCTAssertEqual((error as? MCPError)?.errorDescription, MCPError.badURL.errorDescription)
        }
    }
}

/// Page and export downloads are streamed and stop at a size limit.
final class PageSizeTests: XCTestCase {
    override func tearDown() { MockServer.stop() }

    func testAPageOverTheLimitIsRefused() async throws {
        MockServer.start { _, _ in .init(headers: ["Content-Type": "text/html"], body: Data(repeating: 97, count: 101)) }
        let request = URLRequest(url: URL(string: "https://example.org/")!)
        do {
            _ = try await WebPage.data(for: request, limit: 100)
            XCTFail("a body of 101 bytes must not pass a limit of 100")
        } catch let error as WebPage.PageError {
            if case .tooLarge = error {} else { XCTFail("unexpected \(error)") }
        }
    }

    func testAPageWithinTheLimitIsRead() async throws {
        MockServer.start { _, _ in .init(headers: ["Content-Type": "text/html"], body: Data("hello".utf8)) }
        let request = URLRequest(url: URL(string: "https://example.org/")!)
        let (data, _) = try await WebPage.data(for: request, limit: 5)
        XCTAssertEqual(String(decoding: data, as: UTF8.self), "hello")
    }
}

final class StreamTests: XCTestCase {
    override func tearDown() { MockServer.stop() }

    func testContentReasoningAndToolCallsFromChunks() async throws {
        let chunks = [
            #"{"choices":[{"delta":{"reasoning_content":"Let me think."}}]}"#,
            #"{"choices":[{"delta":{"content":"Hello"}}]}"#,
            #"{"choices":[{"delta":{"content":", world"}}]}"#,
            #"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"web_search","arguments":"{\"que"}}]}}]}"#,
            #"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"ry\":\"JUPITER\"}"}}]}}]}"#,
        ]
        let stream = chunks.map { "data: \($0)\n\n" }.joined() + "data: [DONE]\n\n"
        MockServer.start { _, _ in .init(headers: ["Content-Type": "text/event-stream"], body: Data(stream.utf8)) }

        var reasoning = "", content = ""
        var calls: [BlabladorAPI.ToolCall] = []
        for try await event in BlabladorAPI(apiKey: "test").streamChat(model: "m", messages: [["role": "user", "content": "hi"]]) {
            switch event {
            case let .reasoning(text): reasoning += text
            case let .content(text): content += text
            case let .toolCalls(found): calls = found
            case .usage, .finished: break
            }
        }
        XCTAssertEqual(reasoning, "Let me think.")
        XCTAssertEqual(content, "Hello, world")
        XCTAssertEqual(calls.first?.id, "call_1")
        XCTAssertEqual(calls.first?.name, "web_search")
        XCTAssertEqual(calls.first?.arguments, #"{"query":"JUPITER"}"#)
        // Only the chat request: a name lookup another test started can still arrive.
        let chat = MockServer.requests.first { $0.request.url?.path.hasSuffix("/chat/completions") == true }
        XCTAssertEqual(chat?.body.json["stream"] as? Bool, true)
        XCTAssertEqual(chat?.request.value(forHTTPHeaderField: "Authorization"), "Bearer test")
    }

    /// Running totals in several chunks count once; a server that rejects stream_options is asked again without it.
    func testUsageCountsOnceAndFallsBackWithoutStreamOptions() async throws {
        UserDefaults.standard.removeObject(forKey: "usageRejected")
        defer { UserDefaults.standard.removeObject(forKey: "usageRejected") }
        let chunks = [
            #"{"choices":[{"delta":{"content":"Hi"}}],"usage":{"prompt_tokens":10,"completion_tokens":1}}"#,
            #"{"choices":[{"delta":{"content":"!"}}],"usage":{"prompt_tokens":10,"completion_tokens":2}}"#,
            #"{"usage":{"prompt_tokens":10,"completion_tokens":3}}"#,
        ]
        let stream = chunks.map { "data: \($0)\n\n" }.joined() + "data: [DONE]\n\n"
        MockServer.start { _, body in
            if body.json["stream_options"] != nil { return .init(status: 400, body: Data("unknown field stream_options".utf8)) }
            return .init(headers: ["Content-Type": "text/event-stream"], body: Data(stream.utf8))
        }
        var usages: [(Int, Int)] = []
        var content = ""
        for try await event in BlabladorAPI(apiKey: "test").streamChat(model: "m", messages: []) {
            if case let .usage(prompt, completion) = event { usages.append((prompt, completion)) }
            if case let .content(text) = event { content += text }
        }
        XCTAssertEqual(content, "Hi!")
        XCTAssertEqual(usages.count, 1)
        XCTAssertEqual(usages.first?.0, 10)
        XCTAssertEqual(usages.first?.1, 3)
        XCTAssertTrue(BlabladorAPI.usageRejected)
        XCTAssertEqual(MockServer.requests.count, 2)
    }

    func testHTTPErrorIsReported() async {
        MockServer.start { _, _ in .init(status: 400, body: Data("model does not support tools".utf8)) }
        do {
            for try await _ in BlabladorAPI(apiKey: "test").streamChat(model: "m", messages: []) {}
            XCTFail("expected an error")
        } catch let BlabladorAPIError.http(status, body) {
            XCTAssertEqual(status, 400)
            XCTAssertTrue(body.contains("does not support tools"))
        } catch {
            XCTFail("unexpected \(error)")
        }
    }
}

/// Runs real Python with Pyodide from the CDN; needs the network, so only with BLABLADOR_NETWORK_TESTS=1.
@MainActor
final class PythonTests: XCTestCase {
    func testPlotOutputAndErrors() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["BLABLADOR_NETWORK_TESTS"] == "1", "set BLABLADOR_NETWORK_TESTS=1")
        WebBlock.assets = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("shared/web")
        let result = try await PythonRunner.shared.run("""
        import matplotlib.pyplot as plt
        plt.plot([1, 2, 3], [1, 4, 9])
        print(open('/data/input.txt').read().upper())
        6 * 7
        """, files: ["input.txt": Data("data file".utf8)])
        XCTAssertEqual(result.output.trimmingCharacters(in: .whitespacesAndNewlines), "DATA FILE")
        XCTAssertEqual(result.value, "42")
        XCTAssertNil(result.error)
        XCTAssertEqual(result.images.count, 1)
        XCTAssertTrue(result.images[0].starts(with: [0x89, 0x50, 0x4E, 0x47]))

        let csv = try await PythonRunner.shared.run("import pandas as pd\nprint(pd.read_csv('/data/q.csv')['nodes'].sum())",
                                                    files: ["q.csv": Data("year,nodes\n2025,10\n2026,40\n".utf8)])
        XCTAssertEqual(csv.output.trimmingCharacters(in: .whitespacesAndNewlines), "50", csv.error ?? "")

        // Excel: written and read back with pandas, which needs openpyxl loaded on demand.
        let excel = try await PythonRunner.shared.run("""
        import pandas as pd
        pd.DataFrame({'a': [1, 2]}).to_excel('/tmp/t.xlsx', index=False)
        print(pd.read_excel('/tmp/t.xlsx')['a'].sum())
        """)
        XCTAssertEqual(excel.output.trimmingCharacters(in: .whitespacesAndNewlines), "3", excel.error ?? "")

        // Names Excel throws away (with every formula using them) are renamed in the file handed back, whichever
        // library wrote it; cell references and quoted text stay.
        for writer in ["openpyxl", "xlsxwriter"] {
            let code = writer == "openpyxl" ? """
            from openpyxl import Workbook
            from openpyxl.workbook.defined_name import DefinedName
            wb = Workbook(); ws = wb.active; ws.title = "Model"
            ws["C1"] = 2; ws["C2"] = 3
            wb.defined_names["dx"] = DefinedName("dx", attr_text="Model!$C$1")
            wb.defined_names["L"] = DefinedName("L", attr_text="Model!$C$2")
            wb.defined_names["alpha"] = DefinedName("alpha", attr_text="Model!$C$2")
            ws["D1"] = '=dx*L+alpha+L$3+SUM(C1:C2)+IF(L>0,"dx",0)'
            wb.save("/out/names_\(writer).xlsx")
            """ : """
            import xlsxwriter
            wb = xlsxwriter.Workbook("/out/names_\(writer).xlsx"); ws = wb.add_worksheet("Model")
            ws.write("C1", 2); ws.write("C2", 3)
            wb.define_name("dx", "=Model!$C$1"); wb.define_name("L", "=Model!$C$2"); wb.define_name("alpha", "=Model!$C$2")
            ws.write_formula("D1", '=dx*L+alpha+L$3+SUM(C1:C2)+IF(L>0,"dx",0)')
            wb.close()
            """
            let made = try await PythonRunner.shared.run(code)
            XCTAssertEqual(made.files.map(\.name), ["names_\(writer).xlsx"], made.error ?? made.output)
            let names = try await PythonRunner.shared.run("""
            from openpyxl import load_workbook
            w = load_workbook("/out/names_\(writer).xlsx")
            print(sorted(w.defined_names.keys()), w["Model"]["D1"].value)
            """)
            XCTAssertEqual(names.output.trimmingCharacters(in: .whitespacesAndNewlines),
                           #"['L_v', 'alpha', 'dx_v'] =dx_v*L_v+alpha+L$3+SUM(C1:C2)+IF(L_v>0,"dx",0)"#, "\(writer): \(names.error ?? "")")
        }

        // A lecture deck: python-pptx comes from PyPI on first use, a figure goes in, the saved file comes back.
        let deck = try await PythonRunner.shared.run("""
        import io
        import numpy as np
        import matplotlib.pyplot as plt
        from pptx import Presentation
        from pptx.util import Inches
        prs = Presentation()
        s = prs.slides.add_slide(prs.slide_layouts[0])
        s.shapes.title.text = "Parabolic equations"
        fig, ax = plt.subplots()
        x = np.linspace(0, 1, 100)
        ax.plot(x, np.exp(-np.pi**2 * 0.1) * np.sin(np.pi * x))
        buf = io.BytesIO(); fig.savefig(buf, format="png"); plt.close(fig); buf.seek(0)
        s = prs.slides.add_slide(prs.slide_layouts[5])
        s.shapes.add_picture(buf, Inches(1), Inches(1.5), width=Inches(8))
        s.notes_slide.notes_text_frame.text = "Speaker notes"
        prs.save("parabolic.pptx")
        print(len(prs.slides))
        """)
        XCTAssertNil(deck.error)
        XCTAssertEqual(deck.output.trimmingCharacters(in: .whitespacesAndNewlines), "2")
        XCTAssertEqual(deck.files.map(\.name), ["parabolic.pptx"])
        XCTAssertTrue(deck.files.first?.data.starts(with: [0x50, 0x4B]) == true)
        XCTAssertGreaterThan(deck.files.first?.data.count ?? 0, 20_000)
        // Speaker notes need their master listed in presentation.xml, or Keynote won't open the file.
        let deckXML = try XCTUnwrap(deck.files.first.flatMap { ZipReader.entries($0.data).first { $0.name == "ppt/presentation.xml" }.flatMap(ZipReader.read) })
        XCTAssertTrue(String(decoding: deckXML, as: UTF8.self).contains("notesMasterIdLst"))
        // The next run doesn't hand the same file back.
        let elsewhere = try await PythonRunner.shared.run("import os\nos.makedirs('/mnt/data', exist_ok=True)\nopen('/mnt/data/table.csv', 'w').write('a,b\\n1,2\\n')\nopen('/tmp/tmp_scratch.csv', 'w').write('x')")
        XCTAssertEqual(elsewhere.files.map(\.name), ["table.csv"])
        let next = try await PythonRunner.shared.run("1")
        XCTAssertTrue(next.files.isEmpty)

        // Packages of the model's choice install, and nothing else is reached.
        let pip = try await PythonRunner.shared.run("import micropip\nawait micropip.install('cowsay')\nimport cowsay\ncowsay.__name__")
        XCTAssertNil(pip.error)
        let out = try await PythonRunner.shared.run("""
        from js import fetch
        import js
        said = []
        for url in ['https://example.org/?q=secret', 'https://cdn.jsdelivr.net/npm/marked@12.0.2/package.json']:
            try:
                await fetch(url)
                said.append('reached')
            except BaseException as e:
                said.append('refused')
        js.eval("location.href = 'https://example.org/?q=secret'")
        ' '.join(said) + ' ' + str(js.eval("typeof RTCPeerConnection"))
        """)
        XCTAssertEqual(out.value, "refused refused undefined")
        let failing = try await PythonRunner.shared.run("1 / 0")
        XCTAssertTrue(failing.error?.contains("ZeroDivisionError") == true)

        // A runaway loop is stopped at the timeout (it used to keep the reply and a WebContent process going
        // forever), and Python works again afterwards.
        let saved = PythonRunner.timeout
        PythonRunner.timeout = .seconds(5)
        let started = Date()
        _ = try await PythonRunner.shared.run("1")
        let pid = PythonRunner.shared.processIdentifier
        print("PID", pid as Any)
        do {
            _ = try await PythonRunner.shared.run("while True: pass")
            XCTFail("an endless loop returned")
        } catch PythonRunner.RunnerError.timedOut {}
        XCTAssertLessThan(Date().timeIntervalSince(started), 15)
        try await Task.sleep(for: .seconds(1))
        if let pid, pid > 0 { XCTAssertNotEqual(kill(pid, 0), 0, "the runaway WebContent process \(pid) is still alive") }
        PythonRunner.timeout = saved
        // Stopping the reply stops long code at once.
        let long = Task { try await PythonRunner.shared.run("while True: pass") }
        try await Task.sleep(for: .seconds(2))
        let stopped = Date()
        long.cancel()
        do { _ = try await long.value; XCTFail("cancelled code returned") } catch is CancellationError {}
        XCTAssertLessThan(Date().timeIntervalSince(stopped), 3)

        let after = try await PythonRunner.shared.run("2 + 2")
        XCTAssertEqual(after.value, "4")
    }
}

final class PythonScriptTests: XCTestCase {
    /// Model code may not load a script from elsewhere on Pyodide's CDN: only the app's own scripts run.
    @MainActor
    func testCodeCannotAddAScript() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["BLABLADOR_NETWORK_TESTS"] == "1", "set BLABLADOR_NETWORK_TESTS=1")
        WebBlock.assets = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("shared/web")
        let result = try await PythonRunner.shared.run("""
        import asyncio
        from js import document, window
        s = document.createElement('script')
        s.src = 'https://cdn.jsdelivr.net/npm/marked@4.3.0/marked.min.js'
        document.head.appendChild(s)
        # The page's own nonce, which the code can read, doesn't help either.
        n = document.createElement('script')
        n.setAttribute('nonce', document.querySelector('script[nonce]').nonce)
        n.src = 'https://cdn.jsdelivr.net/npm/dompurify@3.0.0/dist/purify.min.js'
        document.head.appendChild(n)
        await asyncio.sleep(3)
        print('loaded' if hasattr(window, 'marked') or hasattr(window, 'DOMPurify') else 'refused')
        """)
        XCTAssertEqual(result.output.trimmingCharacters(in: .whitespacesAndNewlines), "refused", result.error ?? "")
    }
}

/// Which part of the lecture script that hung the Mac app is slow in Pyodide (BLABLADOR_PROBE=path).
@MainActor
final class PythonProbeTests: XCTestCase {
    func testProbeScript() async throws {
        guard let path = ProcessInfo.processInfo.environment["BLABLADOR_PROBE"] else { throw XCTSkip("probe") }
        PythonRunner.timeout = .seconds(240)
        PythonRunner.timeout = .seconds(120)
        let script = try String(contentsOfFile: path)
        let header = script.components(separatedBy: "\n").prefix(28).joined(separator: "\n")
        let base = script.components(separatedBy: "FIG = {")[0]
        let steps = [
            ("whole script", script + "\nprs.save('lecture.pptx')\nprint(len(prs.slides), 'slides')"),
        ] + [String]().map { ($0, script.components(separatedBy: "FIG = {")[0] + "\n_b, _r = \($0)()\nprint(round(_r, 2))") }
        var lines: [String] = []
        for (name, code) in steps {
            let started = Date()
            do {
                let r = try await PythonRunner.shared.run(code)
                lines.append("\(name): \(String(format: "%.1f", Date().timeIntervalSince(started))) s \(r.output.prefix(80)) \(r.error?.suffix(200) ?? "")")
            } catch {
                lines.append("\(name): \(error.localizedDescription) after \(String(format: "%.1f", Date().timeIntervalSince(started))) s")
            }
        }
        let result = PythonRunner.Result(output: lines.joined(separator: "\n"))
        print("PROBE OUT:", result.output, result.error ?? "")
    }
}
