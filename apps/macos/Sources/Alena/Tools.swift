import AlenaKit
import AppKit
import SwiftUI

/// The small tools of the widget, one at a time.
enum Tool: String, CaseIterable, Identifiable {
    case calendar, links, targets, palettes, moodboard, mcp

    var id: String { rawValue }
    var title: String {
        switch self {
        case .calendar: L("Calendar", "Kalender")
        case .links: L("Quick links", "Tautan cepat")
        case .targets: L("Targets", "Target")
        case .palettes: L("Palettes", "Palet")
        case .moodboard: "Moodboard"
        case .mcp: "MCP"
        }
    }
}

struct ToolsView: View {
    @EnvironmentObject var store: AppStore
    @AppStorage("tool") private var chosen = ""

    var body: some View {
        let shown = (Profile(rawValue: store.string("profile") ?? "") ?? .developer).tools
        let tool = Tool(rawValue: chosen).flatMap { shown.contains($0) ? $0 : nil } ?? shown[0]
        return VStack(alignment: .leading, spacing: 8) {
            Picker("", selection: Binding(get: { tool }, set: { chosen = $0.rawValue })) {
                ForEach(shown) { Text(verbatim: $0.title).tag($0) }
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
            switch tool {
            case .calendar: CalendarTool()
            case .links: LinksTool()
            case .targets: TargetsTool()
            case .palettes: PalettesTool()
            case .moodboard: MoodboardTool()
            case .mcp: McpTool()
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 20).padding(.vertical, 8)
    }
}

/// The weeks shown for the month of `date`: nil pads the first and last week.
func monthGrid(_ date: Date, calendar: Calendar) -> [Date?] {
    guard let month = calendar.dateInterval(of: .month, for: date),
          let count = calendar.range(of: .day, in: .month, for: date)?.count else { return [] }
    let lead = (calendar.component(.weekday, from: month.start) - calendar.firstWeekday + 7) % 7
    var days: [Date?] = Array(repeating: nil, count: lead)
    days += (0..<count).map { calendar.date(byAdding: .day, value: $0, to: month.start) }
    days += Array(repeating: nil, count: (7 - days.count % 7) % 7)
    return days
}

struct CalendarTool: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var month = Box(Date())
    @StateObject private var picked = Box(Date())
    @StateObject private var tasks = Box<[TaskItem]>([])
    @StateObject private var blocks = Box<[TimeBlock]>([])
    @StateObject private var partial = Box(false)

    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        calendar.firstWeekday = 2
        return calendar
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Button { move(-1) } label: { Image(systemName: "chevron.left") }.accessibilityLabel(L("Previous month", "Bulan sebelumnya"))
                Text(verbatim: month.v.formatted(.dateTime.month(.wide).year())).font(.headline).frame(maxWidth: .infinity)
                Button { move(1) } label: { Image(systemName: "chevron.right") }.accessibilityLabel(L("Next month", "Bulan berikutnya"))
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 7), spacing: 4) {
                ForEach(Array(monthGrid(month.v, calendar: calendar).enumerated()), id: \.offset) { _, day in
                    if let day { cell(day) } else { Color.clear.frame(height: 34) }
                }
            }
            if partial.v { Text(L("Only the first 200 tasks of this month are shown.", "Hanya 200 task pertama bulan ini yang ditampilkan.")).font(.caption) }
            Text(verbatim: picked.v.formatted(date: .complete, time: .omitted)).font(.subheadline.bold())
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    let due = tasks(on: picked.v), planned = blocks(on: picked.v)
                    if due.isEmpty && planned.isEmpty { Text(L("Nothing on this day.", "Tidak ada apa-apa di hari ini.")).foregroundStyle(Theme.muted) }
                    ForEach(planned) { block in
                        Label("\(time(block.startAt)) \(block.title)", systemImage: "clock")
                    }
                    ForEach(due) { task in
                        Label(task.title, systemImage: task.isDone ? "checkmark.circle.fill" : "circle")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .task(id: "\(store.revision) \(widgets.project) \(month.v)") { await load() }
    }

    private func cell(_ day: Date) -> some View {
        let busy = !tasks(on: day).isEmpty || !blocks(on: day).isEmpty
        let chosen = calendar.isDate(day, inSameDayAs: picked.v)
        return Button { picked.v = day } label: {
            VStack(spacing: 2) {
                Text(verbatim: "\(calendar.component(.day, from: day))")
                    .fontWeight(calendar.isDateInToday(day) ? .bold : .regular)
                    .foregroundStyle(calendar.isDateInToday(day) ? Theme.mint : Theme.text)
                Circle().fill(busy ? Theme.mint : .clear).frame(width: 5, height: 5)
            }
            .frame(maxWidth: .infinity).frame(height: 34)
            .background(Theme.elevated.opacity(chosen ? 0.9 : 0.25), in: RoundedRectangle(cornerRadius: 6))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(day.formatted(date: .long, time: .omitted))\(busy ? L(", has items", ", ada isinya") : "")")
    }

    private func ymd(_ day: Date) -> String {
        let parts = calendar.dateComponents([.year, .month, .day], from: day)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    private func instant(_ text: String) -> Date? {
        let parser = ISO8601DateFormatter()
        parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return parser.date(from: text) ?? ISO8601DateFormatter().date(from: text)
    }

    private func time(_ text: String) -> String { instant(text)?.formatted(date: .omitted, time: .shortened) ?? "" }

    /// A task sits on the day it is due, or else the day it is planned.
    private func tasks(on day: Date) -> [TaskItem] {
        let key = ymd(day)
        return tasks.v.filter { ($0.dueDate ?? $0.dueAt.flatMap { instant($0) }.map { ymd($0) } ?? $0.planDate) == key }
    }

    private func blocks(on day: Date) -> [TimeBlock] {
        blocks.v.filter { instant($0.startAt).map { calendar.isDate($0, inSameDayAs: day) } == true }
    }

    private func move(_ by: Int) {
        month.v = calendar.date(byAdding: .month, value: by, to: month.v) ?? month.v
        picked.v = calendar.dateInterval(of: .month, for: month.v)?.start ?? month.v
    }

    private func load() async {
        guard let span = calendar.dateInterval(of: .month, for: month.v) else { return }
        let last = span.end.addingTimeInterval(-1)
        var params: [String: Any] = ["due_from": ymd(span.start), "due_to": ymd(last), "timezone": TimeZone.current.identifier, "limit": 200]
        var range: [String: Any] = ["from": ISO8601DateFormatter().string(from: span.start), "to": ISO8601DateFormatter().string(from: span.end)]
        if !widgets.project.isEmpty {
            params["workspace_id"] = widgets.project
            range["workspace_id"] = widgets.project
        }
        let list = await store.fetch(TaskList.self, "tasks.list", params)
        tasks.v = list?.items ?? []
        partial.v = (list?.total ?? 0) > 200
        blocks.v = await store.fetch(Page<TimeBlock>.self, "schedule.list", range)?.items ?? []
    }
}

struct LinksTool: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var items = Box<[ToolItem]>([])
    @StateObject private var title = Box("")
    @StateObject private var address = Box("")

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    if items.v.isEmpty { Text(L("No links yet.", "Belum ada tautan.")).foregroundStyle(Theme.muted) }
                    ForEach(items.v) { item in
                        HStack {
                            Button { open(item.data.target ?? "") } label: {
                                Label(item.data.title ?? "", systemImage: (item.data.target ?? "").hasPrefix("/") ? "doc" : "globe")
                            }
                            .buttonStyle(.link).help(item.data.target ?? "")
                            Spacer()
                            Button(role: .destructive) { Task { await store.send("tools_data.delete", ["id": item.id]) } } label: { Image(systemName: "trash") }
                                .buttonStyle(.plain).accessibilityLabel(L("Delete link", "Hapus tautan"))
                        }
                    }
                }
            }
            HStack {
                TextField(L("Name", "Nama"), text: $title.v).frame(width: 140)
                TextField("https://…", text: $address.v).onSubmit { add(title.v, address.v) }
                Button(L("Add", "Tambah")) { add(title.v, address.v) }
                    .disabled(title.v.isEmpty || !(address.v.hasPrefix("https://") || address.v.hasPrefix("http://")) || !store.writable)
                Button(L("File or app…", "File atau app…"), action: choose).disabled(!store.writable)
            }
        }
        .task(id: "\(store.revision) \(widgets.project)") {
            var params: [String: Any] = ["kind": "link"]
            if !widgets.project.isEmpty { params["workspace_id"] = widgets.project }
            items.v = await store.fetch(Page<ToolItem>.self, "tools_data.list", params)?.items ?? []
        }
    }

    private func open(_ target: String) {
        let url = target.hasPrefix("/") ? URL(fileURLWithPath: target) : URL(string: target)
        if let url, !NSWorkspace.shared.open(url) { store.errorMessage = L("Could not open \(target)", "Tidak bisa membuka \(target)") }
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        NSApp.activate(ignoringOtherApps: true)
        if panel.runModal() == .OK, let url = panel.url { add(url.deletingPathExtension().lastPathComponent, url.path) }
    }

    private func add(_ name: String, _ target: String) {
        var params: [String: Any] = ["kind": "link", "data": ["title": name, "target": target]]
        if !widgets.project.isEmpty { params["workspace_id"] = widgets.project }
        Task {
            if await store.send("tools_data.save", params) { (title.v, address.v) = ("", "") }
        }
    }
}
