import AlenaKit
import Combine
import SwiftUI

enum SidebarItem: Hashable {
    case today, inbox, workspace(String), agents, decisions, reports, assistant, notes, schedule, settings
}

struct MainView: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @Environment(\.openWindow) private var openWindow
    @StateObject private var selection = Box<SidebarItem?>(.today)

    var body: some View {
        NavigationSplitView {
            List(selection: $selection.v) {
                Label(L("Today", "Hari ini"), systemImage: "sun.max").tag(SidebarItem.today)
                Label("Inbox", systemImage: "tray").tag(SidebarItem.inbox)
                Section(L("Workspaces", "Workspace")) {
                    ForEach(store.workspaces.filter { $0.mode != "inbox" }) { w in
                        Label(w.name, systemImage: "folder").badge(w.openCount ?? 0).tag(SidebarItem.workspace(w.id))
                    }
                }
                Section {
                    Label(L("Agents", "Agent"), systemImage: "cpu").tag(SidebarItem.agents)
                    Label(L("Decisions", "Keputusan"), systemImage: "checkmark.shield").badge(store.pendingApprovals.count).tag(SidebarItem.decisions)
                    Label(L("Reports", "Laporan"), systemImage: "chart.bar").tag(SidebarItem.reports)
                    Label(L("Assistant", "Asisten"), systemImage: "bubble.left.and.text.bubble.right").tag(SidebarItem.assistant)
                    Label(L("Notes", "Catatan"), systemImage: "note.text").tag(SidebarItem.notes)
                    Label(L("Schedule & focus", "Jadwal & fokus"), systemImage: "calendar").tag(SidebarItem.schedule)
                    Label(L("Settings", "Pengaturan"), systemImage: "gear").tag(SidebarItem.settings)
                }
            }
            .navigationSplitViewColumnWidth(min: 180, ideal: 200)
        } detail: {
            VStack(spacing: 0) {
                ConnectionBanner()
                detail.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.panel)
            .toolbar {
                let shown = !widgets.hidden && widgets.isShown(.assistant)
                Button(shown ? L("Hide widget", "Sembunyikan widget") : L("Show widget", "Tampilkan widget"),
                       systemImage: shown ? "rectangle.on.rectangle.slash" : "rectangle.on.rectangle") {
                    widgets.hidden = false
                    widgets.setShown(.assistant, !shown)
                }
                .labelStyle(.titleAndIcon)
                .accessibilityIdentifier("widget-toggle")
                .disabled(!store.writable)
            }
        }
        .sheet(isPresented: Binding(get: { store.connection == .online && !store.demo && !store.flag("onboarded") }, set: { _ in })) {
            Onboarding().environmentObject(store)
        }
        .frame(minWidth: 820, minHeight: 520)
        .tint(accent)
        .preferredColorScheme(.dark)
        .onAppear {
            AppModel.shared.openMainWindow = { openWindow(id: "main") }
        }
        .onReceive(NotificationCenter.default.publisher(for: .alenaShowScreen)) {
            selection.v = $0.object as? SidebarItem
        }
    }

    @ViewBuilder private var detail: some View {
        switch selection.v ?? .today {
        case .today: TaskListScreen(scope: .today)
        case .inbox: TaskListScreen(scope: .inbox)
        case .workspace(let id): VStack { TaskListScreen(scope: .workspace(id)).id(id); WorkspaceFooter(workspace: id).id(id) }
        case .agents: AgentsScreen()
        case .decisions: DecisionsScreen()
        case .reports: ReportsScreen()
        case .assistant: AssistantScreen()
        case .notes: NotesScreen()
        case .schedule: ScheduleScreen()
        case .settings: SettingsScreen()
        }
    }
}

/// Runs and repository state of one workspace.
struct WorkspaceFooter: View {
    @EnvironmentObject var store: AppStore
    let workspace: String
    @StateObject private var git = Box<GitStatus?>(nil)

    var body: some View {
        VStack(alignment: .leading) {
            if let g = git.v {
                Text(L("Branch \(g.branch), \(g.changedFiles) changed files", "Branch \(g.branch), \(g.changedFiles) file berubah")).font(.headline)
                ForEach(g.pullRequests?.items ?? []) { Text(verbatim: "#\($0.number) \($0.state): \($0.title)").font(.caption) }
                ForEach(g.commits.prefix(3)) { Text(verbatim: "\($0.hash) \($0.subject)").font(.caption.monospaced()).lineLimit(1) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal)
        .task(id: workspace) {
            guard (store.settings["git"] as? [String: Any])?[workspace] != nil else { return }
            git.v = await store.fetch(GitStatus.self, "git.status", ["workspace_id": workspace])
        }
    }
}

struct Onboarding: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(L("Welcome to Alena", "Selamat datang di Alena")).font(.title)
            Text(L("Your tasks stay on this Mac. Agents, AI and notifications are optional and off until you turn them on.", "Tugas Anda tersimpan di Mac ini. Agent, AI dan notifikasi bersifat opsional dan mati sampai Anda aktifkan."))
            HStack {
                Button(L("Try the demo", "Coba demo")) {
                    store.setDemo(true)
                    Task {
                        try? await Task.sleep(for: .seconds(2))
                        await store.seedDemo()
                    }
                }
                Spacer()
                Button(L("Start", "Mulai")) {
                    widgets.arrange(WidgetKind.allCases)
                    Task {
                        await store.send("settings.update", ["key": "timezone", "value": TimeZone.current.identifier])
                        await store.send("settings.update", ["key": "onboarded", "value": true])
                    }
                }.keyboardShortcut(.defaultAction)
            }
            Text(L("Herdr and the assistant can be set up later in Agents and Settings.", "Herdr dan asisten bisa diatur nanti di Agent dan Pengaturan.")).font(.caption)
        }
        .padding(24)
        .frame(width: 440)
    }
}

