import AlenaKit
import SwiftUI

struct TaskRow: View {
    @EnvironmentObject var store: AppStore
    let task: TaskItem
    var open: (TaskItem) -> Void
    @StateObject private var busy = Box(false)

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Button {
                // Delegated work is finished by review, not by ticking a box.
                if !task.isManual && !task.isDone { return open(task) }
                busy.v = true
                Task {
                    await store.toggle(task)
                    busy.v = false
                }
            } label: {
                Image(systemName: task.isDone ? "checkmark.square.fill" : task.isManual ? "square" : "person.crop.square")
                    .foregroundStyle(task.isDone ? accent : .secondary)
            }
            .buttonStyle(.plain)
            .disabled(busy.v || !store.writable || task.status == "cancelled")
            .accessibilityLabel(task.isDone ? L("Reopen \(task.title)", "Buka lagi \(task.title)") : L("Complete \(task.title)", "Selesaikan \(task.title)"))

            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: task.title).strikethrough(task.isDone).lineLimit(3)
                HStack(spacing: 8) {
                    if let w = task.workspaceName { Text(verbatim: w) }
                    if task.status != "todo" { Text(statusText(task.status)) }
                    if task.priority == "high" || task.priority == "urgent" { Label(task.priority, systemImage: "flag.fill") }
                    if (task.overdue ?? 0) != 0 { Label(L("Overdue", "Terlambat"), systemImage: "clock.badge.exclamationmark").foregroundStyle(.red) }
                    if let n = task.subtaskCount, n > 0 { Text("\(task.subtaskDone ?? 0)/\(n)") }
                }
                .font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Button { open(task) } label: { Image(systemName: "info.circle") }
                .buttonStyle(.plain).accessibilityLabel(L("Details of \(task.title)", "Detail \(task.title)"))
        }
        .padding(.vertical, 2)
    }
}

struct QuickAdd: View {
    @EnvironmentObject var store: AppStore
    var workspace: String?
    var planToday: Bool
    @StateObject private var title = Box("")
    @StateObject private var delegated = Box(false)

    var body: some View {
        HStack {
            TextField(L("Add a task…", "Tambah tugas…"), text: $title.v)
                .textFieldStyle(.roundedBorder)
                .onSubmit(add)
            Toggle(L("Agent", "Agent"), isOn: $delegated.v).help(L("Delegated to a coding agent", "Didelegasikan ke coding agent"))
            Button(L("Add", "Tambah"), action: add).disabled(title.v.isEmpty || !store.writable)
        }
    }

    private func add() {
        let text = title.v
        Task {
            // The draft stays until the daemon confirms the write.
            if await store.addTask(text, workspace: workspace, today: planToday, kind: delegated.v ? "delegated" : "manual") {
                title.v = ""
            }
        }
    }
}

struct TaskListScreen: View {
    enum Scope: Equatable { case today, inbox, workspace(String) }
    @EnvironmentObject var store: AppStore
    let scope: Scope
    @StateObject private var list = Box<TaskList?>(nil)
    @StateObject private var selected = Box<TaskItem?>(nil)
    @StateObject private var query = Box("")

    private var workspace: String? {
        switch scope {
        case .today: nil
        case .inbox: store.inbox?.id
        case .workspace(let id): id
        }
    }

    var body: some View {
        let data = scope == .today ? store.today : list.v
        VStack(alignment: .leading) {
            if scope == .today, let data, let total = data.total, total > 0 {
                ProgressView(value: Double(data.completed ?? 0), total: Double(total)) {
                    Text(L("\(data.completed ?? 0) of \(total) done", "\(data.completed ?? 0) dari \(total) selesai"))
                }
            }
            QuickAdd(workspace: workspace, planToday: scope == .today)
            if scope != .today {
                TextField(L("Search", "Cari"), text: $query.v).textFieldStyle(.roundedBorder)
                    .onChange(of: query.v) { Task { await load() } }
            }
            List {
                let items = data?.items ?? []
                if items.isEmpty { EmptyHint(text: L("No tasks yet. Add one above.", "Belum ada tugas. Tambahkan di atas.")) }
                ForEach(items) { task in TaskRow(task: task) { selected.v = $0 } }
            }
        }
        .padding()
        .sheet(item: $selected.v) { TaskEditor(task: $0).environmentObject(store) }
        .task(id: "\(store.revision)-\(workspace ?? "")") { await load() }
    }

    private func load() async {
        guard scope != .today, let workspace else { return }
        var params: [String: Any] = ["workspace_id": workspace, "limit": 500]
        if !query.v.isEmpty { params["q"] = query.v }
        list.v = await store.fetch(TaskList.self, "tasks.list", params)
    }
}

struct TaskEditor: View {
    @EnvironmentObject var store: AppStore
    @Environment(\.dismiss) private var dismiss
    let task: TaskItem
    @StateObject private var title: Box<String>
    @StateObject private var notes: Box<String>
    @StateObject private var priority: Box<String>
    @StateObject private var plan: Box<String>
    @StateObject private var due: Box<String>
    @StateObject private var step = Box("")
    @StateObject private var detail = Box<TaskDetail?>(nil)
    @StateObject private var dispatching = Box(false)

