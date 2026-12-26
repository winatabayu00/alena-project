import AlenaKit
import SwiftUI

/// One project's talk with a read-only Claude, and the tasks it proposed. Kept while the app runs.
@MainActor
final class Brainstorm: ObservableObject {
    struct Line: Identifiable {
        let id = UUID()
        let mine: Bool
        let text: String
    }
    struct Proposal: Identifiable {
        let id = UUID()
        var chosen = true
        var title: String
        let description: String
        var kind: String
    }

    @Published var lines: [Line] = []
    @Published var draft = ""
    @Published var proposals: [Proposal] = []
    @Published var thinking = false
    @Published var note = ""
    @Published var problem = ""
    private var session: String?

    /// `typed` is false for the "make tasks" request, which leaves the draft alone.
    func send(_ message: String, typed: Bool, workspace: String, store: AppStore) async {
        guard !thinking, !message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        thinking = true
        (note, problem) = ("", "")
        defer { thinking = false }
        var params: [String: Any] = ["workspace_id": workspace, "message": message]
        if let session { params["session_id"] = session }
        guard let out = await store.raw("brainstorm.send", params) else {
            problem = store.errorMessage ?? L("No answer.", "Tidak ada jawaban.")
            return
        }
        // Only an answered message leaves the box.
        lines.append(Line(mine: true, text: message))
        if typed { draft = "" }
        session = out["session_id"] as? String
        lines.append(Line(mine: false, text: out["reply"] as? String ?? ""))
        let tasks = out["tasks"] as? [[String: Any]] ?? []
        if !tasks.isEmpty {
            proposals = tasks.map {
                Proposal(title: $0["title"] as? String ?? "", description: $0["description"] as? String ?? "", kind: $0["kind"] as? String ?? "manual")
            }
        }
    }

    /// Only the ticked rows. Each leaves the list once saved, so trying again cannot make doubles.
    func create(workspace: String, store: AppStore) async {
        problem = ""
        var made = 0
        for p in proposals where p.chosen {
            guard await store.send("tasks.create", ["workspace_id": workspace, "title": p.title, "description": p.description, "kind": p.kind]) else {
                problem = store.errorMessage ?? ""
                break
            }
            proposals.removeAll { $0.id == p.id }
            made += 1
        }
        if made > 0 { note = L(made == 1 ? "1 task created." : "\(made) tasks created.", "\(made) task dibuat.") }
    }
}

struct BrainstormView: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @ObservedObject var talk: Brainstorm
    let workspace: String

    private var chosen: Int { talk.proposals.filter(\.chosen).count }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(L("Brainstorm", "Brainstorm")).font(.headline)
                Spacer()
                Button(L("Back", "Kembali")) { widgets.brainstorming = false }.accessibilityIdentifier("brainstorm-close")
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    if talk.lines.isEmpty {
                        EmptyHint(text: L("Describe your idea. Claude can read this project's files but cannot change them.", "Ceritakan idenya. Claude bisa membaca file project ini tetapi tidak bisa mengubahnya."))
                    }
                    ForEach(talk.lines) { line in
                        Text(verbatim: line.text).textSelection(.enabled)
                            .padding(8)
                            .background(line.mine ? Color.accentColor.opacity(0.25) : Color.black.opacity(0.3), in: RoundedRectangle(cornerRadius: 10))
                            .frame(maxWidth: .infinity, alignment: line.mine ? .trailing : .leading)
                    }
                    if talk.thinking { ProgressView().controlSize(.small) }
                }
            }
            .defaultScrollAnchor(.bottom)
            if !talk.proposals.isEmpty { review }
            if !talk.note.isEmpty { Text(verbatim: talk.note).font(.caption) }
            if !talk.problem.isEmpty { Text(verbatim: talk.problem).font(.caption).foregroundStyle(Theme.errorText) }
            HStack(alignment: .bottom) {
                TextField(L("Your idea or answer…", "Ide atau jawaban Anda…"), text: $talk.draft, axis: .vertical)
                    .textFieldStyle(.roundedBorder).lineLimit(1...5)
                    .onSubmit { send(talk.draft, typed: true) }
                    .accessibilityIdentifier("brainstorm-message")
                Button(L("Send", "Kirim")) { send(talk.draft, typed: true) }.disabled(talk.thinking || talk.draft.isEmpty)
                Button(L("Make tasks", "Jadikan task")) { send(L("Make tasks from what we discussed.", "Jadikan obrolan kita task."), typed: false) }
                    .disabled(talk.thinking || talk.lines.isEmpty)
                    .accessibilityIdentifier("brainstorm-make")
            }
        }
        .padding(20)
    }

    private var review: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(L("Review before creating", "Tinjau sebelum dibuat")).font(.subheadline.bold())
            ScrollView {
                VStack(spacing: 6) {
                    ForEach($talk.proposals) { $p in
                        HStack {
                            Toggle(p.title, isOn: $p.chosen).labelsHidden()
                            TextField(L("Title", "Judul"), text: $p.title).textFieldStyle(.roundedBorder).help(p.description)
                            Picker(L("Who", "Siapa"), selection: $p.kind) {
                                Text(L("Agent", "Agent")).tag("delegated")
                                Text(L("Me", "Saya")).tag("manual")
                            }
                            .labelsHidden().fixedSize()
                        }
                    }
                }
            }
            .frame(maxHeight: 180)
            Button(L(chosen == 1 ? "Create 1 task" : "Create \(chosen) tasks", "Buat \(chosen) task")) {
                Task { await talk.create(workspace: workspace, store: store) }
            }
            .buttonStyle(PrimaryButtonStyle()).disabled(chosen == 0 || !store.writable)
        }
    }

    private func send(_ message: String, typed: Bool) {
        Task { await talk.send(message, typed: typed, workspace: workspace, store: store) }
    }
}
