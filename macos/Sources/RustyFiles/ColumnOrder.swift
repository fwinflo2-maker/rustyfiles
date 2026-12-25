/// The order the Details columns stand in once their headers have been dragged. Name is not
/// part of it: it is always first, as in Finder. The full order keeps the columns that are
/// turned off too, so one turned on again comes back where it was.
enum ColumnOrder {
    /// Every column once: the saved ones as saved, then each the saved order does not know,
    /// after the column that comes before it by default.
    static func full(saved: [String], defaults: [String]) -> [String] {
        var order: [String] = []
        for c in saved where defaults.contains(c) && !order.contains(c) { order.append(c) }
        for (i, c) in defaults.enumerated() where !order.contains(c) {
            let before = defaults[..<i].last { order.contains($0) }
            order.insert(c, at: before.flatMap { order.firstIndex(of: $0) }.map { $0 + 1 } ?? 0)
        }
        return order
    }

    /// The columns shown, in the order to show them.
    static func arranged(_ shown: [String], saved: [String], defaults: [String]) -> [String] {
        full(saved: saved, defaults: defaults).filter(shown.contains)
    }

    /// The full order after the shown columns were dragged into `shown`'s order: they take
    /// each other's places, the hidden ones stay where they are.
    static func saving(_ shown: [String], saved: [String], defaults: [String]) -> [String] {
        var rest = shown[...]
        return full(saved: saved, defaults: defaults).map { shown.contains($0) ? rest.popFirst() ?? $0 : $0 }
    }
}
