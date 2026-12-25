// From macos: swiftc Sources/RustyFiles/ColumnOrder.swift Tests/ColumnOrderTests.swift -o order-test && ./order-test
@main
struct ColumnOrderTests {
    static func main() {
        let all = ["folder", "modified", "created", "type", "size", "tags", "status"]
        var count = 0
        func check(_ actual: [String], _ expected: [String], line: UInt = #line) {
            precondition(actual == expected, "Unexpected result at line \(line): \(actual)")
            count += 1
        }
        // nothing dragged yet: the order as it always was
        check(ColumnOrder.arranged(["modified", "type", "size"], saved: [], defaults: all), ["modified", "type", "size"])
        check(ColumnOrder.arranged(["folder", "modified", "status"], saved: [], defaults: all), ["folder", "modified", "status"])
        // Size dragged to the front
        let saved = ColumnOrder.saving(["size", "modified", "type"], saved: [], defaults: all)
        check(ColumnOrder.arranged(["modified", "type", "size"], saved: saved, defaults: all), ["size", "modified", "type"])
        // a hidden column keeps its place and comes back to it
        check(saved, ["folder", "size", "created", "modified", "type", "tags", "status"])
        let off = ColumnOrder.saving(["type", "size"], saved: saved, defaults: all)
        check(ColumnOrder.arranged(["type", "size", "modified"], saved: off, defaults: all), ["type", "modified", "size"])
        // a column the saved order does not know goes after its default neighbour
        check(ColumnOrder.full(saved: ["size", "modified"], defaults: ["modified", "type", "size"]), ["size", "modified", "type"])
        // unknown and doubled entries in the preferences are dropped
        check(ColumnOrder.full(saved: ["size", "gone", "size"], defaults: ["modified", "size"]), ["modified", "size"])
        print("\(count) checks passed")
    }
}
