import XCTest
@testable import BlabladorCore

/// Real requests to Blablador through the chat engine (BLABLADOR_NETWORK_TESTS=1 and HELMHOLTZ_BLABLADOR_TOKEN).
@MainActor
final class AgentLiveTests: XCTestCase {
    func testPlanTraceAndMention() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard environment["BLABLADOR_NETWORK_TESTS"] == "1", let token = environment["HELMHOLTZ_BLABLADOR_TOKEN"] else { throw XCTSkip("network") }
        let store = ChatStore()
        store.apiKey = token
        store.newChat()
        store.send("Compute the first 15 Fibonacci numbers with Python, then compute their sum with Python in a second run, then tell me both. Make a plan first.",
                   mentions: [Mention(kind: .tool, value: "python", name: "Python", icon: "x")])
        let chat = try XCTUnwrap(store.currentID)
        let deadline = Date().addingTimeInterval(300)
        while store.isBusy, Date() < deadline { try await Task.sleep(for: .seconds(1)) }
        let reply = try XCTUnwrap(store.conversations.first { $0.id == chat }?.messages.last)
        print("REPLY:", reply.content.prefix(400))
        print("PLAN:", reply.plan.map { "\($0.status) \($0.text)" })
        print("TRACE:", reply.trace.map { TraceLine.summary($0) } ?? "none", reply.trace?.calls.map(\.tool) ?? [])
        print("SKILL:", reply.suggestedSkills.map(\.name))
        XCTAssertFalse(reply.isError)
        XCTAssertNotNil(reply.trace)
        XCTAssertGreaterThan(reply.trace?.promptTokens ?? 0, 0)
        XCTAssertTrue(reply.trace?.calls.contains { $0.tool == "run_python" } == true)
        // Give the skill draft a moment.
        try await Task.sleep(for: .seconds(20))
        print("SKILL AFTER:", store.conversations.first { $0.id == chat }?.messages.last?.suggestedSkills.map(\.name) ?? [])
        store.delete(store.conversations.first { $0.id == chat }!)
    }

    func testReminderTaskAnswersWithTheReminder() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard environment["BLABLADOR_NETWORK_TESTS"] == "1", let token = environment["HELMHOLTZ_BLABLADOR_TOKEN"] else { throw XCTSkip("network") }
        let store = ChatStore()
        store.apiKey = token
        var task = ScheduledTask(title: "Reminder", prompt: "Remind me to call Maria about the JUWELS benchmark")
        task.webSearch = false
        let chat = store.runTask(task)
        let deadline = Date().addingTimeInterval(120)
        while store.isBusy, Date() < deadline { try await Task.sleep(for: .seconds(1)) }
        let reply = try XCTUnwrap(store.conversations.first { $0.id == chat }?.messages.last)
        print("REMINDER:", reply.content)
        XCTAssertFalse(reply.content.lowercased().contains("sorry"))
        XCTAssertTrue(reply.content.contains("Maria"))
        store.delete(store.conversations.first { $0.id == chat }!)
    }

    func testGoalIsWorkedOnAndChecked() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard environment["BLABLADOR_NETWORK_TESTS"] == "1", let token = environment["HELMHOLTZ_BLABLADOR_TOKEN"] else { throw XCTSkip("network") }
        let store = ChatStore()
        store.apiKey = token
        store.newChat()
        store.send("/goal Find the three largest prime numbers below 10,000 with Python, check each one is prime with a second Python run, and give me their sum.",
                   mentions: [Mention(kind: .tool, value: "python", name: "Python", icon: "x")])
        let chat = try XCTUnwrap(store.currentID)
        let deadline = Date().addingTimeInterval(400)
        while store.isBusy, Date() < deadline { try await Task.sleep(for: .seconds(1)) }
        let conversation = try XCTUnwrap(store.conversations.first { $0.id == chat })
        let reply = try XCTUnwrap(conversation.messages.last)
        print("GOAL:", conversation.goal as Any)
        print("REPLY:", reply.content.prefix(600))
        print("TRACE:", reply.trace.map { TraceLine.summary($0) } ?? "none", reply.trace?.calls.map(\.tool) ?? [])
        XCTAssertEqual(conversation.messages.first?.content.hasPrefix("Find the three"), true)
        XCTAssertFalse(reply.isError)
        XCTAssertEqual(conversation.goal?.status, .done)
        XCTAssertNotNil(reply.trace?.check)
        // 9973 + 9967 + 9949
        XCTAssertTrue(reply.content.contains("29889") || reply.content.contains("29,889"))
        XCTAssertFalse(reply.content.contains("CHECKED"))
        store.delete(conversation)
    }

    /// The request that once spun forever on the Mac: the deck has to come back as a .pptx on the reply.
    func testLecturePresentationComesBackAsPowerPoint() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard environment["BLABLADOR_NETWORK_TESTS"] == "1", let token = environment["HELMHOLTZ_BLABLADOR_TOKEN"] else { throw XCTSkip("network") }
        let store = ChatStore()
        store.apiKey = token
        store.selectedModel = "deepseek-v4.1-flash-at-hzdr"
        store.pythonEnabled = true
        store.newChat()
        store.send("make ppt presentation for school lecture about parabolic equations")
        let chat = try XCTUnwrap(store.currentID)
        let deadline = Date().addingTimeInterval(1500)
        while store.isBusy, Date() < deadline { try await Task.sleep(for: .seconds(1)) }
        XCTAssertFalse(store.isBusy, "still working after 15 minutes")
        let conversation = try XCTUnwrap(store.conversations.first { $0.id == chat })
        let reply = try XCTUnwrap(conversation.messages.last)
        print("REPLY:", reply.content.prefix(800))
        print("TRACE:", reply.trace.map { TraceLine.summary($0) } ?? "none", reply.trace?.calls.map(\.tool) ?? [])
        for step in reply.steps { print("STEP:", step.state, step.state == .failed ? step.detail.replacingOccurrences(of: "\n", with: " ⏎ ") : String(step.detail.suffix(300))) }
        print("FILES:", reply.documents.map(\.name))
        for step in reply.steps { for line in step.detail.split(separator: "\n") where line.contains(".save(") { print("SAVE:", line) } }
        XCTAssertFalse(reply.documents.contains { $0.name.lowercased().hasPrefix("tmp") || $0.name.lowercased().hasPrefix("test") })
        let deck = try XCTUnwrap(reply.documents.first { $0.name.lowercased().hasSuffix(".pptx") }, "no .pptx on the reply")
        let data = try XCTUnwrap(deck.dataFile.flatMap(DataFiles.data(for:)))
        XCTAssertTrue(data.starts(with: [0x50, 0x4B]))
        // A real deck has figures (pictures under ppt/media/), not just bullet slides.
        XCTAssertTrue(data.range(of: Data("ppt/media/".utf8)) != nil, "the deck has no figures")
        XCTAssertTrue(reply.trace?.calls.contains { $0.tool == "run_python" } == true)
        if let url = DataFiles.namedCopy(of: deck) {
            let kept = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Desktop/lixo/4/live-" + deck.name)
            try? FileManager.default.removeItem(at: kept)
            try FileManager.default.copyItem(at: url, to: kept)
            print("DECK SAVED:", kept.path)
        }
        store.delete(conversation)
    }

    /// Word and Excel the same way: a real file with figures or a chart on the reply, no scratch files.
    func testWordReportComesBack() async throws {
        try await officeFile("write a word document with a two page report on the heat equation for students, with figures", ext: "docx", media: "word/media/")
    }

    func testExcelWorkbookComesBack() async throws {
        try await officeFile("make an excel workbook that solves the 1D heat equation with finite differences, with a table of the solution and a chart", ext: "xlsx", media: "xl/")
    }

    private func officeFile(_ prompt: String, ext: String, media: String) async throws {
        let environment = ProcessInfo.processInfo.environment
        guard environment["BLABLADOR_NETWORK_TESTS"] == "1", let token = environment["HELMHOLTZ_BLABLADOR_TOKEN"] else { throw XCTSkip("network") }
        let store = ChatStore()
        store.apiKey = token
        store.selectedModel = "deepseek-v4.1-flash-at-hzdr"
        store.pythonEnabled = true
        store.newChat()
        store.send(prompt)
        let chat = try XCTUnwrap(store.currentID)
        let deadline = Date().addingTimeInterval(1200)
        while store.isBusy, Date() < deadline { try await Task.sleep(for: .seconds(1)) }
        XCTAssertFalse(store.isBusy)
        let conversation = try XCTUnwrap(store.conversations.first { $0.id == chat })
        let reply = try XCTUnwrap(conversation.messages.last)
        print("REPLY:", reply.content.prefix(600))
        print("TRACE:", reply.trace.map { TraceLine.summary($0) } ?? "none")
        print("FILES:", reply.documents.map(\.name))
        let file = try XCTUnwrap(reply.documents.first { $0.name.lowercased().hasSuffix("." + ext) }, "no .\(ext) on the reply")
        let data = try XCTUnwrap(file.dataFile.flatMap(DataFiles.data(for:)))
        XCTAssertTrue(data.starts(with: [0x50, 0x4B]))
        if ext == "docx" { XCTAssertTrue(data.range(of: Data(media.utf8)) != nil, "no figures") }
        if ext == "xlsx" { XCTAssertTrue(data.range(of: Data("xl/charts/".utf8)) != nil, "no chart") }
        if let url = DataFiles.namedCopy(of: file) {
            let kept = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Desktop/lixo/4/live-" + file.name)
            try? FileManager.default.removeItem(at: kept)
            try FileManager.default.copyItem(at: url, to: kept)
            print("FILE SAVED:", kept.path)
        }
        store.delete(conversation)
    }
}
