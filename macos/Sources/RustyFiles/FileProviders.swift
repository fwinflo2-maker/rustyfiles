import AppKit
import ExtensionFoundation
import ExtensionKit
import Observation

// #2526. The system owns discovery and per-extension approval. A disabled
// provider never gets a connection, even if its containing app is running.
@MainActor final class FileProviders {
    static let shared = FileProviders()
    private var monitoring: Task<Void, Never>?
    private var peers: [String: FileProviderPeer] = [:]
    private let views = NSHashTable<NSView>.weakObjects()
    private var timer: Timer?
    private var browser: NSWindowController?

    func manage() {
        if browser == nil {
            let window = NSWindow(contentViewController: EXAppExtensionBrowserViewController())
            window.title = String(localized: "Add-ons")
            window.setContentSize(NSSize(width: 580, height: 390))
            window.center()
            browser = NSWindowController(window: window)
        }
        browser?.showWindow(nil)
    }

    func configure() {
        monitoring?.cancel()
        timer?.invalidate()
        for peer in peers.values { peer.stop() }
        peers.removeAll()
        redraw()
        guard AppSettings.fileActions else { return }
        monitoring = Task {
            do {
                let point = try AppExtensionPoint(identifier: "com.rustyfiles.mac.FileActions")
                let monitor = try await AppExtensionPoint.Monitor(appExtensionPoint: point)
                for await identities in Observations({ monitor.identities }) {
                    guard !Task.isCancelled else { return }
                    for key in Array(peers.keys) where !identities.contains(where: { $0.id == key }) {
                        peers.removeValue(forKey: key)?.stop()
                    }
                    for identity in identities where peers[identity.id] == nil {
                        peers[identity.id] = FileProviderPeer(identity)
                    }
                    redraw()
                    refresh()
                }
            } catch { NSLog("File extension discovery failed: %@", error.localizedDescription) }
        }
        timer = Timer.scheduledTimer(withTimeInterval: 0.35, repeats: true) { _ in
            Task { @MainActor in FileProviders.shared.refresh() }
        }
    }

    private func refresh() {
        guard !peers.isEmpty else { return }
        var visible = Set<Data>()
        for view in views.allObjects where view.window?.isVisible == true && !view.isHiddenOrHasHiddenAncestor && !view.visibleRect.isEmpty {
            if let icon = view as? ProviderImageView, !icon.filePath.isEmpty {
                visible.insert(Data(icon.filePath.utf8))
            } else if let rows = view as? MillerRows {
                for path in rows.visibleFiles { visible.insert(Data(path.utf8)) }
            }
        }
        for peer in peers.values { peer.refresh(visible) }
    }

    func redraw() {
        for view in views.allObjects { view.needsDisplay = true }
    }

    func drawBadge(_ path: String, in view: NSView, rect: NSRect) {
        guard !path.isEmpty else { return }
        views.add(view)
        let key = Data(path.utf8)
        for id in peers.keys.sorted() {
            if let icon = peers[id]?.badges[key] {
                icon.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
                break
            }
        }
    }

    func addMenus(to menu: NSMenu, directory: URL, paths: [String], folders: [Int]) {
        guard directory.isFileURL else { return }
        let query = FileActionQuery(operation: .menu, paths: paths, directory: directory.path, folders: folders)
        for peer in peers.values {
            // Reserve a position before AppKit starts tracking. Never wait for XPC.
            let parent = NSMenuItem(title: peer.identity.localizedName, action: nil, keyEquivalent: "")
            parent.isEnabled = false
            menu.addItem(parent)
            peer.send(query) { [weak menu, weak parent, weak peer] result in
                guard let menu, let parent, let peer, parent.menu === menu else { return }
                guard let items = result?.items, !items.isEmpty else { menu.removeItem(parent); return }
                parent.image = result?.menuIcon.flatMap(FileProviderPeer.image)
                parent.submenu = peer.menu(items)
                parent.isEnabled = true
            }
        }
    }
}

final class ProviderImageView: NSImageView {
    var filePath = "" { didSet { needsDisplay = true } }
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        let edge = min(24, min(bounds.width, bounds.height) * 0.56)
        FileProviders.shared.drawBadge(filePath, in: self, rect: NSRect(x: 0, y: isFlipped ? bounds.height - edge : 0, width: edge, height: edge))
    }
}

private final class FileChangeListener: NSObject, FileChangesV1 {
    weak var owner: FileProviderPeer?
    func invalidateBadges() {
        Task { @MainActor in owner?.invalidate() }
    }
}

@MainActor private final class FileProviderPeer {
    let identity: AppExtensionIdentity
    private var process: AppExtensionProcess?
    private var connection: NSXPCConnection?
    private var launch: Task<Void, Never>?
    private var retry = Date.distantPast
    private var pending: [UUID: (FileActionResult?) -> Void] = [:]
    private var catalog: FileActionResult?
    private var expires = Date.distantPast
    private var icons: [String: NSImage] = [:]
    private var loaded = Set<Data>()
    private var busy = false
    private var revision = UUID()
    private(set) var badges: [Data: NSImage] = [:]

