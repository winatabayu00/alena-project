import AlenaKit
import SwiftUI

struct NotesScreen: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var notes = Box<[Note]>([])
    @StateObject private var templates = Box<[TaskTemplate]>([])
    @StateObject private var editing = Box("")
    @StateObject private var version = Box(0)
    @StateObject private var workspace = Box("")
    @StateObject private var title = Box("")
    @StateObject private var body_ = Box("")
    @StateObject private var idea = Box(false)
    @StateObject private var query = Box("")
    @StateObject private var templateName = Box("")

    var body: some View {
        HSplitView {
            List {
                TextField(L("Search notes", "Cari catatan"), text: $query.v)
                ForEach(notes.v) { note in
                    HStack {
                        Button {
                            editing.v = note.id
                            version.v = note.version
                            workspace.v = note.workspaceId
                            title.v = note.title
                            body_.v = note.body
                            idea.v = note.kind == "idea"
                        } label: {
                            Label(note.title, systemImage: note.kind == "idea" ? "lightbulb" : "note.text")
                        }.buttonStyle(.plain)
                        Spacer()
                        if note.convertedTaskId == nil {
                            Button(L("To task", "Jadi tugas")) { Task { await store.send("notes.convert", ["id": note.id]) } }
                        }
                        Button(role: .destructive) { Task { await store.send("notes.archive", ["id": note.id]) } } label: { Image(systemName: "archivebox") }
                            .accessibilityLabel(L("Archive note", "Arsipkan catatan"))
                    }
                }
                Section(L("Task templates", "Template tugas")) {
                    ForEach(templates.v) { t in
                        HStack {
                            Text(verbatim: "\(t.name): \(t.title)")
                            Spacer()
                            Button(L("Use", "Pakai")) { Task { await store.send("templates.apply", ["id": t.id, "workspace_id": workspace.v]) } }
                            Button(role: .destructive) { Task { await store.send("templates.delete", ["id": t.id]) } } label: { Image(systemName: "trash") }
                                .accessibilityLabel(L("Delete template", "Hapus template"))
                        }
                    }
                    TextField(L("New template name (uses title and lines below as checklist)", "Nama template baru (judul dan baris di kanan jadi checklist)"), text: $templateName.v)
                        .onSubmit {
                            let steps = body_.v.split(separator: "\n").map(String.init).prefix(30)
                            Task {
                                if await store.send("templates.save", ["name": templateName.v, "title": title.v, "subtasks": Array(steps)]) { templateName.v = "" }
                            }
                        }
                }
            }
            .frame(minWidth: 280)
            Form {
                Picker(L("Workspace", "Workspace"), selection: $workspace.v) {
                    ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
                }
                TextField(L("Title", "Judul"), text: $title.v)
                TextEditor(text: $body_.v).frame(minHeight: 200)
                Toggle(L("This is an idea", "Ini sebuah ide"), isOn: $idea.v)
                HStack {
                    Button(L("Save", "Simpan"), action: save).keyboardShortcut("s").disabled(title.v.isEmpty || !store.writable)
                    Button(L("New note", "Catatan baru")) { editing.v = ""; title.v = ""; body_.v = "" }
                }
            }
            .formStyle(.grouped)
            .frame(minWidth: 320)
        }
        .task(id: "\(store.revision)-\(query.v)") {
            if workspace.v.isEmpty { workspace.v = store.inbox?.id ?? "" }
            var params: [String: Any] = [:]
            if !query.v.isEmpty { params["query"] = query.v }
            notes.v = await store.fetch(Page<Note>.self, "notes.list", params)?.items ?? []
            templates.v = await store.fetch(Page<TaskTemplate>.self, "templates.list")?.items ?? []
        }
    }

    private func save() {
        var params: [String: Any] = ["workspace_id": workspace.v, "title": title.v, "body": body_.v, "kind": idea.v ? "idea" : "note"]
        if !editing.v.isEmpty {
            params["id"] = editing.v
            params["expected_version"] = version.v
        }
        Task {
            if let out = await store.raw("notes.save", params) {
                editing.v = out["id"] as? String ?? ""
                version.v = out["version"] as? Int ?? 0
                await store.refresh()
            }
        }
    }
}

