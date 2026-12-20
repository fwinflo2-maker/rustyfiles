import AppKit
import SwiftUI

@MainActor
final class PinImport: NSObject, NSWindowDelegate {
    private static let shared = PinImport()
    private var active: NSWindow?
    var saving = false

    static func show() {
        if let active = shared.active {
            active.makeKeyAndOrderFront(nil)
            return
        }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 670, height: 620),
                              styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        shared.active = window
        window.delegate = shared
        window.title = String(localized: "Import pinned folders")
        window.contentMinSize = NSSize(width: 460, height: 420)
        window.contentView = NSHostingView(rootView: PinReview(window: window, owner: shared))
        window.center()
        window.makeKeyAndOrderFront(nil)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool { !saving }

    func windowWillClose(_ notification: Notification) { active = nil }
}

private struct PinReview: View {
    weak var window: NSWindow?
    let owner: PinImport
    @State private var saving = false
    @State private var selection: PinSelection?
    @State private var checked = Set<Int>()
    @State private var replace = false
    @State private var preserve = AppSettings.preservePinOrder
    @State private var confirming = false
    @State private var working = false
    @State private var saved = false
    @State private var error = ""
    @State private var job: Task<Void, Never>?
    @State private var original: [String]?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "Finder · Manual selection")).font(.headline)
            Text(String(localized: "Choose folders from Finder Favorites. Finder does not supply the Favorites list or its order here."))
            if !saved {
                HStack {
                    Button(String(localized: "Choose folders…")) { choose(adding: false) }
                    if selection != nil {
                        Button(String(localized: "Add folders…")) { choose(adding: true) }
                    }
                }.disabled(working)
                if working { ProgressView().controlSize(.small) }
            }
            if !error.isEmpty { Text(error).foregroundStyle(.red) }
            if let selection {
                let plan = selection.review(checked, replace: replace, preserve: preserve)
                let count = plan.removed.count
                if !saved {
                    HStack {
                        Button(String(localized: "Select all")) { checked = selection.eligible }
                        Button(String(localized: "Select none")) { checked.removeAll() }
                        Spacer()
                        Toggle(String(localized: "Preserve source order"), isOn: $preserve)
                            .onChange(of: preserve) { _, value in AppSettings.preservePinOrder = value }
                    }.disabled(working)
                    List(selection.items.indices, id: \.self) { index in
                        let item = selection.items[index]
                        Toggle(isOn: Binding(get: { checked.contains(index) }, set: { on in
                            if on { checked.insert(index) } else { checked.remove(index) }
                        })) {
                            VStack(alignment: .leading) {
                                Text(verbatim: item.url.lastPathComponent).bold()
                                Text(verbatim: item.url.path).foregroundStyle(.secondary)
                                if item.duplicate { Text(String(localized: "Duplicate")) }
                                else if !item.eligible { Text(String(localized: "Unavailable or unsafe location")) }
                                else if item.existing != nil { Text(String(localized: "Already pinned")) }
                            }
                        }.disabled(!item.eligible || working)
                    }.frame(minHeight: 75)
                    Picker(String(localized: "What should happen to your current Rusty Files pins?"), selection: $replace) {
                        Text(String(localized: "Append to existing pins")).tag(false)
                        Text(String(localized: "Replace existing pins")).tag(true)
                    }.pickerStyle(.radioGroup).disabled(working)
                    if replace {
                        Text(String(localized: "Remove \(count) shortcuts? Only Rusty Files shortcuts change. Folders and Finder Favorites stay intact."))
                            .foregroundStyle(.red).bold()
                    }
                }
                Text([summary(String(localized: "Added"), plan.added), summary(String(localized: "Retained"), plan.folders.count - plan.added),
                      summary(String(localized: "Removed"), count), summary(String(localized: "Skipped"), plan.skipped),
                      summary(String(localized: "Failed"), plan.failed)].joined(separator: " · "))
                List {
                    let old = Set(selection.old)
                    ForEach(plan.folders.indices, id: \.self) { i in
                        Text(verbatim: (old.contains(plan.folders[i]) ? "= " : "+ ") + plan.folders[i].path)
                    }
                    ForEach(plan.removed.indices, id: \.self) { i in
                        Text(verbatim: "− " + plan.removed[i].path).foregroundStyle(.red)
                    }
                }.frame(minHeight: 70)
                HStack {
                    close
                    Spacer()
                    if !saved {
                        Button(replace ? String(localized: "Replace pins") : String(localized: "Append folders")) {
                            if replace { confirming = true } else { submit(selection, plan) }
                        }.disabled(working || !plan.enabled)
                        .alert(String(localized: "Remove \(count) Rusty Files shortcuts?"), isPresented: $confirming) {
                            Button(String(localized: "Cancel"), role: .cancel) {}.keyboardShortcut(.defaultAction)
                            Button(String(localized: "Replace pins"), role: .destructive) { submit(selection, plan) }
                        }
                    }
                }
            } else {
                Spacer()
                close
            }
        }
        .padding(18)
        .onDisappear { job?.cancel() }
    }

    private func summary(_ label: String, _ count: Int) -> String { "\(label) \(count)" }

    private var close: some View {
        Button(saved ? String(localized: "Close") : String(localized: "Cancel")) {
            job?.cancel()
            window?.close()
        }.keyboardShortcut(.cancelAction).disabled(saving)
    }

    private func choose(adding: Bool) {
        guard let window, !working else { return }
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.resolvesAliases = false
        panel.canCreateDirectories = false
        panel.beginSheetModal(for: window) { response in
            guard response == .OK else { return }
            let previous = adding ? selection : nil
            let retained = checked
            let urls = (previous?.items.map(\.url) ?? []) + panel.urls
            guard urls.count <= 2048, Pins.readable else {
                error = String(localized: "Could not read the selection. Choose up to 2,048 folders and retry.")
                return
            }
            let snapshot = Pins.stored
            original = snapshot
            working = true
            selection = nil
            error = ""
            replace = false
            job = Task {
                let worker = Task.detached {
                    PinSelection(old: Pins.folders(snapshot), source: urls)
                }
                let result = await withTaskCancellationHandler { await worker.value } onCancel: { worker.cancel() }
                guard !Task.isCancelled else { return }
                working = false
                guard let result, !result.items.isEmpty else {
                    error = String(localized: "Could not read the selection. Choose up to 2,048 folders and retry.")
                    return
                }
                selection = result
                checked = result.eligible.filter { i in
                    i >= (previous?.items.count ?? 0) || retained.contains(i)
                }
            }
        }
    }

    private func submit(_ review: PinSelection, _ plan: PinSelection.Result) {
        guard plan.enabled, !working, !saved else { return }
        working = true
        let snapshot = original
        job = Task {
            let worker = Task.detached {
                PinSelection(old: Pins.folders(snapshot), source: review.items.map(\.url))
            }
            let fresh = await withTaskCancellationHandler { await worker.value } onCancel: { worker.cancel() }
            guard !Task.isCancelled else { return }
            defer { working = false }
            guard fresh == review, preserve == AppSettings.preservePinOrder, window?.isVisible == true else {
                error = String(localized: "Folders changed or saving failed. Choose folders again to refresh.")
                selection = nil
                return
            }
            saving = true
            owner.saving = true
            defer { saving = false; owner.saving = false }
            guard await Pins.commit(plan.folders, replacing: snapshot, current: review.old) else {
                error = String(localized: "Folders changed or saving failed. Choose folders again to refresh.")
                selection = nil
                return
            }
            saved = true
        }
    }
}
