import Foundation

// Shared with providers. Keep selectors stable and negotiate incompatible changes
// with a new extension point. Only NSData crosses the XPC object boundary.
@objc(RFFileActionsV1) protocol FileActionsV1 {
    func request(_ data: Data, reply: @escaping (Data) -> Void)
}
@objc(RFFileChangesV1) protocol FileChangesV1 {
    func invalidateBadges()
}

struct FileActionQuery: Codable {
    enum Operation: String, Codable { case catalog, badges, menu, perform }
    let operation: Operation
    var paths: [String] = []
    var directory: String?
    var folders: [Int] = []
    var token: UUID?

    var valid: Bool {
        func absolute(_ path: String) -> Bool {
            path.hasPrefix("/") && !path.utf8.contains(0) && path.utf8.count <= 4096 &&
                !path.split(separator: "/").contains { $0 == "." || $0 == ".." }
        }
        guard paths.allSatisfy(absolute), folders.allSatisfy(paths.indices.contains) else { return false }
        switch operation {
        case .catalog: return paths.isEmpty
        case .badges: return (1...128).contains(paths.count)
        case .menu: return paths.count <= 1024 && directory.map(absolute) == true
        case .perform: return token != nil && paths.isEmpty
        }
    }
}

struct FileActionResult: Codable {
    struct Item: Codable {
        let title: String
        var icon: Data?
        var token: UUID?
        var children: [Item] = []
    }
    var roots: [String] = []
    var icons: [String: Data] = [:]
    // Positional results preserve distinct Unicode spellings of a file name.
    var badges: [String?] = []
    var menuIcon: Data?
    var items: [Item] = []
    var accepted = false
}
