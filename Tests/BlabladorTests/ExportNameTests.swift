import XCTest
@testable import BlabladorCore

final class ExportNameTests: XCTestCase {
    func testHeadingWinsAndSentencesAreCutAtWords() {
        let intro = "Below is a ready‑to‑use PowerPoint‑style outline for a presentation about potatoes. You can copy the markdown."
        XCTAssertEqual(DocumentExport.fileName(for: intro + "\n\n# Potatoes: from Andes to plate\n\n- one"), "Potatoes from Andes to plate")
        let name = DocumentExport.fileName(for: intro)
        XCTAssertLessThanOrEqual(name.count, 50)
        XCTAssertEqual(name, "Below is a ready‑to‑use PowerPoint‑style outline")
        XCTAssertEqual(DocumentExport.fileName(for: "Short answer. More."), "Short answer")
    }
}
