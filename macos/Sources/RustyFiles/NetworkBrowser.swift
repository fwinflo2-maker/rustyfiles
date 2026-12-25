import AppKit

/// Discovers local SMB servers via Bonjour (`_smb._tcp.`) and lets the user connect to them.
@MainActor
final class NetworkBrowserWindow: NSWindowController, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate, NetServiceBrowserDelegate, NetServiceDelegate {
    private static var shared: NetworkBrowserWindow?

    static func show() {
        let ctrl = shared ?? NetworkBrowserWindow()
        shared = ctrl
        ctrl.window?.center()
        ctrl.showWindow(nil)
        ctrl.window?.makeKeyAndOrderFront(nil)
        ctrl.startBrowsing()
    }

    private let browser = NetServiceBrowser()
    private var services: [NetService] = []
    private let table = NSTableView()
    private let status = NSTextField(labelWithString: String(localized: "Searching local network for SMB servers…"))
    private let spinner = NSProgressIndicator()
    private let connectBtn = NSButton(title: String(localized: "Connect"), target: nil, action: nil)

    private init() {
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 420, height: 320),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.title = String(localized: "Network")
        win.minSize = NSSize(width: 340, height: 240)
        super.init(window: win)
        win.delegate = self
        browser.delegate = self
        buildUI(in: win)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func buildUI(in win: NSWindow) {
        let root = NSView(frame: win.contentLayoutRect)
        root.autoresizingMask = [.width, .height]
        win.contentView = root

        let col = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("server"))
        col.title = String(localized: "SMB Servers")
        table.addTableColumn(col)
        table.headerView = nil
        table.rowHeight = 28
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(connectSelected)

        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        scroll.translatesAutoresizingMaskIntoConstraints = false

        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.translatesAutoresizingMaskIntoConstraints = false

        status.font = .systemFont(ofSize: 12)
        status.textColor = .secondaryLabelColor
        status.translatesAutoresizingMaskIntoConstraints = false

        connectBtn.bezelStyle = .rounded
        connectBtn.keyEquivalent = "\r"
        connectBtn.isEnabled = false
        connectBtn.target = self
        connectBtn.action = #selector(connectSelected)
        connectBtn.translatesAutoresizingMaskIntoConstraints = false

        let refreshBtn = NSButton(title: String(localized: "Refresh"), target: self, action: #selector(refresh))
        refreshBtn.bezelStyle = .rounded
        refreshBtn.translatesAutoresizingMaskIntoConstraints = false

        root.addSubview(scroll)
        root.addSubview(spinner)
        root.addSubview(status)
        root.addSubview(refreshBtn)
        root.addSubview(connectBtn)

        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: root.topAnchor, constant: 14),
            scroll.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 14),
            scroll.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -14),
            scroll.bottomAnchor.constraint(equalTo: connectBtn.topAnchor, constant: -12),

            spinner.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 14),
            spinner.centerYAnchor.constraint(equalTo: connectBtn.centerYAnchor),

            status.leadingAnchor.constraint(equalTo: spinner.trailingAnchor, constant: 8),
            status.centerYAnchor.constraint(equalTo: connectBtn.centerYAnchor),
            status.trailingAnchor.constraint(lessThanOrEqualTo: refreshBtn.leadingAnchor, constant: -8),

            connectBtn.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -14),
            connectBtn.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -12),

            refreshBtn.trailingAnchor.constraint(equalTo: connectBtn.leadingAnchor, constant: -8),
            refreshBtn.centerYAnchor.constraint(equalTo: connectBtn.centerYAnchor),
        ])
    }

    private func startBrowsing() {
        browser.stop()
        services.removeAll()
        table.reloadData()
        connectBtn.isEnabled = false
        spinner.isHidden = false
        spinner.startAnimation(nil)
        status.stringValue = String(localized: "Searching local network for SMB servers…")
        browser.searchForServices(ofType: "_smb._tcp.", inDomain: "local.")
    }

    @objc private func refresh() { startBrowsing() }

    @objc private func connectSelected() {
        let row = table.selectedRow
        guard row >= 0, row < services.count else { return }
        let svc = services[row]
        if let host = svc.hostName, !host.isEmpty {
            openSMB(host: host, port: svc.port)
        } else {
            svc.delegate = self
            svc.resolve(withTimeout: 5)
        }
    }

    private func openSMB(host: String, port: Int) {
        let clean = host.hasSuffix(".") ? String(host.dropLast()) : host
        let urlStr = (port > 0 && port != 445) ? "smb://\(clean):\(port)" : "smb://\(clean)"
        if let url = URL(string: urlStr) {
            NSWorkspace.shared.open(url)
        }
    }

    func windowWillClose(_ notification: Notification) {
        browser.stop()
        spinner.stopAnimation(nil)
    }

    // MARK: NSTableView

    func numberOfRows(in tableView: NSTableView) -> Int { services.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let id = NSUserInterfaceItemIdentifier("srv")
        let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? NSTableCellView) ?? {
            let v = NSTableCellView()
            v.identifier = id
            let img = NSImageView()
            img.image = NSImage(systemSymbolName: "server.rack", accessibilityDescription: nil)
            img.translatesAutoresizingMaskIntoConstraints = false
            let tf = NSTextField(labelWithString: "")
            tf.font = .systemFont(ofSize: 13)
            tf.translatesAutoresizingMaskIntoConstraints = false
            v.addSubview(img)
            v.addSubview(tf)
            v.imageView = img
            v.textField = tf
            NSLayoutConstraint.activate([
                img.leadingAnchor.constraint(equalTo: v.leadingAnchor, constant: 6),
                img.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                img.widthAnchor.constraint(equalToConstant: 16),
                img.heightAnchor.constraint(equalToConstant: 16),
                tf.leadingAnchor.constraint(equalTo: img.trailingAnchor, constant: 8),
                tf.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                tf.trailingAnchor.constraint(equalTo: v.trailingAnchor, constant: -6),
            ])
            return v
        }()
        cell.textField?.stringValue = services[row].name
        return cell
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        connectBtn.isEnabled = table.selectedRow >= 0
    }

    // MARK: NetServiceBrowserDelegate

    nonisolated func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        Task { @MainActor in
            if !self.services.contains(where: { $0.name == service.name }) {
                self.services.append(service)
                self.services.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
            }
            if !moreComing {
                self.table.reloadData()
                self.status.stringValue = "\(self.services.count) SMB server(s)"
            }
        }
    }

    nonisolated func netServiceBrowser(_ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        Task { @MainActor in
            self.services.removeAll { $0.name == service.name }
            if !moreComing {
                self.table.reloadData()
                self.status.stringValue = "\(self.services.count) SMB server(s)"
            }
        }
    }

    nonisolated func netServiceDidResolveAddress(_ sender: NetService) {
        let host = sender.hostName ?? ""
        let port = sender.port
        Task { @MainActor in
            if !host.isEmpty { self.openSMB(host: host, port: port) }
        }
    }
}
