import XCTest
@testable import BlabladorCore

final class LatencyTests: XCTestCase {
    func testSpeedLeavesTheWaitOut() {
        var trace = Trace(model: "m")
        XCTAssertNil(trace.tokensPerSecond)
        trace.firstTokenSeconds = 2
        trace.generationSeconds = 4
        trace.generatedTokens = 200
        XCTAssertEqual(trace.tokensPerSecond, 50)
        XCTAssertTrue(TraceLine.summary(trace).contains("2.0 s to first word · 50 tok/s"))
    }

    func testCongestionAgainstTheMedian() {
        XCTAssertNil(ModelLatency.level([1, 1]))
        XCTAssertEqual(ModelLatency.level([1, 1, 1, 1.4]), .normal)
        XCTAssertEqual(ModelLatency.level([1, 1, 1, 2.5]), .slow)
        XCTAssertEqual(ModelLatency.level([1, 1, 1, 5]), .congested)
        XCTAssertEqual(ModelLatency.median([3, 1, 2, 4]), 2.5)
    }

    func testOldTracesStillDecode() throws {
        let old = #"{"model":"m","seconds":3,"promptTokens":1,"completionTokens":2,"rounds":1,"calls":[]}"#
        let trace = try JSONDecoder().decode(Trace.self, from: Data(old.utf8))
        XCTAssertNil(trace.firstTokenSeconds)
    }
}
