import AlenaKit
import SwiftUI

enum WidgetKind: String, CaseIterable, Identifiable {
    case today, workspace, agents, approval, report, assistant, focus, notes

    var id: String { rawValue }

    var title: String {
        switch self {
        case .today: L("Today", "Hari ini")
        case .workspace: L("Workspaces", "Workspace")
        case .agents: L("Agents", "Agent")
        case .approval: L("Attention", "Perhatian")
        case .report: L("Reports", "Laporan")
        case .assistant: L("Assistant", "Asisten")
        case .focus: L("Focus", "Fokus")
        case .notes: L("Notes", "Catatan")
        }
    }

    var size: (NSSize, NSSize) {
        switch self {
        case .today: (NSSize(width: 300, height: 340), NSSize(width: 200, height: 160))
        case .workspace: (NSSize(width: 260, height: 260), NSSize(width: 180, height: 120))
        case .agents: (NSSize(width: 300, height: 250), NSSize(width: 200, height: 140))
        case .approval: (NSSize(width: 380, height: 280), NSSize(width: 220, height: 120))
        case .report: (NSSize(width: 340, height: 300), NSSize(width: 200, height: 150))
        case .assistant: (NSSize(width: 360, height: 380), NSSize(width: 280, height: 180))
        case .focus: (NSSize(width: 220, height: 150), NSSize(width: 160, height: 96))
        case .notes: (NSSize(width: 300, height: 280), NSSize(width: 200, height: 150))
        }
    }
}

final class WidgetPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
}

/// Only the header drags the window, so clicks in the content stay clicks.
struct DragHandle: NSViewRepresentable {
    let locked: Bool
    final class Handle: NSView {
        var locked = false
        override func mouseDown(with event: NSEvent) { if !locked { window?.performDrag(with: event) } }
    }
    func makeNSView(context _: Context) -> Handle { Handle() }
    func updateNSView(_ view: Handle, context _: Context) { view.locked = locked }
}

struct WidgetHost: View {
    @EnvironmentObject var store: AppStore
    let kind: WidgetKind
    let locked: Bool
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(kind.title).font(.headline)
                if store.connection != .online { Image(systemName: "bolt.horizontal.circle").accessibilityLabel(L("Disconnected", "Terputus")) }
                Spacer()
                Button(action: close) { Image(systemName: "xmark") }.buttonStyle(.plain)
                    .accessibilityLabel(L("Hide widget", "Sembunyikan widget"))
            }
            .padding(8)
            .background(DragHandle(locked: locked))
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
    }

    @ViewBuilder private var content: some View {
        switch kind {
        case .today: TaskListScreen(scope: .today)
        case .workspace:
            List(store.workspaces) { w in
                HStack {
                    Text(verbatim: w.name)
                    Spacer()
                    Text(L("\(w.openCount ?? 0) open", "\(w.openCount ?? 0) terbuka")).foregroundStyle(.secondary)
                }
            }.scrollContentBackground(.hidden)
        case .agents:
            List(store.agents) { agent in
                HStack {
                    Text(verbatim: agent.displayName)
                    Spacer()
                    AgentStateLabel(agent: agent)
                }
            }
            .overlay { if store.agents.isEmpty { EmptyHint(text: L("No agents linked.", "Belum ada agent.")) } }
        case .approval: DecisionsScreen()
        case .report:
            List(store.runs.filter { $0.latestReportId != nil }.prefix(10).map { $0 }) { RunRow(run: $0) }
                .overlay { if !store.runs.contains(where: { $0.latestReportId != nil }) { EmptyHint(text: L("No reports yet.", "Belum ada laporan.")) } }
        case .assistant: AssistantScreen(compact: true)
        case .focus: FocusView()
        case .notes: NotesWidget()
        }
    }
}

