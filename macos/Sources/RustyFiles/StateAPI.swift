import AppKit
import Darwin

/// Settings › Advanced › "Let scripts read the open folders" (Windows' state_api.rs, issue 690):
/// the open windows, their tabs, each tab's folder and selection, for the user's own scripts,
/// read-only and off by default. The running app answers on a Unix socket only this user can
/// open; `RustyFiles --state` asks it and prints the answer:
///
///     {"version":1,"windows":[{"active":true,"active_tab":0,"tabs":[{"path":"/Users/me","kind":"folder","selection":["/Users/me/a.txt"]}]}]}
///
/// A tab in dual pane gives its two panes as `path`/`selection` (the active one) and
/// `other_path`/`other_selection`. A tab that is not a folder (Home, Settings, Disk usage) has
/// `"kind"` saying so and a `path` of null (a search gives the folder it searches).
enum StateAPI {
    /// The most selected paths given per pane: a whole disk selected must not make an answer of hundreds of megabytes.
    static let selectionMost = 10_000

    nonisolated static var socketPath: String { socketFile("state") }

    private nonisolated static func socketFile(_ name: String) -> String {
        if name == "mcp", let dir = ProcessInfo.processInfo.environment["RUSTYFILES_CONFIG_DIR"] {
            return (dir as NSString).appendingPathComponent("mcp.sock")
        }
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("rustyfiles", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let path = dir.appendingPathComponent("\(name).sock").path
        // a socket's path has a short limit (104 bytes): a very long home folder uses the user's own temporary folder
        return path.utf8.count < 100 ? path : (NSTemporaryDirectory() as NSString).appendingPathComponent("rustyfiles-\(name).sock")
    }

    private nonisolated static func address(_ path: String) -> sockaddr_un? {
        var a = sockaddr_un()
        a.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: a.sun_path) else { return nil }
        withUnsafeMutableBytes(of: &a.sun_path) { buf in
            for (i, b) in bytes.enumerated() { buf[i] = b }
            buf[bytes.count] = 0
        }
        return a
    }

    // MARK: the command line: `RustyFiles --state`

    /// Asks the running rustyfiles and prints its answer; 1 when none answers.
    nonisolated static func cliMain() -> Int32 {
        let fail = { (s: String) -> Int32 in
            FileHandle.standardError.write(Data((s + "\n").utf8))
            return 1
        }
        guard var a = address(socketPath) else { return fail("rustyfiles: the state socket's path is too long") }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return fail("rustyfiles: no socket") }
        defer { close(fd) }
        var tv = timeval(tv_sec: 5, tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        let ok = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        guard ok == 0 else {
            return fail("rustyfiles is not running, or Settings › Advanced › “Let scripts read the open folders” is off.")
        }
        var out = Data()
        var buf = [UInt8](repeating: 0, count: 65536)
        while true {
            let n = read(fd, &buf, buf.count)
            if n <= 0 { break }
            out.append(buf, count: n)
        }
        guard !out.isEmpty else { return fail("rustyfiles did not answer") }
        FileHandle.standardOutput.write(out)
        FileHandle.standardOutput.write(Data("\n".utf8))
        return 0
    }

    // MARK: the running app

    @MainActor private static var serving = false
    @MainActor private static var servingMCP = false
    @MainActor private static var observing = false

    /// Follows the setting: the socket is opened the first time it is on, and answers only while it is.
    @MainActor static func apply() {
        if !observing {
            observing = true
            NotificationCenter.default.addObserver(forName: .rfSettingsChanged, object: nil, queue: .main) { note in
                MainActor.assumeIsolated {
                    let key = AppSettings.changedKey(note)
                    if key == "scriptState" || key == "mcpAccess" { apply() }
                }
            }
        }
        if AppSettings.scriptState && !serving { start(socketPath, mcp: false) }
        if AppSettings.mcpAccess && !servingMCP {
            // A separate socket keeps --state strictly outbound and independent of MCP (issue 2060).
            start(socketFile("mcp"), mcp: true)
        }
    }