extension Notification.Name {
    static let alenaShowScreen = Notification.Name("alena.screen")
}

struct MenuContent: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @Environment(\.openWindow) private var openWindow
    @StateObject private var draft = Box("")

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(L("\(store.today.completed ?? 0)/\(store.today.total ?? 0) today · \(store.pendingApprovals.count) decisions", "\(store.today.completed ?? 0)/\(store.today.total ?? 0) hari ini · \(store.pendingApprovals.count) keputusan"))
            if case .offline = store.connection { Text(L("Disconnected", "Terputus")).foregroundStyle(.orange) }
            TextField(L("Quick capture to Inbox", "Catat cepat ke Inbox"), text: $draft.v).onSubmit {
                Task { if await store.addTask(draft.v, workspace: nil, today: true) { draft.v = "" } }
            }
            Button(L("Open Alena", "Buka Alena")) {
                openWindow(id: "main")
                NSApp.activate(ignoringOtherApps: true)
            }
            Button(widgets.hidden ? L("Show widgets", "Tampilkan widget") : L("Hide widgets", "Sembunyikan widget")) { widgets.hidden.toggle() }
            Button(L("Reset widget layout", "Atur ulang posisi widget")) { widgets.resetLayout() }
            Menu(L("Restore a widget", "Pulihkan widget")) {
                ForEach(WidgetKind.allCases) { kind in Button(kind.title) { widgets.setShown(kind, true) } }
            }
            if store.demo { Button(L("Leave demo", "Keluar dari demo")) { store.setDemo(false) } }
            Divider()
            Button(L("Quit Alena (daemon keeps running)", "Keluar dari Alena (daemon tetap jalan)")) { NSApp.terminate(nil) }
            Button(L("Quit all", "Keluar semua")) {
                Task {
                    // Only the daemon we talk to; agent sessions are untouched.
                    if let pid = await store.raw("system.health")?["pid"] as? Int, pid > 1 { kill(pid_t(pid), SIGTERM) }
                    NSApp.terminate(nil)
                }
            }
        }
        .padding(12)
        .frame(width: 280)
    }
}

@MainActor
final class AppModel {
    static let shared = AppModel()
    let store = AppStore()
    lazy var widgets = WidgetController(store: store)
    let island = IslandController()
    private var observer: AnyCancellable?
    /// Set when the owner opens the app: a widget they hid earlier comes back.
    private var bringWidgetBack = true

    /// The app icon was clicked while Alena is already running.
    func reopen() {
        bringWidgetBack = true
        widgets.hidden = false
        apply()
    }

    func start() {
        observer = store.$revision.receive(on: RunLoop.main).sink { [weak self] _ in self?.apply() }
        Notifier.shared.activate { [weak self] screen in
            self?.showMain()
            NotificationCenter.default.post(name: .alenaShowScreen, object: screen == .agents ? SidebarItem.agents : SidebarItem.decisions)
        }
        store.start()
    }

    /// Captured from the main window at launch; it still works after that window is closed.
    var openMainWindow: (() -> Void)?
    func showMain() {
        openMainWindow?()
        NSApp.activate(ignoringOtherApps: true)
    }

    private func apply() {
        // Waits for the daemon's first answer; a widget never chosen is not created.
        if bringWidgetBack, !store.widgets.isEmpty {
            bringWidgetBack = false
            if widgets.instances.contains(where: { $0.widgetType == WidgetKind.assistant.rawValue }), !widgets.isShown(.assistant) {
                widgets.setShown(.assistant, true)
            }
        }
        widgets.sync()
        island.sync(store: store) { [weak self] in self?.showMain() }
        Notifier.shared.attention(attentionNotices(approvals: store.pendingApprovals, runs: store.runs, agents: store.agents), enabled: store.flag("notifications"), quiet: isQuiet(store.settings["quiet_hours"]))
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_: Notification) {
        // One UI instance: a second launch, of any copy, activates the first and exits.
        if !DaemonControl.claimInstance(in: DaemonControl.dataDirectory(demo: false)) {
            NSWorkspace.shared.runningApplications.first { $0.localizedName == "Alena" && $0 != .current }?.activate()
            exit(0)
        }
        NSApp.setActivationPolicy(.regular)
        MainActor.assumeIsolated { AppModel.shared.start() }
        #if DEBUG
        if let path = ProcessInfo.processInfo.environment["ALENA_SNAPSHOT"] {
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(3))
                AppModel.shared.widgets.arrange(WidgetKind.allCases)
                try? await Task.sleep(for: .seconds(3))
                AppModel.shared.widgets.snapshot(to: URL(fileURLWithPath: path))
                NSApp.terminate(nil)
            }
        }
        #endif
    }

    func applicationShouldHandleReopen(_: NSApplication, hasVisibleWindows _: Bool) -> Bool {
        MainActor.assumeIsolated { AppModel.shared.reopen() }
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { false }
}

@main
struct AlenaApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let model = AppModel.shared

    var body: some Scene {
        Window("Alena", id: "main") {
            MainView().environmentObject(model.store).environmentObject(model.widgets)
        }
        // A custom label view here stopped the main window from appearing, so keep the plain form.
        MenuBarExtra("Alena", systemImage: "checklist") {
            MenuContent().environmentObject(model.store).environmentObject(model.widgets)
        }
        .menuBarExtraStyle(.window)
    }
}
