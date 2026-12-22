// swiftc -parse-as-library macos/Sources/RustyFiles/FileActionProtocol.swift macos/tools/test_file_actions.swift -o /tmp/test-file-actions
import Foundation

@main enum FileActionTests {
    static func main() throws {
        precondition(FileActionQuery(operation: .menu, directory: "/tmp").valid)
        precondition(!FileActionQuery(operation: .menu, paths: ["/a"], directory: "/tmp", folders: [1]).valid)
        precondition(!FileActionQuery(operation: .badges, paths: ["/a/../b"]).valid)
        precondition(!FileActionQuery(operation: .badges, paths: Array(repeating: "/a", count: 129)).valid)
        precondition(!FileActionQuery(operation: .perform, paths: ["/x"], token: UUID()).valid)
        let query = FileActionQuery(operation: .menu, paths: ["/é", "/e\u{301}"], directory: "/", folders: [0])
        let decoded = try JSONDecoder().decode(FileActionQuery.self, from: JSONEncoder().encode(query))
        precondition(decoded.valid && decoded.paths.map { Data($0.utf8) } == query.paths.map { Data($0.utf8) })
        let token = UUID()
        let response = FileActionResult(badges: ["clean", nil], menuIcon: Data([1, 2]), items: [.init(title: "Test", children: [.init(title: "Action", token: token)])])
        let result = try JSONDecoder().decode(FileActionResult.self, from: JSONEncoder().encode(response))
        precondition(result.menuIcon == response.menuIcon)
        precondition(result.badges == response.badges && result.items.first?.children.first?.token == token)
    }
}
