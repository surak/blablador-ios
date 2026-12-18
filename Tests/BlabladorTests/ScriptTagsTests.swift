import XCTest
@testable import BlabladorCore

final class ScriptTagsTests: XCTestCase {
    func testOnlyRealScriptTagsAreMarked() {
        let page = #"<!-- <script>no</script> --><p title="<script>">a</p><SCRIPT src=a.js></SCRIPT><script>var t = "<script src=x>";</script><textarea><script></textarea><script/>"#
        XCTAssertEqual(ScriptTags.mark(page, nonce: "N"),
                       #"<!-- <script>no</script> --><p title="<script>">a</p><SCRIPT nonce="N" src=a.js></SCRIPT><script nonce="N">var t = "<script src=x>";</script><textarea><script></textarea><script nonce="N"/>"#)
    }

    func testAnUnfinishedPageIsKeptAsItIs() {
        XCTAssertEqual(ScriptTags.mark("<script>a", nonce: "N"), #"<script nonce="N">a"#)
        XCTAssertEqual(ScriptTags.mark("a < b <!-- open", nonce: "N"), "a < b <!-- open")
    }
}
