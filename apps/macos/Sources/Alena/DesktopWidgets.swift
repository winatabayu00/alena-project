import AlenaKit
import SwiftUI

private struct Separated<Data: RandomAccessCollection, Row: View>: View where Data.Element: Identifiable {
    let items: Data
    @ViewBuilder let row: (Data.Element) -> Row

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(items) { item in
                    row(item).padding(.vertical, 10)
                    if item.id != items.last?.id { Theme.separator.frame(height: 1) }
                }
            }
            .padding(.horizontal, 20)
        }
    }
}

struct AssistantWidget: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private var talking: Bool { (widgets.brainstorming || widgets.chatFull) && !widgets.project.isEmpty }
    /// The project's lower half is Claude in Alena's own view, or the Herdr terminal.
    @AppStorage("widgetPanel") private var panel = "claude"

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // All six stay alive, so a draft or a scroll position survives switching.
            ZStack {
                ForEach(Route.allCases) { route in
                    let active = widgets.route == route
                    view(route)
                        .opacity(active ? 1 : 0)
                        .disabled(!active)
                        .allowsHitTesting(active)
                        .accessibilityHidden(!active)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: widgets.route)
            Theme.separator.frame(height: 1).padding(.horizontal, 20)
            if widgets.project.isEmpty {
                AgentChat()
            } else {
                Picker("", selection: $panel) {
                    Text(verbatim: "Claude").tag("claude")
                    Text(verbatim: "Terminal (Herdr)").tag("terminal")
                }
                .pickerStyle(.segmented).labelsHidden().fixedSize().padding([.horizontal, .top], 8)
                if panel == "terminal" {
                    AgentChat()
                } else if !talking {
                    ChatScreen(fixed: widgets.project).id(widgets.project).frame(maxHeight: .infinity)
                }
            }
            HStack {
                Label(L("Rust core · this Mac", "Rust core · Mac ini"), systemImage: "link")
                Spacer()
                if store.string("assistant_mode") == "internal" { Button(L("Ask Alena…", "Tanya Alena…")) { (widgets.askByVoice, widgets.asking) = (false, true) }.buttonStyle(.link) }
                if store.demo { Text(L("Demo", "Simulasi")) }
            }
            .font(.callout).foregroundStyle(Theme.muted).padding(.horizontal, 20).padding(.vertical, 12)
        }
        // The six views stay alive underneath, so their drafts survive.
        .opacity(talking ? 0 : 1)
        .disabled(talking)
        .overlay {
            if talking && widgets.brainstorming { BrainstormView(talk: widgets.talk(widgets.project), workspace: widgets.project).id(widgets.project) }
            if talking && !widgets.brainstorming {
                VStack(spacing: 0) {
                    HStack {
                        Text(verbatim: "Claude").font(.headline)
                        Spacer()
                        Button(L("Back", "Kembali")) { widgets.chatFull = false }.accessibilityIdentifier("chat-close")
                    }
                    .padding([.horizontal, .top], 12)
                    ChatScreen(fixed: widgets.project).id(widgets.project)
                }
            }
        }
        .sheet(isPresented: $widgets.asking) {
            VStack {
                AssistantScreen(compact: true, project: widgets.project, listening: widgets.askByVoice)
                Button(L("Close", "Tutup")) { widgets.asking = false }.keyboardShortcut(.cancelAction).padding(.bottom, 12)
            }
            .frame(width: 460, height: 520).environmentObject(store)
        }
    }

    @ViewBuilder private func view(_ route: Route) -> some View {
        switch route {
        case .plan: PlanView()
        case .delegate: DelegateView()
        case .monitor: MonitorView()
        case .approve: DecisionsScreen().scrollContentBackground(.hidden)
        case .review: RunList(runs: store.runsToReview, empty: L("No report is waiting for review.", "Tidak ada laporan yang menunggu review."))
        case .report: ReportsScreen()
        case .tools: ToolsView()
        }
    }
}

