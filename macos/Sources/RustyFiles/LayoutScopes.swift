import AppKit

/// Only explicit style choices participate in precedence. Changing sort order never
/// moves an existing choice to the front.
struct LayoutScope: Codable, Equatable {
    enum Kind: String, Codable, CaseIterable {
        case folder, tree, volume, all

        var title: String {
            switch self {
            case .folder: String(localized: "This folder only")
            case .tree: String(localized: "This folder and its subfolders")
            case .volume: String(localized: "All folders on this volume")
            case .all: String(localized: "All folders on all volumes")
            }
        }
    }

    struct Target: Equatable {
        let volume: String
        let path: [String]

        static func resolve(_ url: URL) -> Target? {
            let values = try? url.resourceValues(forKeys: [.volumeUUIDStringKey, .volumeURLKey, .volumeSupportsCaseSensitiveNamesKey,
                                                          .isDirectoryKey, .isSymbolicLinkKey])
            guard values?.isDirectory == true, values?.isSymbolicLink == false,
                  let id = values?.volumeUUIDString, !id.isEmpty, let root = values?.volume else { return nil }
            let components = url.pathComponents
            guard components.starts(with: root.pathComponents) else { return nil }
            let relative = components.dropFirst(root.pathComponents.count)
            guard !relative.contains("..") else { return nil }
            return Target(volume: id, path: relative.map { values?.volumeSupportsCaseSensitiveNames == false ? $0.lowercased() : $0 })
        }
    }

    let kind: Kind
    let volume: String
    let path: [String]
    let style: String

    init(_ kind: Kind, at target: Target, mode: ViewMode) {
        self.kind = kind
        volume = kind == .all ? "" : target.volume
        path = kind == .folder || kind == .tree ? target.path : []
        style = mode.rawValue
    }

    func matches(_ target: Target) -> Bool {
        if kind == .all { return true }
        guard volume == target.volume else { return false }
        return kind == .volume || (kind == .tree ? target.path.starts(with: path) : target.path == path)
    }

    func replacing(in rules: [Self]) -> [Self] {
        var next = rules.filter { $0.kind != kind || $0.volume != volume || $0.path != path }
        if next.count >= 2000 { next.remove(at: next.firstIndex { $0.kind == .folder } ?? 0) }
        next.append(self)
        return next
    }
}

extension AppSettings {
    static var layoutRules: [LayoutScope]? {
        guard let stored = UserDefaults.standard.object(forKey: "layoutRules") else { return [] }
        guard let data = stored as? Data else { return nil }
        guard let rules = try? JSONDecoder().decode([LayoutScope].self, from: data), rules.count <= 2000,
              rules.allSatisfy({ ViewMode(rawValue: $0.style) != nil && ($0.kind == .all || !$0.volume.isEmpty) })
        else { return nil }
        return rules
    }

    static func saveLayoutRules(_ rules: [LayoutScope]) {
        guard let data = try? JSONEncoder().encode(rules) else { return }
        UserDefaults.standard.set(data, forKey: "layoutRules")
        NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "layoutRules"])
    }
}
