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
                    .font(.title3)
                    // A 12-point glyph is too small to hit.
                    .frame(width: 24, height: 24).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(busy.v || !store.writable || task.status == "cancelled")
            .accessibilityLabel(task.isDone ? L("Reopen \(task.title)", "Buka lagi \(task.title)") : L("Complete \(task.title)", "Selesaikan \(task.title)"))

            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: task.title).strikethrough(task.isDone).lineLimit(3)
                HStack(spacing: 8) {
                    if let w = task.workspaceName { Text(verbatim: w) }
                    if task.status != "todo" { Text(statusText(task.status)) }
                    if task.priority == "high" || task.priority == "urgent" { Label(priorityText(task.priority), systemImage: "flag.fill") }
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
        var params: [String: Any] = ["workspace_id": workspace, "limit": 200]
        if !query.v.isEmpty { params["q"] = query.v }
        var items: [TaskItem] = []
        // shortcut: loads at most 2000 rows; page the list when a workspace grows past that.
        for _ in 0..<10 {
            guard let page = await store.fetch(TaskList.self, "tasks.list", params) else { return }
            items += page.items
            guard let next = page.nextCursor else { break }
            params["cursor"] = next
        }
        list.v = TaskList(items: items, completed: nil, total: nil, localDate: nil)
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
    @StateObject private var note = Box("")
    @StateObject private var detail = Box<TaskDetail?>(nil)
    @StateObject private var dispatching = Box(false)

    init(task: TaskItem) {
        self.task = task
        _title = StateObject(wrappedValue: Box(task.title))
        _notes = StateObject(wrappedValue: Box(task.description))
        _priority = StateObject(wrappedValue: Box(task.priority))
        _plan = StateObject(wrappedValue: Box(task.planDate ?? ""))
        _due = StateObject(wrappedValue: Box(task.dueDate ?? ""))
        _dueTime = StateObject(wrappedValue: Box(Self.local(task.dueAt)))
        _base = StateObject(wrappedValue: Box(task))
    }

    @StateObject private var dueTime: Box<String>
    /// What the form was filled from. Saving sends only what differs from it, against its version.
    @StateObject private var base: Box<TaskItem>

    private static let format: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd HH:mm"
        return f
    }()

    private static func local(_ instant: String?) -> String {
        guard let instant else { return "" }
        let parser = ISO8601DateFormatter()
        parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return parser.date(from: instant).map { format.string(from: $0) } ?? instant
    }

    private func day(_ text: Binding<String>) -> Binding<Date> {
        Binding(get: { Self.format.date(from: text.wrappedValue + " 12:00") ?? Date() }, set: { text.wrappedValue = dayText($0) })
    }

    private func setDue(_ kind: String) {
        let date = Self.format.date(from: dueTime.v) ?? Self.format.date(from: due.v + " 17:00") ?? Calendar.current.date(bySettingHour: 17, minute: 0, second: 0, of: Date()) ?? Date()
        due.v = kind == "day" ? dayText(date) : ""
        dueTime.v = kind == "time" ? Self.format.string(from: date) : ""
    }

    private func dayText(_ date: Date) -> String { String(Self.format.string(from: date).prefix(10)) }

    /// The newest copy, so version checks use what the daemon last reported.
    private var current: TaskItem { latest.v ?? task }
    @StateObject private var latest = Box<TaskItem?>(nil)

    var body: some View {
        Form {
            TextField(L("Title", "Judul"), text: $title.v)
            TextField(L("Description", "Deskripsi"), text: $notes.v, axis: .vertical).lineLimit(3...8)
            Picker(L("Priority", "Prioritas"), selection: $priority.v) {
                ForEach(["low", "normal", "high", "urgent"], id: \.self) { Text(priorityText($0)).tag($0) }
            }
            Toggle(L("Planned for a day", "Direncanakan di hari tertentu"), isOn: Binding(get: { !plan.v.isEmpty }, set: { plan.v = $0 ? dayText(Date()) : "" }))
            if !plan.v.isEmpty { DatePicker(L("Plan date", "Tanggal rencana"), selection: day($plan.v), displayedComponents: .date) }
            Picker(L("Due", "Tenggat"), selection: Binding(get: { !dueTime.v.isEmpty ? "time" : due.v.isEmpty ? "" : "day" }, set: setDue)) {
                Text(L("No due date", "Tanpa tenggat")).tag("")
                Text(L("On a day", "Pada tanggal")).tag("day")
                Text(L("At a time", "Pada jam")).tag("time")
            }
            if !dueTime.v.isEmpty {
                DatePicker(L("Due date and time", "Tanggal dan jam tenggat"), selection: Binding(get: { Self.format.date(from: dueTime.v) ?? Date() }, set: { dueTime.v = Self.format.string(from: $0) }))
            } else if !due.v.isEmpty {
                DatePicker(L("Due date", "Tanggal tenggat"), selection: day($due.v), displayedComponents: .date)
            }
            Picker(L("Workspace", "Workspace"), selection: Binding(get: { current.workspaceId }, set: { to in
                write("tasks.move", ["task_id": task.id, "expected_version": current.version, "workspace_id": to])
            })) {
                ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
            }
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
                    // The draft stays until the daemon confirms the write.
                    Task { if await store.send("subtasks.create", ["task_id": task.id, "title": step.v]) { step.v = "" } }
                }
            }

            Section(L("Comments", "Komentar")) {
                ForEach(detail.v?.comments ?? []) { comment in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: comment.author.hasPrefix("owner") ? L("You", "Anda") : "Claude").font(.caption.weight(.semibold))
                        MarkdownText(source: comment.body)
                    }
                }
                TextField(L("Add a comment", "Tambah komentar"), text: $note.v).onSubmit {
                    Task { if await store.send("tasks.comment", ["task_id": task.id, "body": note.v]) { note.v = "" } }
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
        .textFieldStyle(.roundedBorder)
        .frame(minWidth: 520, minHeight: 480)
        .task(id: store.revision) { await load() }
        .sheet(isPresented: $dispatching.v) { DispatchSheet(task: current).environmentObject(store) }
    }

    private func load() async {
        detail.v = await store.fetch(TaskDetail.self, "tasks.get", ["task_id": task.id])
        latest.v = await store.fetch(TaskItem.self, "tasks.get", ["task_id": task.id])
        // Someone else changing unrelated things (status, checklist) must not block saving.
        if let new = latest.v, new.title == base.v.title, new.description == base.v.description,
           new.priority == base.v.priority, new.planDate == base.v.planDate, new.dueDate == base.v.dueDate, new.dueAt == base.v.dueAt {
            base.v = new
        }
    }

    private func write(_ method: String, _ params: [String: Any]) {
        Task { await store.send(method, params) }
    }

    private func act(_ method: String) {
        write(method, ["task_id": task.id, "expected_version": current.version])
    }

    private func save() {
        let old = base.v
        var patch: [String: Any] = [:]
        if title.v != old.title { patch["title"] = title.v }
        if notes.v != old.description { patch["description"] = notes.v }
        if priority.v != old.priority { patch["priority"] = priority.v }
        if plan.v != (old.planDate ?? "") { patch["plan_date"] = plan.v.isEmpty ? NSNull() : plan.v as Any }
        if due.v != (old.dueDate ?? "") { patch["due_date"] = due.v.isEmpty ? NSNull() : due.v as Any }
        if dueTime.v != Self.local(old.dueAt) {
            if dueTime.v.isEmpty {
                patch["due_at"] = NSNull()
            } else if let date = Self.format.date(from: dueTime.v) {
                patch["due_at"] = ISO8601DateFormatter().string(from: date)
                patch["due_date"] = NSNull()
            }
        }
        if patch.isEmpty { return dismiss() }
        Task {
            if await store.send("tasks.update", ["task_id": task.id, "expected_version": old.version, "patch": patch]) { dismiss() }
        }
    }
}
