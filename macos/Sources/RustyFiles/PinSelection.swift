import Foundation

/// Finder's open panel gives us a selection, without membership or rank in
/// Favorites. Keep its returned order separate from the user's sorting choice (discussion #2411).
struct PinSelection: Equatable, Sendable {
    struct Identity: Hashable, Sendable {
        let device: dev_t
        let inode: ino_t
    }

    struct Item: Equatable, Sendable {
        let url: URL
        let identity: Identity?
        let duplicate: Bool
        let existing: Int?
        var eligible: Bool { identity != nil && !duplicate }
    }

    struct Result {
        let folders: [URL]
        let removed: [URL]
        let added: Int
        let failed: Int
        let skipped: Int
        let enabled: Bool
    }

    let old: [URL]
    let items: [Item]

    static func local(_ url: URL) -> Identity? {
        guard url.isFileURL, (url.host ?? "").isEmpty, url.path.hasPrefix("/"),
              !url.path.utf8.contains(0), url.path.utf8.count < Int(PATH_MAX) else { return nil }
        let parts = url.path.split(separator: "/")
        let pathKey = url.path.lowercased()
        guard parts.count <= 128, !["volumes", "network", "net", "home"].contains(parts.first?.lowercased() ?? ""),
              !pathKey.hasPrefix("/system/volumes/"), !pathKey.hasPrefix("/private/var/automount/") else { return nil }
        var info = stat()
        guard lstat("/", &info) == 0 else { return nil }
        var fs = statfs()
        var path = ""
        for part in parts {
            guard part != ".", part != "..", !Task.isCancelled else { return nil }
            path += "/" + part
            // Stop at the first link, remote mount or dataless cloud placeholder.
            guard lstat(path, &info) == 0, info.st_mode & S_IFMT == S_IFDIR,
                  info.st_flags & UInt32(bitPattern: SF_DATALESS) == 0,
                  statfs(path, &fs) == 0, fs.f_flags & UInt32(MNT_LOCAL) != 0 else { return nil }
        }
        return Identity(device: info.st_dev, inode: info.st_ino)
    }

    init?(old: [URL], source: [URL], identify: (URL) -> Identity? = local) {
        guard old.count <= 2048, source.count <= 2048 else { return nil }
        let deadline = ContinuousClock.now + .seconds(10)
        var existing = [Identity: Int]()
        for (i, url) in old.enumerated() {
            guard !Task.isCancelled, ContinuousClock.now < deadline else { return nil }
            if let key = identify(url), existing[key] == nil { existing[key] = i }
        }
        var seen = Set<Identity>()
        var items = [Item]()
        for url in source {
            guard !Task.isCancelled, ContinuousClock.now < deadline else { return nil }
            let key = identify(url)
            let duplicate = key.map { !seen.insert($0).inserted } ?? false
            items.append(Item(url: url, identity: key, duplicate: duplicate, existing: key.flatMap { existing[$0] }))
        }
        self.old = old
        self.items = items
    }

    var eligible: Set<Int> { Set(items.indices.filter { items[$0].eligible }) }

    func review(_ selected: Set<Int>, replace: Bool, preserve: Bool) -> Result {
        var retained = Set<Int>()
        var incoming = [URL]()
        var failed = 0
        var added = 0
        for (i, item) in items.enumerated() {
            if item.identity == nil { failed += 1 }
            guard selected.contains(i), item.eligible else { continue }
            if let index = item.existing {
                guard replace else { continue }
                retained.insert(index)
                incoming.append(old[index])
            } else {
                added += 1
                incoming.append(item.url)
            }
        }
        if !preserve { incoming.sort { $0.path.utf8.lexicographicallyPrecedes($1.path.utf8) } }
        let removed = replace ? old.indices.filter { !retained.contains($0) }.map { old[$0] } : []
        let folders = replace ? incoming : old + incoming
        return Result(folders: folders, removed: removed, added: added, failed: failed,
                      skipped: items.count - incoming.count - failed,
                      enabled: (!replace || failed == 0) && !folders.isEmpty && folders != old)
    }
}
