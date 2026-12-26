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

struct TodayWidget: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var opened = Box<TaskItem?>(nil)
    @StateObject private var pending = Box<Set<String>>([])

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            let total = store.today.total ?? 0
            GeometryReader { box in
                ZStack(alignment: .leading) {
                    Capsule().fill(Theme.track)
                    Capsule().fill(Theme.mint).frame(width: total == 0 ? 0 : box.size.width * Double(store.today.completed ?? 0) / Double(total))
                }
            }
            .frame(height: 8).padding(.horizontal, 20).padding(.top, 16)
            .accessibilityLabel(L("\(store.today.completed ?? 0) of \(total) done", "\(store.today.completed ?? 0) dari \(total) selesai"))
            if store.today.items.isEmpty {
                EmptyHint(text: L("No tasks today.", "Tidak ada tugas hari ini."))
            }
            Separated(items: store.today.items) { task in row(task) }
            QuickAdd(workspace: nil, planToday: true).controlSize(.small).padding([.horizontal, .bottom], 12)
        }
        .sheet(item: $opened.v) { TaskEditor(task: $0).environmentObject(store) }
    }

    private func row(_ task: TaskItem) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Button {
                // Delegated work is finished by review, never by ticking the box.
                if !task.isManual && !task.isDone { return opened.v = task }
                pending.v.insert(task.id)
                Task {
                    await store.toggle(task)
                    pending.v.remove(task.id)
                }
            } label: {
                ZStack {
                    RoundedRectangle(cornerRadius: 7).fill(task.isDone ? Theme.mint : .clear)
                    RoundedRectangle(cornerRadius: 7).stroke(task.isDone ? Theme.mint : Theme.muted, lineWidth: 1.5)
                    if pending.v.contains(task.id) { ProgressView().controlSize(.small) }
                    else if task.isDone { Image(systemName: "checkmark").font(.body.bold()).foregroundStyle(Theme.mintText) }
                    else if !task.isManual { Image(systemName: "person").font(.caption).foregroundStyle(Theme.muted) }
                }
                .frame(width: 24, height: 24)
                // A transparent fill takes no clicks; the whole box must.
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(pending.v.contains(task.id) || !store.writable)
            .accessibilityLabel(task.isDone ? L("Reopen \(task.title)", "Buka lagi \(task.title)") : L("Complete \(task.title)", "Selesaikan \(task.title)"))

            Button { opened.v = task } label: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: task.title).strikethrough(task.isDone)
                        .foregroundStyle(task.isDone ? Theme.muted : Theme.text).lineLimit(3)
                    Text(verbatim: task.workspaceName ?? "").font(.callout).foregroundStyle(Theme.muted)
                    if !task.isDone {
                        Text(verbatim: statusText(task.status)).font(.caption)
                            .foregroundStyle(task.status == "awaiting_review" ? Theme.attentionText : Theme.mint)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }
}

struct WorkspacesWidget: View {
    @EnvironmentObject var store: AppStore

    var body: some View {
        // The count is today's tasks per workspace.
        Separated(items: store.workspaces.filter { $0.mode != "inbox" || count($0) > 0 }) { workspace in
            HStack(spacing: 12) {
                Image(systemName: workspace.mode == "personal" ? "person" : workspace.mode == "inbox" ? "tray" : "folder")
                    .foregroundStyle(Theme.muted).frame(width: 22)
                Text(verbatim: workspace.name).lineLimit(1)
                Spacer()
                Text(L("\(count(workspace)) task", "\(count(workspace)) task")).foregroundStyle(Theme.muted).monospacedDigit()
            }
            .accessibilityElement(children: .combine)
        }
    }

    private func count(_ workspace: Workspace) -> Int { store.today.items.filter { $0.workspaceId == workspace.id }.count }
}

struct AgentsWidget: View {
    @EnvironmentObject var store: AppStore

    var body: some View {
        if store.agents.isEmpty {
            EmptyHint(text: L("No agents connected. Connect one from the Alena window.", "Belum ada agent. Hubungkan dari jendela Alena."))
                .frame(maxHeight: .infinity, alignment: .top)
        } else {
            Separated(items: store.agents) { agent in
                HStack(alignment: .top, spacing: 14) {
                    Image(systemName: "terminal").frame(width: 44, height: 44)
                        .background(Theme.elevated, in: RoundedRectangle(cornerRadius: 12))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: agent.displayName)
                        if let name = store.workspaces.first(where: { $0.id == agent.workspaceId })?.name {
                            Text(verbatim: name).font(.callout).foregroundStyle(Theme.muted)
                        }
                        pill(agent)
                    }
                    Spacer()
                    if agent.connectionStatus == "online" {
                        Button { Task { await store.send("agents.open_origin", ["target_session_id": agent.id]) } } label: { Image(systemName: "arrow.up.forward.app") }
                            .buttonStyle(.plain).accessibilityLabel(L("Open terminal for \(agent.displayName)", "Buka terminal \(agent.displayName)"))
                    }
                }
            }
        }
    }

    private func pill(_ agent: Agent) -> Pill {
        let (text, _, _) = agentState(agent)
        guard agent.fresh, agent.connectionStatus == "online" else { return Pill(text: text) }
        return switch agent.observedState {
        case "blocked": Pill(text: text, background: Theme.attentionBackground, foreground: Theme.attentionText)
        case "working": Pill(text: text, background: Theme.successBackground, foreground: Theme.mint)
        default: Pill(text: text)
        }
    }
}