    init(task: TaskItem) {
        self.task = task
        _title = StateObject(wrappedValue: Box(task.title))
        _notes = StateObject(wrappedValue: Box(task.description))
        _priority = StateObject(wrappedValue: Box(task.priority))
        _plan = StateObject(wrappedValue: Box(task.planDate ?? ""))
        _due = StateObject(wrappedValue: Box(task.dueDate ?? ""))
    }

    /// The newest copy, so version checks use what the daemon last reported.
    private var current: TaskItem { latest.v ?? task }
    @StateObject private var latest = Box<TaskItem?>(nil)

    var body: some View {
        Form {
            TextField(L("Title", "Judul"), text: $title.v)
            TextField(L("Description", "Deskripsi"), text: $notes.v, axis: .vertical).lineLimit(3...8)
            Picker(L("Priority", "Prioritas"), selection: $priority.v) {
                ForEach(["low", "normal", "high", "urgent"], id: \.self) { Text($0).tag($0) }
            }
            TextField(L("Plan date (YYYY-MM-DD)", "Tanggal rencana (YYYY-MM-DD)"), text: $plan.v)
            TextField(L("Due date (YYYY-MM-DD)", "Tenggat (YYYY-MM-DD)"), text: $due.v)
            LabeledContent(L("Status", "Status"), value: statusText(current.status))

            Section(L("Checklist", "Daftar periksa")) {
                ForEach(detail.v?.subtasks ?? []) { sub in
                    HStack {
                        Toggle(isOn: Binding(get: { sub.checked != 0 }, set: { on in
                            write("subtasks.set_checked", ["subtask_id": sub.id, "expected_version": sub.version, "checked": on])
                        })) { Text(verbatim: sub.title) }
                        Spacer()
                        Button(role: .destructive) { write("subtasks.delete", ["subtask_id": sub.id, "expected_version": sub.version]) } label: { Image(systemName: "trash") }
                            .buttonStyle(.plain).accessibilityLabel(L("Delete step", "Hapus langkah"))
                    }
                }
                TextField(L("Add a step", "Tambah langkah"), text: $step.v).onSubmit {
                    write("subtasks.create", ["task_id": task.id, "title": step.v])
                    step.v = ""
                }
            }

            if let runs = detail.v?.runs, !runs.isEmpty {
                Section(L("Agent runs", "Run agent")) {
                    ForEach(runs) { run in RunRow(run: run) }
                }
            }

            HStack {
                Button(L("Save", "Simpan")) { save() }.keyboardShortcut("s")
                if current.status == "todo" && current.isManual { Button(L("Start", "Mulai")) { act("tasks.start") } }
                if current.status == "in_progress" && current.isManual { Button(L("Pause", "Jeda")) { act("tasks.pause") } }
                if current.status == "waiting" { Button(L("Resume", "Lanjutkan")) { act("tasks.resume") } }
                if !current.isManual && ["todo", "waiting"].contains(current.status) {
                    Button(L("Assign to agent…", "Tugaskan ke agent…")) { dispatching.v = true }
                }
                Button(L("Focus", "Fokus")) { write("focus.start", ["task_id": task.id]) }.disabled(store.focus != nil)
                Spacer()
                if current.status == "cancelled" {
                    Button(L("Restore", "Pulihkan")) { act("tasks.restore") }
                } else if current.status != "completed" {
                    Button(L("Cancel task", "Batalkan tugas"), role: .destructive) { act("tasks.cancel") }
                }
                Button(L("Close", "Tutup")) { dismiss() }.keyboardShortcut(.cancelAction)
            }
            if let error = store.errorMessage { Text(error).foregroundStyle(.red) }
        }
        .formStyle(.grouped)
        .frame(minWidth: 520, minHeight: 480)
        .task(id: store.revision) { await load() }
        .sheet(isPresented: $dispatching.v) { DispatchSheet(task: current).environmentObject(store) }
    }

    private func load() async {
        detail.v = await store.fetch(TaskDetail.self, "tasks.get", ["task_id": task.id])
        latest.v = await store.fetch(TaskItem.self, "tasks.get", ["task_id": task.id])
    }

    private func write(_ method: String, _ params: [String: Any]) {
        Task { await store.send(method, params) }
    }

    private func act(_ method: String) {
        write(method, ["task_id": task.id, "expected_version": current.version])
    }

    private func save() {
        var patch: [String: Any] = ["title": title.v, "description": notes.v, "priority": priority.v]
        patch["plan_date"] = plan.v.isEmpty ? NSNull() : plan.v as Any
        patch["due_date"] = due.v.isEmpty ? NSNull() : due.v as Any
        write("tasks.update", ["task_id": task.id, "expected_version": current.version, "patch": patch])
    }
}
