import AVFoundation
import XCTest
@testable import BlabladorCore

@MainActor
final class SystemActionsTests: XCTestCase {
    func testAlarmTimes() {
        XCTAssertEqual(SystemActions.alarmTime("07:30").map { [$0.hour, $0.minute] }, [7, 30])
        XCTAssertEqual(SystemActions.alarmTime("7pm").map { [$0.hour, $0.minute] }, [19, 0])
        XCTAssertEqual(SystemActions.alarmTime("12:15 am").map { [$0.hour, $0.minute] }, [0, 15])
        XCTAssertEqual(SystemActions.alarmTime("6h45").map { [$0.hour, $0.minute] }, [6, 45])
        XCTAssertNil(SystemActions.alarmTime("25:00"))
        XCTAssertNil(SystemActions.alarmTime("tomorrow"))
        XCTAssertNotNil(SystemActions.alarmTime("2026-12-11T06:30")?.date)
    }

    func testToolsArePermissioned() {
        XCTAssertEqual(ToolPermissions.kind(of: "set_timer"), "timers")
        XCTAssertEqual(ToolPermissions.kind(of: "run_applescript"), "applescript")
        XCTAssertEqual(ToolPermissions.kind(of: "run_shortcut"), "shortcuts")
    }

#if os(macOS)
    func testAppleScriptRuns() async throws {
        let result = try await SystemActions.run("run_applescript", ["script": "return 6 * 7"])
        XCTAssertEqual(result, "Result: 42")
        do {
            _ = try await SystemActions.run("run_applescript", ["script": "this is not applescript ("])
            XCTFail("a broken script should fail")
        } catch {
            XCTAssertFalse(error.localizedDescription.isEmpty)
        }
    }

    func testTimerToneIsTheRingtoneRepeated() throws {
        let target = FileManager.default.temporaryDirectory.appendingPathComponent("tone-\(UUID().uuidString).caf")
        defer { try? FileManager.default.removeItem(at: target) }
        XCTAssertTrue(SystemActions.makeTone("Radial-EncoreInfinitum", to: target))
        let file = try AVAudioFile(forReading: target)
        let seconds = Double(file.length) / file.fileFormat.sampleRate
        XCTAssertGreaterThan(seconds, 15)
        XCTAssertLessThan(seconds, 30)
    }

    func testShortcutsList() async throws {
        let result = try await SystemActions.run("list_shortcuts", [:])
        XCTAssertFalse(result.isEmpty)
    }
#endif
}