/// Elapsed time is derived from the daemon's total plus wall clock, so sleep does not lose it.
struct FocusView: View {
    @EnvironmentObject var store: AppStore

    var body: some View {
        VStack(spacing: 8) {
            if let session = store.focus {
                Text(verbatim: session.taskTitle ?? L("Focus", "Fokus")).lineLimit(1)
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    let extra = session.state == "running" ? Int(context.date.timeIntervalSince(store.focusObserved) * 1000) : 0
                    let seconds = (session.elapsedMs + max(extra, 0)) / 1000
                    Text(String(format: "%02d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60)).font(.title.monospacedDigit())
                }
                HStack {
                    if session.state == "running" { Button(L("Pause", "Jeda")) { act("focus.pause") } }
                    else { Button(L("Resume", "Lanjutkan")) { act("focus.resume") } }
                    Button(L("Stop", "Selesai")) { act("focus.stop") }
                }
            } else {
                Text(L("No focus session", "Tidak ada sesi fokus")).foregroundStyle(.secondary)
                Button(L("Start", "Mulai")) { act("focus.start") }
            }
        }
        .padding()
        .disabled(!store.writable)
    }

    private func act(_ method: String) { Task { await store.send(method) } }
}

struct ScheduleScreen: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var blocks = Box<[TimeBlock]>([])
    @StateObject private var workspace = Box("")
    @StateObject private var title = Box("")
    @StateObject private var start = Box(Date())
    @StateObject private var minutes = Box(30)

    var body: some View {
        VStack(alignment: .leading) {
            FocusView().frame(maxWidth: .infinity)
            Form {
                Picker(L("Workspace", "Workspace"), selection: $workspace.v) {
                    ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
                }
                TextField(L("Time block title", "Judul blok waktu"), text: $title.v)
                DatePicker(L("Starts", "Mulai"), selection: $start.v)
                Stepper(L("\(minutes.v) minutes", "\(minutes.v) menit"), value: $minutes.v, in: 15...480, step: 15)
                Button(L("Add block", "Tambah blok"), action: add).disabled(title.v.isEmpty || !store.writable)
            }
            .formStyle(.grouped)
            List {
                if blocks.v.isEmpty { EmptyHint(text: L("No time blocks.", "Belum ada blok waktu.")) }
                ForEach(blocks.v) { block in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(verbatim: block.title)
                            Text(verbatim: "\(local(block.startAt)) – \(local(block.endAt))").font(.caption)
                        }
                        Spacer()
                        Button(role: .destructive) { Task { await store.send("schedule.delete", ["id": block.id]) } } label: { Image(systemName: "trash") }
                            .accessibilityLabel(L("Delete block", "Hapus blok"))
                    }
                }
            }
        }
        .task(id: store.revision) {
            if workspace.v.isEmpty { workspace.v = store.inbox?.id ?? "" }
            blocks.v = await store.fetch(Page<TimeBlock>.self, "schedule.list", ["from": ISO8601DateFormatter().string(from: Calendar.current.startOfDay(for: Date()))])?.items ?? []
        }
    }

    private func local(_ instant: String) -> String {
        let parser = ISO8601DateFormatter()
        parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return parser.date(from: instant)?.formatted(date: .abbreviated, time: .shortened) ?? instant
    }

    private func add() {
        let iso = ISO8601DateFormatter()
        let end = start.v.addingTimeInterval(Double(minutes.v) * 60)
        let params: [String: Any] = [
            "workspace_id": workspace.v, "title": title.v, "start_at": iso.string(from: start.v),
            "end_at": iso.string(from: end), "timezone": TimeZone.current.identifier,
        ]
        let (name, from) = (title.v, start.v)
        Task {
            if await store.send("schedule.save", params) {
                title.v = ""
                if store.flag("calendar") {
                    if let failure = await CalendarBridge.add(title: name, start: from, end: end) { store.errorMessage = failure }
                }
            }
        }
    }
}
