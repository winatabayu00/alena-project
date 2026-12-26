import AlenaKit
import SwiftUI

enum WidgetKind: String, CaseIterable, Identifiable {
    case today, workspace, assistant, agents, activity, approval, report, focus, notes

    var id: String { rawValue }

    var title: String {
        switch self {
        case .today: "Today"
        case .workspace: "Workspaces"
        case .agents: "Agents"
        case .approval: L("Attention", "Perhatian")
        case .report: L("Reports", "Laporan")
        case .assistant: "Personal assistant"
        case .activity: L("Activity", "Aktivitas")
        case .focus: L("Focus", "Fokus")
        case .notes: L("Notes", "Catatan")
        }
    }

    var icon: String {
        switch self {
        case .today: "checklist"
        case .workspace: "folder"
        case .assistant: "bird"
        case .agents: "cpu"
        case .activity: "waveform.path.ecg"
        case .approval: "exclamationmark.shield"
        case .report: "doc.text"
        case .focus: "timer"
        case .notes: "note.text"
        }
    }

    /// Default and minimum size in points (UI_DESIGN_SPEC §3).
    var size: (NSSize, NSSize) {
        switch self {
        case .today: (NSSize(width: 300, height: 420), NSSize(width: 250, height: 200))
        case .workspace: (NSSize(width: 300, height: 250), NSSize(width: 250, height: 140))
        case .assistant: (NSSize(width: 450, height: 660), NSSize(width: 350, height: 320))
        case .agents: (NSSize(width: 300, height: 440), NSSize(width: 250, height: 180))
        case .activity: (NSSize(width: 300, height: 200), NSSize(width: 250, height: 120))
        case .approval: (NSSize(width: 380, height: 280), NSSize(width: 250, height: 140))
        case .report: (NSSize(width: 340, height: 300), NSSize(width: 250, height: 150))
        case .focus: (NSSize(width: 250, height: 170), NSSize(width: 180, height: 120))
        case .notes: (NSSize(width: 300, height: 280), NSSize(width: 250, height: 150))
        }
    }
}

/// Centered at the top of the screen; two rows of three when six cards do not fit side by side.
func navigationFrame(in area: NSRect) -> NSRect {
    let full = 2 * Theme.sideWidth + Theme.assistantWidth + 2 * Theme.gap
    let wide = area.width >= 6 * 150 + 5 * 12
    let width = min(full, area.width - 24), height: CGFloat = wide ? 72 : 156
    return NSRect(x: area.midX - width / 2, y: area.maxY - 8 - height, width: width, height: height)
}

/// Three columns as in the reference; narrower screens shrink, then drop to two columns.
func defaultLayout(in area: NSRect, pill: Bool) -> [WidgetKind: NSRect] {
    let wide = area.width >= 2 * Theme.sideWidth + Theme.assistantWidth + 2 * Theme.gap + 2 * Theme.outerMargin
    let side: CGFloat = wide ? Theme.sideWidth : 250
    let center: CGFloat = wide ? Theme.assistantWidth : 350
    let three = area.width >= 2 * side + center + 2 * Theme.gap
    let total = three ? 2 * side + center + 2 * Theme.gap : side + center + Theme.gap
    let left = area.minX + max(0, (area.width - total) / 2)
    // Room above the columns for the navigation bar, then the status pill.
    let top = navigationFrame(in: area).minY - (pill ? 60 : Theme.gap)
    let room = top - area.minY - 12
    func fit(_ first: CGFloat, _ second: CGFloat) -> (CGFloat, CGFloat) {
        let scale = min(1, (room - Theme.gap) / (first + second))
        return (first * scale, second * scale)
    }
    let (today, workspaces) = fit(420, 250)
    var frames: [WidgetKind: NSRect] = [
        .today: NSRect(x: left, y: top - today, width: side, height: today),
        .workspace: NSRect(x: left, y: top - today - Theme.gap - workspaces, width: side, height: workspaces),
        .assistant: NSRect(x: left + side + Theme.gap, y: top - min(660, room), width: center, height: min(660, room)),
    ]
    if three {
        let (agents, activity) = fit(440, 200)
        let x = left + side + center + 2 * Theme.gap
        frames[.agents] = NSRect(x: x, y: top - agents, width: side, height: agents)
        frames[.activity] = NSRect(x: x, y: top - agents - Theme.gap - activity, width: side, height: activity)
    }
    return frames
}

