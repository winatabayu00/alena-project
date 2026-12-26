import AlenaKit
import Charts
import SwiftUI
import UniformTypeIdentifiers

struct ReportsScreen: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var day = Box(Date())
    @StateObject private var workspace = Box("")
    @StateObject private var markdown = Box("")
    @StateObject private var json = Box(Data())
    @StateObject private var days = Box<[DayStat]>([])

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    DatePicker(L("Day", "Hari"), selection: $day.v, displayedComponents: .date)
                    Picker(L("Workspace", "Workspace"), selection: $workspace.v) {
                        Text(L("All", "Semua")).tag("")
                        ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
                    }
                    Button(L("Export Markdown", "Ekspor Markdown")) { export(Data(markdown.v.utf8), "alena-report.md") }
                    Button(L("Export JSON", "Ekspor JSON")) { export(json.v, "alena-report.json") }
                }
                Text(L("Completions, last 14 days", "Selesai, 14 hari terakhir")).font(.headline)
                Chart(days.v) { stat in
                    BarMark(x: .value("Day", String(stat.date.suffix(5))), y: .value("Completed", stat.completed)).foregroundStyle(accent)
                }
                .frame(height: 140)
                Text(L("Recorded focus: \(days.v.compactMap(\.focusMs).reduce(0, +) / 60000) min. Days without a session are not counted as zero.", "Fokus tercatat: \(days.v.compactMap(\.focusMs).reduce(0, +) / 60000) menit. Hari tanpa sesi tidak dihitung nol."))
                    .font(.caption).foregroundStyle(.secondary)
                Divider()
                Text(verbatim: markdown.v).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding()
        }
        .task(id: "\(store.revision)-\(day.v.timeIntervalSince1970)-\(workspace.v)") { await load() }
    }

    private func load() async {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        let zone = store.string("timezone") ?? TimeZone.current.identifier
        var params: [String: Any] = ["local_date": formatter.string(from: day.v), "timezone": zone]
        var stats: [String: Any] = ["timezone": zone]
        if !workspace.v.isEmpty {
            params["workspace_id"] = workspace.v
            stats["workspace_id"] = workspace.v
        }
        if let report = await store.raw("reports.daily", params) {
            markdown.v = report["markdown"] as? String ?? ""
            json.v = (try? JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys])) ?? Data()
        }
        struct Days: Decodable { let days: [DayStat] }
        days.v = await store.fetch(Days.self, "analytics.daily", stats)?.days ?? []
    }
}

@MainActor
func export(_ data: Data, _ name: String) {
    let panel = NSSavePanel()
    panel.nameFieldStringValue = name
    if panel.runModal() == .OK, let url = panel.url {
        try? data.write(to: url, options: .atomic)
    }
}
