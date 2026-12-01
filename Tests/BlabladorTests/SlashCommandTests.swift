import XCTest
@testable import BlabladorCore

@MainActor
final class SlashCommandTests: XCTestCase {
    func testEveryPanelEntryIsACommand() {
        let names = Set(SlashCommand.all.map(\.name))
        for name in ["goal", "btw", "photos", "files", "paste", "scan", "camera", "text", "image", "video", "speech",
                     "clone", "talk", "voices", "web", "python", "calendar", "images", "memory", "knowledge", "connect",
                     "skills", "tasks", "permissions", "decide", "room", "proteins"] {
            XCTAssertTrue(names.contains(name), name)
        }
#if os(macOS)
        XCTAssertTrue(names.isSuperset(of: ["drive", "folder", "audit"]))
#endif
        XCTAssertEqual(names.count, SlashCommand.all.count, "names are unique")
    }

    func testOnlyExactNamesMatch() {
        XCTAssertNil(SlashCommand.parse("/etc/hosts is broken"))
        XCTAssertNil(SlashCommand.parse("/webby"))
        XCTAssertNil(SlashCommand.parse("please /web"))
        XCTAssertEqual(SlashCommand.parse("/WEB")?.command.name, "web")
        XCTAssertEqual(SlashCommand.parse("/image a red fox")?.argument, "a red fox")
    }

    func testActions() {
        XCTAssertEqual(SlashCommand.action(for: "/image a red fox"), .mode(.image, ask: "a red fox"))
        XCTAssertEqual(SlashCommand.action(for: "/web off"), .toggle(.web, on: false))
        XCTAssertEqual(SlashCommand.action(for: "/memory On"), .toggle(.memory, on: true))
        XCTAssertEqual(SlashCommand.action(for: "/python"), .toggle(.python, on: nil))
        XCTAssertEqual(SlashCommand.action(for: "/skills"), .page(.skills))
        XCTAssertEqual(SlashCommand.action(for: "/room"), .mapRoom)
        // /goal and /btw stay messages for the store.
        XCTAssertNil(SlashCommand.action(for: "/goal finish it"))
        XCTAssertNil(SlashCommand.action(for: "/btw what time is it"))
        XCTAssertNil(SlashCommand.action(for: "hello"))
#if os(macOS)
        XCTAssertEqual(SlashCommand.action(for: "/audit /tmp/x"), .securityAudit(path: "/tmp/x"))
        XCTAssertEqual(SlashCommand.action(for: "/folder"), .workspace(path: ""))
#endif
    }
}