struct NotesWidget: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var notes = Box<[Note]>([])
    @StateObject private var text = Box("")

    var body: some View {
        VStack {
            TextField(L("Quick note…", "Catatan cepat…"), text: $text.v).onSubmit {
                guard let inbox = store.inbox?.id, !text.v.isEmpty else { return }
                Task {
                    if await store.send("notes.save", ["workspace_id": inbox, "title": String(text.v.prefix(200)), "body": text.v]) { text.v = "" }
                }
            }
            List(notes.v.prefix(10).map { $0 }) { Text(verbatim: $0.title) }
        }
        .padding(.horizontal, 8)
        .task(id: store.revision) { notes.v = await store.fetch(Page<Note>.self, "notes.list")?.items ?? [] }
    }
}

/// One panel per saved widget instance. The daemon holds the layout; this mirrors it.
@MainActor
final class WidgetController: NSObject, ObservableObject, NSWindowDelegate {
    private let store: AppStore
    private var panels: [String: WidgetPanel] = [:]
    private var rendered: [String: String] = [:]
    private var saving: [String: Task<Void, Never>] = [:]
    /// Menu bar "hide all" leaves the saved layout untouched.
    @Published var hidden = false { didSet { sync() } }

    init(store: AppStore) {
        self.store = store
        super.init()
        NotificationCenter.default.addObserver(self, selector: #selector(screensChanged), name: NSApplication.didChangeScreenParametersNotification, object: nil)
    }

    func isShown(_ kind: WidgetKind) -> Bool { store.widgets.contains { $0.widgetType == kind.rawValue && $0.visible != 0 } }

    func setShown(_ kind: WidgetKind, _ shown: Bool) {
        if let existing = store.widgets.first(where: { $0.widgetType == kind.rawValue }) {
            save(existing, visible: shown)
        } else if shown {
            let area = (NSScreen.main ?? NSScreen.screens[0]).visibleFrame
            let offset = Double(store.widgets.count) * 28
            let size = kind.size.0
            let frame = WidgetFrame(x: area.minX + 40 + offset, y: area.maxY - size.height - 40 - offset, w: size.width, h: size.height)
            let params: [String: Any] = [
                "widget_type": kind.rawValue, "visible": true, "locked": false, "mode": "desktop",
                "display_ref": NSScreen.main?.displayUUID ?? "", "frame": ["x": frame.x, "y": frame.y, "w": frame.w, "h": frame.h], "config": [:] as [String: Any],
            ]
            Task { await store.send("widgets.upsert", params) }
        }
    }

    func update(_ instance: WidgetInstance, mode: String? = nil, locked: Bool? = nil) {
        save(instance, mode: mode, locked: locked)
    }

    private func save(_ w: WidgetInstance, visible: Bool? = nil, mode: String? = nil, locked: Bool? = nil, frame: WidgetFrame? = nil, display: String? = nil) {
        let f = frame ?? w.frame
        var params: [String: Any] = [
            "id": w.id, "widget_type": w.widgetType, "visible": visible ?? (w.visible != 0), "locked": locked ?? (w.locked != 0),
            "mode": mode ?? w.mode, "display_ref": display ?? w.displayRef ?? "",
            "frame": ["x": f.x, "y": f.y, "w": f.w, "h": f.h], "config": [:] as [String: Any], "expected_version": w.version,
        ]
        if let workspace = w.workspaceId { params["workspace_id"] = workspace }
        Task { await store.send("widgets.upsert", params) }
    }

    /// Move off-screen frames back into view without overwriting the saved layout.
    private func visibleRect(_ w: WidgetInstance) -> NSRect {
        var rect = NSRect(x: w.frame.x, y: w.frame.y, width: w.frame.w, height: w.frame.h)
        let screen = NSScreen.screens.first { $0.displayUUID == w.displayRef } ?? NSScreen.main ?? NSScreen.screens.first
        guard let area = screen?.visibleFrame else { return rect }
        if !NSScreen.screens.contains(where: { $0.visibleFrame.intersects(rect.insetBy(dx: 20, dy: 20)) }) {
            rect.origin = NSPoint(x: area.minX + 40, y: area.maxY - rect.height - 40)
        }
        rect.size.width = min(rect.width, area.width)
        rect.size.height = min(rect.height, area.height)
        return rect
    }

    func sync() {
        let wanted = hidden ? [] : store.widgets.filter { $0.visible != 0 && WidgetKind(rawValue: $0.widgetType) != nil }
        for (id, panel) in panels where !wanted.contains(where: { $0.id == id }) {
            panel.delegate = nil
            panel.orderOut(nil)
            panels[id] = nil
            rendered[id] = nil
        }
        for w in wanted {
            guard let kind = WidgetKind(rawValue: w.widgetType) else { continue }
            let panel = panels[w.id] ?? WidgetPanel(contentRect: visibleRect(w), styleMask: [.borderless, .nonactivatingPanel, .resizable], backing: .buffered, defer: false)
            let signature = "\(w.locked)-\(w.mode)-\(store.flag("widgets_all_spaces", default: true))"
            if rendered[w.id] != signature {
                rendered[w.id] = signature
                panel.isOpaque = false
                panel.backgroundColor = .clear
                panel.hasShadow = true
                panel.hidesOnDeactivate = false
                panel.isReleasedWhenClosed = false
                panel.minSize = kind.size.1
                panel.styleMask = w.locked != 0 ? [.borderless, .nonactivatingPanel] : [.borderless, .nonactivatingPanel, .resizable]
                // Desktop mode sits just above the desktop icons and below ordinary windows.
                panel.level = w.mode == "floating" ? .floating : NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)
                var behavior: NSWindow.CollectionBehavior = [.ignoresCycle]
                behavior.insert(store.flag("widgets_all_spaces", default: true) ? .canJoinAllSpaces : .moveToActiveSpace)
                if w.mode != "floating" { behavior.insert(.stationary) }
                panel.collectionBehavior = behavior
                let id = w.id
                panel.contentView = NSHostingView(rootView: WidgetHost(kind: kind, locked: w.locked != 0) { [weak self] in
                    guard let self, let current = self.store.widgets.first(where: { $0.id == id }) else { return }
                    self.save(current, visible: false)
                }.environmentObject(store).environmentObject(self))
                panel.identifier = NSUserInterfaceItemIdentifier(w.id)
                panel.delegate = self
                panel.orderFrontRegardless()
                panels[w.id] = panel
            }
        }
    }

