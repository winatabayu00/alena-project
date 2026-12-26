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

/// Deterministic daily overview. It states only what the daemon returned and never sends anything itself.
struct AssistantWidget: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var delegating = Box<TaskItem?>(nil)
    @StateObject private var editing = Box<TaskItem?>(nil)
    @StateObject private var deciding = Box<ApprovalSummary?>(nil)
    @StateObject private var reviewing = Box<Run?>(nil)
    @StateObject private var chatting = Box(false)

    private var open: [TaskItem] { store.today.items.filter { !$0.isDone && $0.status != "cancelled" } }
    private var priority: TaskItem? {
        let rank = ["urgent": 0, "high": 1, "normal": 2, "low": 3]
        return open.min { (rank[$0.priority] ?? 2, $0.isManual ? 1 : 0) < (rank[$1.priority] ?? 2, $1.isManual ? 1 : 0) }
    }
    private var assistantOn: Bool { (store.string("assistant_mode") ?? "off") != "off" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text(greeting).font(.system(size: 27, weight: .semibold))
                    state
                }
                .padding(20).frame(maxWidth: .infinity, alignment: .leading)
            }
            Theme.separator.frame(height: 1).padding(.horizontal, 20)
            HStack {
                Label(L("Rust core · this Mac", "Rust core · Mac ini"), systemImage: "link")
                Spacer()
                if assistantOn { Button(L("Ask Alena…", "Tanya Alena…")) { chatting.v = true }.buttonStyle(.link) }
                if store.demo { Text(L("Demo", "Simulasi")) }
            }
            .font(.callout).foregroundStyle(Theme.muted).padding(20)
        }
        .sheet(item: $delegating.v) { DispatchSheet(task: $0).environmentObject(store) }
        .sheet(item: $editing.v) { TaskEditor(task: $0).environmentObject(store) }
        .sheet(item: $deciding.v) { DecisionSheet(id: $0.id).environmentObject(store) }
        .sheet(item: $reviewing.v) { RunInspector(run: $0).environmentObject(store) }
        .sheet(isPresented: $chatting.v) {
            VStack {
                AssistantScreen(compact: true)
                Button(L("Close", "Tutup")) { chatting.v = false }.keyboardShortcut(.cancelAction).padding(.bottom, 12)
            }
            .frame(width: 460, height: 520).environmentObject(store)
        }
    }

    private var greeting: String {
        let hour = Calendar.current.component(.hour, from: Date())
        let part = hour < 11 ? L("Good morning", "Selamat pagi") : hour < 15 ? L("Good afternoon", "Selamat siang")
            : hour < 19 ? L("Good evening", "Selamat sore") : L("Good night", "Selamat malam")
        let name = NSFullUserName().split(separator: " ").first.map { ", \($0.capitalized)" } ?? ""
        return "\(part)\(name)."
    }

    /// One state at a time, most urgent first: approve, review, monitor, plan.
    @ViewBuilder private var state: some View {
        if let approval = store.pendingApprovals.first {
            message(L("An agent is waiting for your decision.", "Agent menunggu keputusan Anda."))
            card(L("Decision", "Keputusan"), approval.question, approval.taskTitle ?? "")
            primary(L("Review the request", "Lihat permintaan"), "shield") { deciding.v = approval }
        } else if let run = store.runs.first(where: { $0.taskStatus == "awaiting_review" && $0.state == "reported" }) {
            message(L("A report is ready. The task is not done until you accept it.", "Laporan siap. Task belum selesai sebelum Anda terima."))
            card(L("Review", "Tinjau"), run.taskTitle ?? "", run.agentName ?? "")
            primary(L("Review the result", "Tinjau hasil"), "doc.text.magnifyingglass") { reviewing.v = run }
        } else if let run = store.runs.first(where: { ["assigned", "running", "blocked"].contains($0.state) }) {
            message(L("Work is with an agent. Only its reports are shown here.", "Pekerjaan ada di agent. Hanya laporannya yang ditampilkan."))
            card(run.agentName ?? "Agent", run.taskTitle ?? "", statusText(run.state))
            primary(L("View the run", "Lihat run"), "terminal") { reviewing.v = run }
        } else {
            message(summary)
            if let task = priority {
                card(L("Priority", "Prioritas"), task.title, "\(task.workspaceName ?? "") · \(priorityText(task.priority))")
                if !task.isManual, !store.agents.isEmpty {
                    primary(L("Prepare delegation", "Siapkan delegasi"), "arrow.right") { delegating.v = task }
                } else {
                    primary(L("Open the task", "Buka task"), "arrow.right") { editing.v = task }
                }
            }
        }
    }

    private var summary: String {
        guard let task = priority else { return L("Nothing open for today. Plan your next piece of work.", "Tidak ada pekerjaan terbuka hari ini. Rencanakan pekerjaan berikutnya.") }
        return L("\(open.count) open today. Top priority: \(task.title).", "Ada \(open.count) pekerjaan terbuka. Prioritas utama: \(task.title).")
    }

    private func message(_ text: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Alena").font(.headline)
            Text(verbatim: text)
        }.inset()
    }

    private func card(_ label: String, _ title: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: label).font(.callout).foregroundStyle(Theme.muted)
            Text(verbatim: title).font(.headline).lineLimit(3)
            Text(verbatim: detail).font(.callout).foregroundStyle(Theme.muted)
        }.inset()
    }

    private func primary(_ title: String, _ icon: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Label(title, systemImage: icon) }.buttonStyle(PrimaryButtonStyle()).disabled(!store.writable)
    }
}
