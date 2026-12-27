import AlenaKit
import SwiftUI

private func day(_ date: Date) -> String {
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_US_POSIX")
    format.dateFormat = "yyyy-MM-dd"
    return format.string(from: date)
}

struct TaskRow: View {
    @EnvironmentObject var mac: Mac
    let task: TaskItem
    let reload: () async -> Void

    var body: some View {
        NavigationLink {
            TaskSteps(task: task)
        } label: {
            Label(task.title, systemImage: task.isDone ? "checkmark.circle.fill" : "circle")
        }
        .swipeActions {
            if task.isManual && !task.isDone {
                Button("Done") {
                    Task {
                        await mac.send("tasks.complete", ["task_id": task.id, "expected_version": task.version])
                        await reload()
                    }
                }
                .tint(.green)
            }
        }
    }
}

struct TaskSteps: View {
    @EnvironmentObject var mac: Mac
    let task: TaskItem
    @State private var detail: TaskDetail?

    var body: some View {
        List {
            if !task.description.isEmpty { Text(task.description) }
            ForEach(detail?.subtasks ?? []) { step in
                Button {
                    Task {
                        await mac.send("subtasks.set_checked", ["subtask_id": step.id, "checked": step.checked == 0, "expected_version": step.version])
                        await load()
                    }
                } label: {
                    Label(step.title, systemImage: step.checked == 1 ? "checkmark.square" : "square")
                }
                .disabled(!task.isManual)
            }
            if !task.isManual { Text("An agent's task: review it on the Mac.").font(.footnote) }
        }
        .navigationTitle(task.title)
        .task { await load() }
    }

    private func load() async { detail = await mac.get(TaskDetail.self, "tasks.get", ["task_id": task.id]) }
}

struct TasksView: View {
    @EnvironmentObject var mac: Mac
    @State private var tasks: [TaskItem] = []
    @State private var title = ""
    @State private var workspace = ""

    var body: some View {
        NavigationStack {
            List {
                Section("New task for today") {
                    Picker("Project", selection: $workspace) {
                        ForEach(mac.workspaces) { Text($0.name).tag($0.id) }
                    }
                    TextField("Title", text: $title)
                    Button("Add") {
                        Task {
                            if await mac.send("tasks.create", ["workspace_id": workspace, "title": title, "plan_date": day(Date())]) { title = "" }
                            await load()
                        }
                    }
                    .disabled(title.isEmpty || workspace.isEmpty)
                }
                Section("Today") {
                    ForEach(tasks) { TaskRow(task: $0, reload: load) }
                    if tasks.isEmpty { Text("Nothing for today.") }
                }
            }
            .navigationTitle("Alena")
            .toolbar { Button("Unpair") { mac.forget() } }
            .refreshable { await load() }
            .task { await load() }
            .onChange(of: mac.workspaces, initial: true) {
                if workspace.isEmpty { workspace = mac.workspaces.first?.id ?? "" }
            }
        }
    }

    private func load() async {
        if let list = await mac.get(TaskList.self, "tasks.list", ["view": "today", "timezone": TimeZone.current.identifier, "limit": 100]) { tasks = list.items }
    }
}

struct CalendarView: View {
    @EnvironmentObject var mac: Mac
    @State private var date = Date()
    @State private var tasks: [TaskItem] = []
    @State private var blocks: [TimeBlock] = []

    var body: some View {
        NavigationStack {
            List {
                DatePicker("Day", selection: $date, displayedComponents: .date).datePickerStyle(.graphical)
                ForEach(blocks) { block in Label(block.title, systemImage: "clock") }
                ForEach(tasks) { TaskRow(task: $0, reload: load) }
                if tasks.isEmpty && blocks.isEmpty { Text("Nothing on this day.") }
            }
            .navigationTitle("Calendar")
            .task(id: day(date)) { await load() }
        }
    }

    private func load() async {
        let key = day(date)
        let list = await mac.get(TaskList.self, "tasks.list", ["due_from": key, "due_to": key, "timezone": TimeZone.current.identifier, "limit": 100])
        tasks = list?.items ?? []
        let start = Calendar.current.startOfDay(for: date)
        let iso = ISO8601DateFormatter()
        let page = await mac.get(Page<TimeBlock>.self, "schedule.list", ["from": iso.string(from: start), "to": iso.string(from: start.addingTimeInterval(86_400))])
        blocks = page?.items ?? []
    }
}

struct ReportView: View {
    @EnvironmentObject var mac: Mac
    @State private var text = ""

    var body: some View {
        NavigationStack {
            ScrollView {
                Text(text).frame(maxWidth: .infinity, alignment: .leading).padding().textSelection(.enabled)
            }
            .navigationTitle("Today's report")
            .refreshable { await load() }
            .task { await load() }
        }
    }

    private func load() async {
        struct Daily: Decodable { let markdown: String }
        text = await mac.get(Daily.self, "reports.daily", ["local_date": day(Date()), "timezone": TimeZone.current.identifier])?.markdown ?? ""
    }
}