    @objc private func screensChanged() {
        for w in store.widgets where panels[w.id] != nil { panels[w.id]?.setFrame(visibleRect(w), display: true) }
    }

    nonisolated func windowDidMove(_ note: Notification) { geometryChanged(note) }
    nonisolated func windowDidEndLiveResize(_ note: Notification) { geometryChanged(note) }

    private nonisolated func geometryChanged(_ note: Notification) {
        MainActor.assumeIsolated {
            guard let panel = note.object as? NSPanel, let id = panel.identifier?.rawValue, NSEvent.pressedMouseButtons != 0 || panel.inLiveResize == false else { return }
            saving[id]?.cancel()
            saving[id] = Task { [weak self] in
                // Debounce: one write after the drag settles.
                try? await Task.sleep(for: .milliseconds(600))
                guard !Task.isCancelled, let self, let w = self.store.widgets.first(where: { $0.id == id }) else { return }
                let r = panel.frame
                let frame = WidgetFrame(x: r.minX, y: r.minY, w: r.width, h: r.height)
                if abs(frame.x - w.frame.x) + abs(frame.y - w.frame.y) + abs(frame.w - w.frame.w) + abs(frame.h - w.frame.h) > 1 {
                    self.save(w, frame: frame, display: panel.screen?.displayUUID)
                }
            }
        }
    }
}

extension NSScreen {
    var displayUUID: String? {
        guard let number = deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber,
              let uuid = CGDisplayCreateUUIDFromDisplayID(number.uint32Value)?.takeRetainedValue() else { return nil }
        return CFUUIDCreateString(nil, uuid) as String
    }
}
