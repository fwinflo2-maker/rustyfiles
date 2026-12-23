import AppKit
import ServiceManagement
import UniformTypeIdentifiers

/// Discussion 5118. Preferences and the Mac's choice of application have different lifetimes.
@MainActor
enum MacMaintenance {
    private static let id = "com.rustyfiles.mac"
    private static let viewerKey = "previous.NSFileViewer"
    private static var busy = false
    private(set) static var removingPreferences = false

    static func rememberViewer() {
        let old = UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?["NSFileViewer"] as? String
        if old != id { UserDefaults.standard.set(old, forKey: viewerKey) }
    }

    private static func owner(_ type: UTType) -> String? {
        NSWorkspace.shared.urlForApplication(toOpen: type).flatMap { Bundle(url: $0)?.bundleIdentifier }
    }

    static func remember(_ type: UTType) {
        let old = owner(type)
        if old != id { UserDefaults.standard.set(old, forKey: "previous." + type.identifier) }
    }

    static func ask() {
        guard !busy else { return }
        guard !StatusCenter.shared.isBusy else {
            show(String(localized: "Wait for file operations to finish first."))
            return
        }
        let alert = NSAlert()
        alert.messageText = String(localized: "Uninstall rustyfiles?")
        alert.informativeText = String(localized: "Repair restores folder and archive handlers and removes login and browser integrations. Uninstall also moves the app to Trash or removes its Homebrew cask, then quits.")
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.addButton(withTitle: String(localized: "Repair only"))
        alert.addButton(withTitle: String(localized: "Uninstall")).hasDestructiveAction = true
        alert.showsSuppressionButton = true
        alert.suppressionButton?.title = String(localized: "Also remove preferences, themes and history on uninstall")
        alert.suppressionButton?.state = .off
        let answer = alert.runModal()
        guard answer == .alertSecondButtonReturn || answer == .alertThirdButtonReturn else { return }
        let remove = answer == .alertThirdButtonReturn
        let purge = remove && alert.suppressionButton?.state == .on
        if purge {
            let confirm = NSAlert()
            confirm.messageText = String(localized: "Remove saved rustyfiles settings and history?")
            confirm.informativeText = String(localized: "This includes saved bookmarks and layouts. Your documents stay in place.")
            confirm.addButton(withTitle: String(localized: "Cancel"))
            confirm.addButton(withTitle: String(localized: "Remove")).hasDestructiveAction = true
            guard confirm.runModal() == .alertSecondButtonReturn else { return }
        }
        busy = true
        Task {
            defer { busy = false }
            do {
                let app = Bundle.main.bundleURL
                guard Bundle.main.bundleIdentifier == id, app.pathExtension == "app" else {
                    throw CocoaError(.fileReadUnsupportedScheme)
                }
                try await restore()
                guard remove else {
                    show(String(localized: "Desktop integrations restored."))
                    return
                }
                guard !StatusCenter.shared.isBusy else {
                    show(String(localized: "Wait for file operations to finish first."))
                    return
                }
                try await Task.detached { try removeApp(app) }.value
                removingPreferences = purge
                do {
                    try await Task.detached { try cleanProfile(purge: purge) }.value
                } catch {
                    show(String(localized: "The app was removed, but some data remains.") + "\n" + error.localizedDescription)
                }
                NSApp.terminate(nil)
            } catch {
                show(error.localizedDescription)
            }
        }
    }

    private static func show(_ detail: String) {
        let alert = NSAlert()
        alert.messageText = String(localized: "Uninstall rustyfiles")
        alert.informativeText = detail
        alert.runModal()
    }