    init(_ identity: AppExtensionIdentity) { self.identity = identity }

    private func connect() {
        guard launch == nil, Date() >= retry else { return }
        launch = Task { [weak self, identity] in
            do {
                let process = try await AppExtensionProcess(configuration: .init(appExtensionIdentity: identity))
                guard let self, !Task.isCancelled else { process.invalidate(); return }
                self.process = process
                let connection = try process.makeXPCConnection()
                let listener = FileChangeListener()
                listener.owner = self
                connection.exportedInterface = NSXPCInterface(with: FileChangesV1.self)
                connection.exportedObject = listener
                connection.remoteObjectInterface = NSXPCInterface(with: FileActionsV1.self)
                connection.invalidationHandler = { [weak self, weak connection] in
                    Task { @MainActor in
                        if let connection, self?.connection === connection { self?.stop() }
                    }
                }
                connection.interruptionHandler = connection.invalidationHandler
                self.connection = connection
                connection.resume()
                self.launch = nil
            } catch { if !Task.isCancelled { self?.stop() } }
        }
    }

    func stop() {
        launch?.cancel()
        launch = nil
        connection?.invalidate()
        connection = nil
        process?.invalidate()
        process = nil
        retry = Date().addingTimeInterval(10)
        invalidate()
        let callbacks = pending.values
        pending.removeAll()
        for callback in callbacks { callback(nil) }
    }

    func invalidate() {
        revision = UUID()
        catalog = nil
        loaded.removeAll()
        badges.removeAll()
        FileProviders.shared.redraw()
    }

    func send(_ query: FileActionQuery, completion: @escaping (FileActionResult?) -> Void) {
        guard let connection, pending.count < 8, query.valid,
              let data = try? JSONEncoder().encode(query), data.count <= 1_048_576,
              let proxy = connection.remoteObjectProxy as? FileActionsV1 else { completion(nil); return }
        let id = UUID()
        pending[id] = completion
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
            if self?.pending[id] != nil { self?.stop() }
        }
        proxy.request(data) { [weak self] data in
            let result = data.count <= 4_194_304 ? try? JSONDecoder().decode(FileActionResult.self, from: data) : nil
            DispatchQueue.main.async { self?.pending.removeValue(forKey: id)?(result) }
        }
    }

    func refresh(_ visible: Set<Data>) {
        guard connection != nil else { connect(); return }
        guard !busy else { return }
        let generation = revision
        guard let catalog, Date() < expires else {
            busy = true
            send(.init(operation: .catalog)) { [weak self] result in
                guard let self else { return }
                busy = false
                guard revision == generation else { return }
                guard let result else { stop(); return }
                if self.catalog?.roots != result.roots || self.catalog?.icons != result.icons {
                    badges.removeAll()
                    icons = result.icons.compactMapValues(Self.image)
                    FileProviders.shared.redraw()
                }
                self.catalog = result
                expires = Date().addingTimeInterval(10)
                loaded.removeAll()
            }
            return
        }
        loaded.formIntersection(visible)
        badges = badges.filter { visible.contains($0.key) }
        let batch = visible.subtracting(loaded).prefix(128)
        loaded.formUnion(batch)
        let keys = batch.filter { key in
            catalog.roots.contains { root in
                key.elementsEqual(root.utf8) || key.starts(with: (root == "/" ? "/" : root + "/").utf8)
            }
        }
        if keys.isEmpty { return }
        busy = true
        send(.init(operation: .badges, paths: keys.map { String(decoding: $0, as: UTF8.self) })) { [weak self] result in
            guard let self else { return }
            busy = false
            guard revision == generation else { return }
            guard let ids = result?.badges, ids.count == keys.count else { stop(); return }
            for (key, id) in zip(keys, ids) { badges[key] = id.flatMap { self.icons[$0] } }
            FileProviders.shared.redraw()
        }
    }

    static func image(_ data: Data) -> NSImage? {
        guard data.count <= 65536, let bitmap = NSBitmapImageRep(data: data),
              (1...256).contains(bitmap.pixelsWide), (1...256).contains(bitmap.pixelsHigh) else { return nil }
        let image = NSImage(size: NSSize(width: 16, height: 16))
        image.addRepresentation(bitmap)
        return image
    }

    func menu(_ items: [FileActionResult.Item], depth: Int = 0) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        guard depth < 6 else { return menu }
        for item in items.prefix(128) {
            let entry = ClosureMenuItem(title: String(item.title.prefix(200))) { [weak self] in
                guard let token = item.token else { return }
                self?.send(.init(operation: .perform, token: token)) { result in
                    if result?.accepted != true { NSSound.beep() }
                }
            }
            entry.image = item.icon.flatMap(Self.image)
            if !item.children.isEmpty { entry.submenu = self.menu(item.children, depth: depth + 1) }
            menu.addItem(entry)
        }
        return menu
    }
}
