import XCTest
@testable import BlabladorCore

final class BuiltInSkillsTests: XCTestCase {
    /// The Swift copy of each built-in skill is the file bla and Android read.
    func testBuiltInSkillsMatchTheSharedFiles() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        for (file, markdown) in BuiltInSkills.all {
            let name = (file as NSString).deletingPathExtension
            let shared = try String(contentsOf: root.appendingPathComponent("shared/skills/\(name)/SKILL.md"), encoding: .utf8)
            XCTAssertEqual(markdown, shared.trimmingCharacters(in: .newlines), file)
            let skill = try XCTUnwrap(Skill(markdown: markdown, fileName: file))
            XCTAssertEqual(skill.name, name)
            XCTAssertFalse(skill.description.isEmpty)
        }
    }
}