    private static func restore() async throws {
        let defaults = UserDefaults.standard
        let workspace = NSWorkspace.shared
        if DefaultFileManager.isDefault {
            var arguments = ["delete", "-g", "NSFileViewer"]
            if let old = defaults.string(forKey: viewerKey), old != id,
               workspace.urlForApplication(withBundleIdentifier: old) != nil {
                arguments = ["write", "-g", "NSFileViewer", "-string", old]
            }
            let args = arguments
            try await Task.detached { try run("/usr/bin/defaults", args) }.value
        }
        defaults.removeObject(forKey: viewerKey)
        let archives = ["public.zip-archive", "org.7-zip.7-zip-archive", "com.rarlab.rar-archive"].compactMap { UTType($0) }
        for type in [UTType.folder] + archives {
            let key = "previous." + type.identifier
            if owner(type) == id {
                let old = defaults.string(forKey: key).flatMap { $0 == id ? nil : workspace.urlForApplication(withBundleIdentifier: $0) }
                let fallback = type == .folder ? "com.apple.finder" : "com.apple.archiveutility"
                guard let app = old ?? workspace.urlForApplication(withBundleIdentifier: fallback) else {
                    throw CocoaError(.fileNoSuchFile)
                }
                // Wait for macOS to ask permission. On refusal keep the backup and the app for retry.
                try await workspace.setDefaultApplication(at: app, toOpen: type)
            }
            defaults.removeObject(forKey: key)
        }
        let service = SMAppService.mainApp
        if service.status == .enabled || service.status == .requiresApproval {
            try await service.unregister()
        }
        await Task.detached { HyperDownload.unregisterBrowserHost() }.value
        NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "defaultFileManager"])
    }

    private nonisolated static func run(_ path: String, _ args: [String]) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = args
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        let errors = Pipe()
        process.standardError = errors
        try process.run()
        let detail = errors.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        if process.terminationStatus != 0 {
            let text = String(decoding: detail, as: UTF8.self)
            throw NSError(domain: "rustyfiles", code: Int(process.terminationStatus),
                          userInfo: [NSLocalizedDescriptionKey: text.isEmpty ? path : text])
        }
    }

    private nonisolated static func removeApp(_ app: URL) throws {
        let fm = FileManager.default
        // Only use Homebrew when its installed cask links to this particular copy.
        for prefix in ["/opt/homebrew", "/usr/local"] {
            let cask = URL(fileURLWithPath: prefix).appendingPathComponent("Caskroom/rustyfiles")
            guard let versions = try? fm.contentsOfDirectory(at: cask, includingPropertiesForKeys: nil, options: .skipsHiddenFiles) else { continue }
            for version in versions {
                let link = version.appendingPathComponent("rustyfiles.app")
                if link.resolvingSymlinksInPath().path == app.resolvingSymlinksInPath().path {
                    try run(prefix + "/bin/brew", ["uninstall", "--cask", "rustyfiles"])
                    return
                }
            }
        }
        try fm.trashItem(at: app, resultingItemURL: nil)
    }

    nonisolated static func profilePaths(purge: Bool) -> [String] {
        var paths = ["Logs/rustyfiles/rustyfiles.log", "Caches/com.rustyfiles.mac", "Application Support/rustyfiles/folder_sizes.json"]
        if purge {
            paths += ["HTTPStorages/com.rustyfiles.mac", "Saved Application State/com.rustyfiles.mac.savedState"]
            paths += ["app-icon", "bookmarks.json", "folder_history.json", "addons", "themes", "hyperdownload", "nearby"]
                .map { "Application Support/rustyfiles/" + $0 }
        }
        return paths
    }

    private nonisolated static func cleanProfile(purge: Bool) throws {
        let fm = FileManager.default
        let library = try fm.url(for: .libraryDirectory, in: .userDomainMask, appropriateFor: nil, create: false)
        for path in profilePaths(purge: purge) {
            let url = library.appendingPathComponent(path)
            guard fm.fileExists(atPath: url.path) else { continue }
            // Never traverse a redirected profile directory. Only known app files go to Trash.
            guard url.resolvingSymlinksInPath().path == url.standardizedFileURL.path else {
                throw CocoaError(.fileWriteNoPermission)
            }
            try fm.trashItem(at: url, resultingItemURL: nil)
        }
    }
}
