import XCTest
@testable import BlabladorCore

final class LocalMCPTests: XCTestCase {
    /// A server started as a program, spoken to over stdin/stdout: Safari's, which comes with macOS.
    func testSafariDriverListsItsTools() async throws {
        try XCTSkipUnless(FileManager.default.isExecutableFile(atPath: "/usr/bin/safaridriver"))
        let client = MCPClient(server: .safari)
        let tools = try await client.listTools()
        XCTAssertTrue(tools.contains { $0.name == "create_tab" }, tools.map(\.name).description)
        XCTAssertTrue(tools.allSatisfy { $0.qualifiedName.hasPrefix("safari__") })
    }

    func testOldServersStillLoad() throws {
        let old = #"[{"id":"7A1C9E62-6B3E-4A55-9D3B-2F4C6A0B8E11","name":"GitLab","url":"https://g/mcp","token":"t","enabled":true,"askBeforeCalls":false}]"#
        let servers = try JSONDecoder().decode([MCPServer].self, from: Data(old.utf8))
        XCTAssertEqual(servers.first?.command, "")
        XCTAssertFalse(servers[0].isLocal)
        XCTAssertFalse(servers[0].askBeforeCalls)
    }
}