struct ActivityWidget: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var events = Box<[Event]>([])

    struct Event: Decodable, Identifiable {
        let seq: Int
        let type: String
        let occurredAt: String
        var id: Int { seq }
    }

    var body: some View {
        Group {
            if events.v.isEmpty {
                EmptyHint(text: L("No recent activity.", "Belum ada aktivitas.")).frame(maxHeight: .infinity, alignment: .top)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        ForEach(events.v) { event in
                            HStack(alignment: .top, spacing: 12) {
                                Circle().fill(attention(event) ? Theme.attentionText : Theme.mint).frame(width: 8, height: 8).padding(.top, 6)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: title(event.type))
                                    Text(verbatim: time(event.occurredAt)).font(.callout).foregroundStyle(Theme.muted)
                                }
                            }
                            .accessibilityElement(children: .combine)
                        }
                    }
                    .padding(20).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .task(id: store.revision) {
            guard let snapshot = await store.raw("snapshot.get"), let seq = snapshot["seq"] as? Int,
                  let list = await store.fetch(Page<Event>.self, "events.list", ["after_seq": max(0, seq - 40)]) else { return }
            events.v = list.items.reversed().filter { !title($0.type).isEmpty }.prefix(8).map { $0 }
        }
    }

    private func attention(_ event: Event) -> Bool { event.type.hasPrefix("approval") || event.type.hasPrefix("report") }

    /// Only domain events a person cares about; never payloads or terminal text.
    private func title(_ type: String) -> String {
        switch type {
        case "task.created": L("Task added", "Task ditambahkan")
        case "task.changed": L("Task updated", "Task diperbarui")
        case "report.submitted": L("Agent report received", "Laporan agent masuk")
        case "review.submitted": L("Review recorded", "Review dicatat")
        case "approval.requested": L("Decision requested", "Keputusan diminta")
        case "approval.changed": L("Decision updated", "Keputusan diperbarui")
        case "proposal.created": L("Dispatch proposed", "Usulan delegasi")
        case "message.received": L("Assistant replied", "Asisten menjawab")
        default: ""
        }
    }

    private func time(_ instant: String) -> String {
        let parser = ISO8601DateFormatter()
        parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let plain = ISO8601DateFormatter()
        guard let date = parser.date(from: instant) ?? plain.date(from: instant) else { return instant }
        return date.formatted(date: .omitted, time: .shortened)
    }
}

/// The central view of the workspace: one of the six menu destinations.
struct AssistantWidget: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @StateObject private var chatting = Box(false)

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
            AgentChat()
            HStack {
                Label(L("Rust core · this Mac", "Rust core · Mac ini"), systemImage: "link")
                Spacer()
                if store.string("assistant_mode") == "internal" { Button(L("Ask Alena…", "Tanya Alena…")) { chatting.v = true }.buttonStyle(.link) }
                if store.demo { Text(L("Demo", "Simulasi")) }
            }
            .font(.callout).foregroundStyle(Theme.muted).padding(.horizontal, 20).padding(.vertical, 12)
        }
        .sheet(isPresented: $chatting.v) {
            VStack {
                AssistantScreen(compact: true)
                Button(L("Close", "Tutup")) { chatting.v = false }.keyboardShortcut(.cancelAction).padding(.bottom, 12)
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
        scope.v == "today" ? .today : scope.v == "inbox" ? .inbox : .workspace(scope.v)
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
                Picker(L("List", "Daftar"), selection: $scope.v) {
                    Text(L("Today", "Hari ini")).tag("today")
                    Text("Inbox").tag("inbox")
                    ForEach(store.workspaces.filter { $0.mode != "inbox" }) { Text(verbatim: $0.name).tag($0.id) }
                }
            }
            .padding([.horizontal, .top], 20)
            TaskListScreen(scope: listScope).id(scope.v).scrollContentBackground(.hidden)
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
        .task(id: store.revision) {
            // shortcut: the first 200 tasks; page when a workspace list grows past that.
            guard let list = await store.fetch(TaskList.self, "tasks.list", ["limit": 200]) else { return }
            // A task with a live run cannot be dispatched again, so it is not offered.
            candidates.v = list.items.filter { !$0.isManual && ["todo", "waiting"].contains($0.status) }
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
                Button(L("Open terminal", "Buka terminal")) { Task { await store.send("agents.open_origin", ["target_session_id": agent.id]) } }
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