final class WidgetPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
}

/// A widget is rarely the key window, so its first click must already act.
final class FirstClickView<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }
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
    @StateObject private var hovering = Box(false)
    let kind: WidgetKind
    let locked: Bool
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: kind.icon)
                Text(verbatim: kind.title).font(.headline)
                Spacer()
                trailing
                if hovering.v {
                    Button(action: close) { Image(systemName: "xmark") }.buttonStyle(.plain)
                        .accessibilityLabel(L("Hide widget", "Sembunyikan widget"))
                }
            }
            .padding(.horizontal, 20).frame(height: 56)
            .background(DragHandle(locked: locked))
            Theme.separator.frame(height: 1)
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .foregroundStyle(Theme.text)
        .tint(Theme.mint)
        .background(Theme.panel)
        .clipShape(RoundedRectangle(cornerRadius: Theme.widgetRadius))
        .overlay(RoundedRectangle(cornerRadius: Theme.widgetRadius).stroke(Theme.border, lineWidth: 1))
        .environment(\.colorScheme, .dark)
        .onHover { hovering.v = $0 }
        // Lets VoiceOver (and UI tests) tell one widget from another.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("widget-\(kind.rawValue)")
        .accessibilityLabel(kind.title)
    }

    @ViewBuilder private var trailing: some View {
        if store.connection != .online {
            Pill(text: L("Offline", "Terputus"), background: Theme.errorBackground, foreground: Theme.errorText)
        } else {
            switch kind {
            case .today: Text(verbatim: "\(store.today.completed ?? 0)/\(store.today.total ?? 0)").foregroundStyle(Theme.muted).monospacedDigit()
            case .agents: Text(verbatim: store.agents.first?.connectionName ?? "").foregroundStyle(Theme.muted)
            case .assistant: if store.demo { Pill(text: "Demo", background: Theme.successBackground, foreground: Theme.mint) }
            default: EmptyView()
            }
        }
    }

    @ViewBuilder private var content: some View {
        switch kind {
        case .today: TodayWidget()
        case .workspace: WorkspacesWidget()
        case .assistant: AssistantWidget()
        case .agents: AgentsWidget()
        case .activity: ActivityWidget()
        case .approval: DecisionsScreen().scrollContentBackground(.hidden)
        case .report:
            List(store.runs.filter { $0.latestReportId != nil }.prefix(10).map { $0 }) { RunRow(run: $0) }
                .scrollContentBackground(.hidden)
                .overlay { if !store.runs.contains(where: { $0.latestReportId != nil }) { EmptyHint(text: L("No reports yet.", "Belum ada laporan.")) } }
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
    private var navigation: WidgetPanel?
    /// Which of the six views the assistant widget shows. Only a view: it changes no task or run.
    @Published var route = Route(rawValue: UserDefaults.standard.string(forKey: "route") ?? "") ?? .plan {
        didSet { UserDefaults.standard.set(route.rawValue, forKey: "route") }
    }
    /// Menu bar "hide all" leaves the saved layout untouched.
    @Published var hidden = false { didSet { sync() } }

    init(store: AppStore) {
        self.store = store
        super.init()
        NotificationCenter.default.addObserver(self, selector: #selector(screensChanged), name: NSApplication.didChangeScreenParametersNotification, object: nil)
    }

    var profile: String { store.string("layout_profile") ?? "default" }
    /// Widgets of the chosen layout profile.
    var instances: [WidgetInstance] { store.widgets.filter { ($0.layoutProfile ?? "default") == profile } }

    func isShown(_ kind: WidgetKind) -> Bool { instances.contains { $0.widgetType == kind.rawValue && $0.visible != 0 } }

    /// Put the given widgets where the reference has them, creating the ones not there yet.
    func arrange(_ kinds: [WidgetKind]) {
        guard let screen = NSScreen.main ?? NSScreen.screens.first else { return }
        let layout = defaultLayout(in: screen.visibleFrame, pill: store.flag("island"))
        for kind in kinds {
            guard let r = layout[kind] else { continue }
            let frame = WidgetFrame(x: r.minX, y: r.minY, w: r.width, h: r.height)
            if let existing = instances.first(where: { $0.widgetType == kind.rawValue }) {
                save(existing, visible: true, frame: frame, display: screen.displayUUID)
            } else {
                create(kind, frame: frame)
            }
        }
    }

    #if DEBUG
    /// Draws our own panels into one PNG for visual review, without any screen capture.
    func snapshot(to url: URL) {
        let shown = (Array(panels.values) + [navigation].compactMap { $0 }).filter(\.isVisible)
        guard let first = shown.first else { return }
        let bounds = shown.reduce(first.frame) { $0.union($1.frame) }.insetBy(dx: -24, dy: -24)
        let image = NSImage(size: bounds.size)
        let parts = shown.compactMap { panel -> (NSBitmapImageRep, NSRect)? in
            guard let view = panel.contentView, let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
            view.cacheDisplay(in: view.bounds, to: bitmap)
            return (bitmap, panel.frame.offsetBy(dx: -bounds.minX, dy: -bounds.minY))
        }
        image.lockFocus()
        NSGradient(colors: [NSColor(Theme.backgroundStart), NSColor(Theme.backgroundMiddle), NSColor(Theme.backgroundEnd)])?
            .draw(in: NSRect(origin: .zero, size: bounds.size), angle: -45)
        for (bitmap, frame) in parts { bitmap.draw(in: frame) }
        image.unlockFocus()
        if let data = image.tiffRepresentation, let png = NSBitmapImageRep(data: data)?.representation(using: .png, properties: [:]) {
            try? png.write(to: url)
        }
    }
    #endif

    func resetLayout() {
        arrange(instances.filter { $0.visible != 0 }.compactMap { WidgetKind(rawValue: $0.widgetType) })
    }

    private func create(_ kind: WidgetKind, frame: WidgetFrame) {
        let params: [String: Any] = [
            "widget_type": kind.rawValue, "layout_profile": profile, "visible": true, "locked": false, "mode": "desktop",
            "display_ref": NSScreen.main?.displayUUID ?? "", "frame": ["x": frame.x, "y": frame.y, "w": frame.w, "h": frame.h], "config": [:] as [String: Any],
        ]
        Task { await store.send("widgets.upsert", params) }
    }

    func setShown(_ kind: WidgetKind, _ shown: Bool) {
        if let existing = instances.first(where: { $0.widgetType == kind.rawValue }) {
            save(existing, visible: shown)
        } else if shown, let screen = NSScreen.main ?? NSScreen.screens.first {
            let area = screen.visibleFrame
            let offset = Double(store.widgets.count) * 28
            let size = kind.size.0
            let r = defaultLayout(in: area, pill: store.flag("island"))[kind] ?? NSRect(x: area.minX + 40 + offset, y: area.maxY - size.height - 40 - offset, width: size.width, height: size.height)
            create(kind, frame: WidgetFrame(x: r.minX, y: r.minY, w: r.width, h: r.height))
        }
    }

    func update(_ instance: WidgetInstance, mode: String? = nil, locked: Bool? = nil) {
        save(instance, mode: mode, locked: locked)
    }

    private func save(_ w: WidgetInstance, visible: Bool? = nil, mode: String? = nil, locked: Bool? = nil, frame: WidgetFrame? = nil, display: String? = nil) {
        let f = frame ?? w.frame
        var params: [String: Any] = [
            "id": w.id, "widget_type": w.widgetType, "layout_profile": w.layoutProfile ?? "default", "visible": visible ?? (w.visible != 0), "locked": locked ?? (w.locked != 0),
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

    /// Clicking a menu shows its view, bringing the assistant widget back if it was hidden.
    func open(_ route: Route) {
        self.route = route
        if !isShown(.assistant) { setShown(.assistant, true) }
    }

    /// The bar is part of the workspace: there when widgets are, never above other apps, never draggable.
    private func syncNavigation(visible: Bool) {
        guard visible, let screen = NSScreen.main ?? NSScreen.screens.first else {
            navigation?.orderOut(nil)
            navigation = nil
            return
        }
        let frame = navigationFrame(in: screen.visibleFrame)
        if let navigation {
            if navigation.frame != frame { navigation.setFrame(frame, display: true) }
            return
        }
        let panel = WidgetPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.level = desktopLevel
        panel.collectionBehavior = [.ignoresCycle, .stationary, store.flag("widgets_all_spaces", default: true) ? .canJoinAllSpaces : .moveToActiveSpace]
        panel.contentView = FirstClickView(rootView: NavigationBar().environmentObject(store).environmentObject(self))
        panel.orderFrontRegardless()
        navigation = panel
    }

    /// Just above the desktop icons and below ordinary windows.
    private var desktopLevel: NSWindow.Level {
        #if DEBUG
        // UI tests cannot click a desktop-level panel that other windows cover.
        if ProcessInfo.processInfo.environment["ALENA_FLOAT_WIDGETS"] != nil { return .floating }
        #endif
        return NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)
    }

    var navigationHeight: CGFloat { navigation?.frame.height ?? 0 }

    func sync() {
        let wanted = hidden ? [] : instances.filter { $0.visible != 0 && WidgetKind(rawValue: $0.widgetType) != nil }
        syncNavigation(visible: !wanted.isEmpty)
        for (id, panel) in panels where !wanted.contains(where: { $0.id == id }) {
            panel.delegate = nil
            panel.orderOut(nil)
            panels[id] = nil
            rendered[id] = nil
        }
        for w in wanted {
            guard let kind = WidgetKind(rawValue: w.widgetType) else { continue }
            if let existing = panels[w.id], NSEvent.pressedMouseButtons == 0, saving[w.id] == nil {
                let target = visibleRect(w)
                if existing.frame != target { existing.setFrame(target, display: true) }
            }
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
                panel.level = w.mode == "floating" ? .floating : desktopLevel
                var behavior: NSWindow.CollectionBehavior = [.ignoresCycle]
                behavior.insert(store.flag("widgets_all_spaces", default: true) ? .canJoinAllSpaces : .moveToActiveSpace)
                if w.mode != "floating" { behavior.insert(.stationary) }
                panel.collectionBehavior = behavior
                let id = w.id
                panel.contentView = FirstClickView(rootView: WidgetHost(kind: kind, locked: w.locked != 0) { [weak self] in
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
        syncNavigation(visible: navigation != nil)
        for w in store.widgets where panels[w.id] != nil { panels[w.id]?.setFrame(visibleRect(w), display: true) }
    }

    /// Only a drag is the owner moving a widget; the system moving it (a display unplugged) is not saved.
    nonisolated func windowDidMove(_ note: Notification) {
        if NSEvent.pressedMouseButtons != 0 { geometryChanged(note) }
    }
    nonisolated func windowDidEndLiveResize(_ note: Notification) { geometryChanged(note) }

    private nonisolated func geometryChanged(_ note: Notification) {
        MainActor.assumeIsolated {
            guard let panel = note.object as? NSPanel, let id = panel.identifier?.rawValue else { return }
            saving[id]?.cancel()
            saving[id] = Task { [weak self] in
                // Debounce: one write after the drag settles.
                try? await Task.sleep(for: .milliseconds(600))
                defer { if !Task.isCancelled { self?.saving[id] = nil } }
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