    @MainActor private static func start(_ path: String, mcp: Bool) {
        guard var a = address(path) else { return Log.write("state API: the socket's path is too long") }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return }
        // Replace a stale socket only. Never remove an unrelated file at the same path.
        var existing = stat()
        if lstat(path, &existing) == 0 && (existing.st_mode & S_IFMT) == S_IFSOCK && existing.st_uid == getuid() {
            unlink(path)
        }
        let bound = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        // only this user's programs may connect
        guard bound == 0, chmod(path, 0o600) == 0, listen(fd, 8) == 0 else {
            close(fd)
            return Log.write("state API: the socket could not be opened")
        }
        if mcp { servingMCP = true } else { serving = true }
        Thread.detachNewThread {
            while true {
                let c = accept(fd, nil, nil)
                if c < 0 { continue }
                // a client gone before reading must not end the app with SIGPIPE (issue 1280): the write just fails
                var on: Int32 = 1
                setsockopt(c, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
                let text: String
                if mcp {
                    var timeout = timeval(tv_sec: 2, tv_usec: 0)
                    setsockopt(c, SOL_SOCKET, SO_SNDTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
                    text = autoreleasepool { mcpReply(c) }
                } else {
                    text = DispatchQueue.main.sync { MainActor.assumeIsolated { answer() } }
                }
                let data = Array(text.utf8)
                var sent = 0
                while sent < data.count {
                    let n = data[sent...].withUnsafeBytes { write(c, $0.baseAddress, $0.count) }
                    if n <= 0 { break }
                    sent += n
                }
                close(c)
            }
        }
    }

    // One bounded line per connection. Never interpret a name as a Spotlight query or a path to open.
    private nonisolated static func mcpReply(_ fd: Int32) -> String {
        let error = #"{"error":"index or request unavailable"}"#
        var timeout = timeval(tv_sec: 2, tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
        var bytes = [UInt8](repeating: 0, count: 1030)
        var used = 0
        let deadline = Date().addingTimeInterval(2)
        while used < bytes.count && Date() < deadline {
            let count = bytes.withUnsafeMutableBytes { read(fd, $0.baseAddress!.advanced(by: used), $0.count - used) }
            guard count > 0 else { return error }
            used += count
            if bytes[used - 1] == 10 { break }
        }
        guard used > 0, bytes[used - 1] == 10, let line = String(bytes: bytes.prefix(used - 1), encoding: .utf8) else { return error }
        if line == "state" {
            return DispatchQueue.main.sync { MainActor.assumeIsolated { answer(mcp: true) } }
        }
        let allowed = { DispatchQueue.main.sync { MainActor.assumeIsolated { AppSettings.mcpAccess } } }
        let off = #"{"enabled":false}"#
        guard allowed() else { return off }
        let name = String(line.dropFirst(5))
        guard line.hasPrefix("find "), !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              name.unicodeScalars.count <= 256, name.rangeOfCharacter(from: .controlCharacters) == nil,
              !name.contains("*"), !name.contains("?") else { return error }

        // Run Spotlight on this socket's worker. Only collect one extra hit to report truncation.
        let query = NSMetadataQuery()
        query.predicate = NSPredicate(format: "%K CONTAINS[cd] %@", NSMetadataItemFSNameKey, name)
        query.searchScopes = [NSMetadataQueryLocalComputerScope]
        guard query.start() else { return error }
        defer { query.stop() }
        let end = Date().addingTimeInterval(5)
        while query.isGathering && Date() < end {
            RunLoop.current.run(until: Date().addingTimeInterval(0.02))
        }
        guard !query.isGathering else { return error }
        query.disableUpdates()
        var paths = [String]()
        for i in 0..<min(query.resultCount, 101) {
            if let item = query.result(at: i) as? NSMetadataItem, let path = item.value(forAttribute: NSMetadataItemPathKey) as? String {
                paths.append(path)
            }
        }
        guard allowed() else { return off }
        guard let data = try? JSONSerialization.data(withJSONObject: ["paths": paths]) else { return error }
        return String(decoding: data, as: UTF8.self)
    }

    @MainActor static func answer(mcp: Bool = false) -> String {
        guard (mcp ? AppSettings.mcpAccess : AppSettings.scriptState) else { return #"{"version":1,"enabled":false}"# }
        let windows = AppDelegate.shared.controllers.map { $0.scriptState(includeOtherKind: mcp) }
        let body: [String: Any] = ["version": 1, "windows": windows]
        guard let data = try? JSONSerialization.data(withJSONObject: body, options: [.withoutEscapingSlashes, .sortedKeys]) else { return #"{"version":1,"error":"no answer"}"# }
        return String(decoding: data, as: UTF8.self)
    }
}

extension AppSettings {
    /// Settings › Advanced › Let scripts read the open folders (`RustyFiles --state`).
    static var scriptState: Bool {
        get { UserDefaults.standard.bool(forKey: "scriptState") }
        set {
            UserDefaults.standard.set(newValue, forKey: "scriptState")
            NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "scriptState"])
        }
    }
}