/// Deterministic daily overview. It states only what the daemon returned and never sends anything itself.
struct PlanView: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var editing = Box<TaskItem?>(nil)

    private var open: [TaskItem] { store.today.items.filter { !$0.isDone && $0.status != "cancelled" } }
    private var priority: TaskItem? {
        let rank = ["urgent": 0, "high": 1, "normal": 2, "low": 3]
        return open.min { (rank[$0.priority] ?? 2, $0.isManual ? 1 : 0) < (rank[$1.priority] ?? 2, $1.isManual ? 1 : 0) }
    }

    /// "today", "inbox" or a workspace id.
    @StateObject private var scope = Box("today")

    private var listScope: TaskListScreen.Scope {
        !widgets.project.isEmpty ? .workspace(widgets.project) : scope.v == "today" ? .today : scope.v == "inbox" ? .inbox : .workspace(scope.v)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 10) {
                Text(greeting).font(.system(size: 27, weight: .semibold))
                Text(verbatim: summary).foregroundStyle(Theme.muted).lineLimit(2)
                if let task = priority {
                    if !task.isManual, !store.agents.isEmpty {
                        primary(L("Prepare delegation", "Siapkan delegasi"), "arrow.right") { widgets.route = .delegate }
                    } else {
                        primary(L("Open the priority task", "Buka task prioritas"), "arrow.right") { editing.v = task }
                    }
                }
                if widgets.project.isEmpty {
                    Picker(L("List", "Daftar"), selection: $scope.v) {
                        Text(L("Today", "Hari ini")).tag("today")
                        Text("Inbox").tag("inbox")
                        ForEach(store.workspaces.filter { $0.mode != "inbox" }) { Text(verbatim: $0.name).tag($0.id) }
                    }
                }
            }
            .padding([.horizontal, .top], 20)
            TaskListScreen(scope: listScope).id(widgets.project + scope.v).scrollContentBackground(.hidden)
        }
        .sheet(item: $editing.v) { TaskEditor(task: $0).environmentObject(store) }
    }

    private var greeting: String {
        let hour = Calendar.current.component(.hour, from: Date())
        let part = hour < 11 ? L("Good morning", "Selamat pagi") : hour < 15 ? L("Good afternoon", "Selamat siang")
            : hour < 19 ? L("Good evening", "Selamat sore") : L("Good night", "Selamat malam")
        let name = NSFullUserName().split(separator: " ").first.map { ", \($0.capitalized)" } ?? ""
        return "\(part)\(name)."
    }

    private var summary: String {
        guard let task = priority else { return L("Nothing open for today. Plan your next piece of work.", "Tidak ada pekerjaan terbuka hari ini. Rencanakan pekerjaan berikutnya.") }
        return L("\(open.count) open today. Top priority: \(task.title).", "Ada \(open.count) pekerjaan terbuka. Prioritas utama: \(task.title).")
    }

    private func primary(_ title: String, _ icon: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Label(title, systemImage: icon) }.buttonStyle(PrimaryButtonStyle()).disabled(!store.writable)
    }
}

/// Pick a delegated task, then check the exact target and prompt before the owner sends it.
struct DelegateView: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var chosen = Box("")

    @StateObject private var candidates = Box<[TaskItem]>([])

    var body: some View {
        Group {
            if let task = candidates.v.first(where: { $0.id == chosen.v }) {
                DispatchSheet(task: task, close: { chosen.v = "" }).id(task.id).scrollContentBackground(.hidden)
            } else if candidates.v.isEmpty {
                EmptyHint(text: L("No task for an agent. Add one with the Agent switch.", "Belum ada tugas untuk agent. Tambahkan dengan sakelar Agent."))
                    .frame(maxHeight: .infinity, alignment: .top)
            } else {
                Separated(items: candidates.v) { task in
                    Button { chosen.v = task.id } label: {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(verbatim: task.title).lineLimit(2)
                            Text(verbatim: "\(task.workspaceName ?? "") · \(statusText(task.status))").font(.callout).foregroundStyle(Theme.muted)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("delegate-candidate")
                }
            }
        }
        .task(id: "\(store.revision)-\(widgets.project)") {
            // shortcut: the first 200 tasks; page when a workspace list grows past that.
            guard let list = await store.fetch(TaskList.self, "tasks.list", ["limit": 200]) else { return }
            // A task with a live run cannot be dispatched again, so it is not offered.
            candidates.v = list.items.filter {
                !$0.isManual && ["todo", "waiting"].contains($0.status) && (widgets.project.isEmpty || $0.workspaceId == widgets.project)
            }
        }
    }
}

/// Live runs with their latest report and a way back to the agent's terminal. No invented percentages.
struct MonitorView: View {
    @EnvironmentObject var store: AppStore

    var body: some View {
        let live = store.runs.filter { ["assigned", "running", "blocked"].contains($0.state) }
        if live.isEmpty {
            EmptyHint(text: L("No agent is working right now.", "Tidak ada agent yang sedang bekerja.")).frame(maxHeight: .infinity, alignment: .top)
        } else {
            Separated(items: live) { MonitorRow(run: $0) }
        }
    }
}

struct MonitorRow: View {
    @EnvironmentObject var store: AppStore
    let run: Run
    @StateObject private var latest = Box<Report?>(nil)

    var body: some View {
        let agent = store.agents.first { $0.id == run.agentSessionId }
        VStack(alignment: .leading, spacing: 6) {
            RunRow(run: run)
            if let agent { AgentStateLabel(agent: agent) }
            if let report = latest.v {
                Text(verbatim: report.summary).font(.callout).lineLimit(4)
            } else {
                Text(L("No report yet.", "Belum ada laporan.")).font(.callout).foregroundStyle(Theme.muted)
            }
            if let agent, agent.connectionStatus == "online" {
                Button(L("Open terminal", "Buka terminal")) { Task { await store.openTerminal(agent.id) } }
            }
        }
        .task(id: store.revision) { latest.v = await store.fetch(RunDetail.self, "runs.get", ["run_id": run.id])?.reports.last }
    }
}

struct RunList: View {
    let runs: [Run]
    let empty: String

    var body: some View {
        if runs.isEmpty {
            EmptyHint(text: empty).frame(maxHeight: .infinity, alignment: .top)
        } else {
            Separated(items: runs) { RunRow(run: $0) }
        }
    }
}
