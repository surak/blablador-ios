import XCTest
@testable import BlabladorCore

final class TableWidthTests: XCTestCase {
    func testColumnsShareTheWidth() {
        let header = ["Model", "Context", "Best for"]
        let rows = [["DeepSeek V4.1 Flash", "128k", "Fast chat, coding and long documents in many languages"],
                    ["alias-fast", "small", "Titles, summaries and tiny single-step jobs"]]
        for width in [360.0, 680.0] {
            let widths = MarkdownText.columnWidths(header: header, rows: rows, width: width)
            XCTAssertEqual(widths.reduce(0, +), width, accuracy: 1, "the table fills its room")
            // The column of numbers stays narrow; the one with sentences takes the room.
            XCTAssertLessThan(widths[1], widths[2] / 2, "\(width): \(widths)")
            XCTAssertLessThan(widths[0], widths[2], "\(width): \(widths)")
            XCTAssertGreaterThan(widths[1], 56, "\(width): \(widths)")
        }
    }
    func testManyColumnsStillFitOrScroll() {
        let header = (1...7).map { "Column \($0)" }
        let rows = [header.map { _ in "a value" }]
        // Seven columns cannot all have the minimum in 360 points, so each gets the minimum and the table scrolls.
        let widths = MarkdownText.columnWidths(header: header, rows: rows, width: 360)
        XCTAssertEqual(widths.count, 7)
        XCTAssertEqual(widths.reduce(0, +), 532, accuracy: 1, "\(widths)")
        XCTAssertTrue(widths.allSatisfy { $0 == 76 }, "\(widths)")
        // Four of them fit.
        let four = MarkdownText.columnWidths(header: Array(header.prefix(4)), rows: [Array(rows[0].prefix(4))], width: 360)
        XCTAssertEqual(four.reduce(0, +), 360, accuracy: 1, "\(four)")
    }
    /// The reported bug: a column narrower than its longest word made SwiftUI break the word in two
    /// ("Registrati / on fee"). No column of the widths is narrower than any word it holds.
    func testNoColumnSplitsAWord() {
        let header = ["Registration fee", "Recurring", "Notes"]
        let rows = [
            ["included in membership", "$99 / year ≈ €98.99 in Germany", "Per membership year, individual or company, same price[6,2]"],
            ["$25 one-time (~€22)", "€0", "Never expires; no renewal[10]"],
            ["free now", "€0", "The old $19 (individual) / $99 (company) fees are unified in the new onboarding flow.[14,18]"],
        ]
        let regular = NSFont.preferredFont(forTextStyle: .subheadline)
        let bold = NSFontManager.shared.convert(regular, toHaveTrait: .boldFontMask)
        func widest(_ text: String, _ font: NSFont) -> CGFloat {
            text.split(whereSeparator: \.isWhitespace)
                .map { (String($0) as NSString).size(withAttributes: [.font: font]).width }
                .max() ?? 0
        }
        for width in [320.0, 343.0, 393.0] {
            let widths = MarkdownText.columnWidths(header: header, rows: rows, width: width)
            for column in header.indices {
                // A cell has 10 points of padding on either side.
                let room = widths[column] - 20
                XCTAssertGreaterThanOrEqual(room, widest(header[column], bold), "width \(width), header \(column): \(widths)")
                for row in rows {
                    XCTAssertGreaterThanOrEqual(room, widest(row[column], regular), "width \(width), row \(column): \(widths)")
                }
            }
        }
    }
    /// A word a cell marks bold is drawn wider than the same word in regular weight, and a column measured at the
    /// regular weight was too narrow for it: on the iPhone "**PWABuilder**" came out as "PWABuilde" and "r".
    func testABoldWordIsMeasuredBold() {
        let header = ["Route", "What you do"]
        let rows = [["**PWABuilder**", "Go to pwabuilder.com and pick the Microsoft Store card."]]
        let regular = NSFont.preferredFont(forTextStyle: .subheadline)
        let bold = NSFontManager.shared.convert(regular, toHaveTrait: .boldFontMask)
        let boldWidth = ("PWABuilder" as NSString).size(withAttributes: [.font: bold]).width
        let regularWidth = ("PWABuilder" as NSString).size(withAttributes: [.font: regular]).width
        XCTAssertGreaterThan(boldWidth, regularWidth, "the two weights must differ for this test to mean anything")
        for width in [320.0, 393.0] {
            let widths = MarkdownText.columnWidths(header: header, rows: rows, width: width)
            XCTAssertGreaterThanOrEqual(widths[0] - 20, boldWidth, "width \(width): \(widths) leaves the bold word no room")
        }
    }

    /// The fade follows the scroll: it says there is more only while there is, and on the side where it is.
    func testTheFadeFollowsTheScroll() {
        // A table of 500 points in 360 of room.
        XCTAssertEqual(MarkdownText.tableEdges(content: 500, room: 360, offset: 0).left, false)
        XCTAssertEqual(MarkdownText.tableEdges(content: 500, room: 360, offset: 0).right, true)
        // Scrolled into the middle: more on both sides.
        XCTAssertTrue(MarkdownText.tableEdges(content: 500, room: 360, offset: -70).left)
        XCTAssertTrue(MarkdownText.tableEdges(content: 500, room: 360, offset: -70).right)
        // At the end: nothing more, and no fade on the right saying there is.
        XCTAssertTrue(MarkdownText.tableEdges(content: 500, room: 360, offset: -140).left)
        XCTAssertFalse(MarkdownText.tableEdges(content: 500, room: 360, offset: -140).right)
        // A table that fits has no fade at either edge, however it is scrolled.
        XCTAssertFalse(MarkdownText.tableEdges(content: 300, room: 360, offset: 0).left)
        XCTAssertFalse(MarkdownText.tableEdges(content: 300, room: 360, offset: 0).right)
        // Before the width is known there is nothing to fade.
        XCTAssertFalse(MarkdownText.tableEdges(content: 500, room: 0, offset: 0).right)
    }

    func testOneColumn() {
        let widths = MarkdownText.columnWidths(header: ["Only"], rows: [["a very long cell that has to wrap somewhere"]], width: 300)
        XCTAssertEqual(widths, [300])
    }
}
