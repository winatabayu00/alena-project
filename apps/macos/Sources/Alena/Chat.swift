import AlenaKit
import SwiftUI

/// Claude Code as a conversation in Alena, one project at a time. The daemon runs it; this shows
/// what it says and collects the owner's answers.
struct ChatEntry: Identifiable {
    let id: Int
    let kind: String
    let body: String
}

struct ChatAsk: Identifiable {
    let id: String
    let tool: String
    let input: [String: Any]
    let touchesAlena: Bool
}

struct ChatState {
    var items: [ChatEntry] = []
    var asks: [ChatAsk] = []
    var partial = ""
    var running = false

    init() {}

    init(_ raw: [String: Any]) {
        items = (raw["items"] as? [[String: Any]] ?? []).map {
            ChatEntry(id: $0["id"] as? Int ?? 0, kind: $0["kind"] as? String ?? "note", body: $0["body"] as? String ?? "")
        }
        asks = (raw["asks"] as? [[String: Any]] ?? []).map {
            ChatAsk(id: $0["request_id"] as? String ?? "", tool: $0["tool"] as? String ?? "",
                    input: $0["input"] as? [String: Any] ?? [:], touchesAlena: $0["touches_alena"] as? Bool ?? false)
        }
        partial = raw["partial"] as? String ?? ""
        running = raw["running"] as? Bool ?? false
    }
}

/// The daemon stores short codes so the words can follow the app's language.
func chatNote(_ body: String) -> String? {
    let parts = body.split(separator: ":", maxSplits: 1).map(String.init)
    let rest = parts.count > 1 ? parts[1] : ""
    switch parts.first ?? "" {
    case "waiting": return nil
    case "allowed": return L("Allowed: \(rest)", "Diizinkan: \(rest)")
    case "denied": return L("Denied: \(rest)", "Ditolak: \(rest)")
    case "expired": return L("No answer in 10 minutes, refused: \(rest)", "Tidak dijawab 10 menit, ditolak: \(rest)")
    case "stopped": return L("Stopped.", "Dihentikan.")
    case "lost": return L("Claude no longer has the earlier conversation. Send again to start a new one.", "Claude sudah tidak menyimpan percakapan sebelumnya. Kirim lagi untuk mulai yang baru.")
    case "interrupted": return L("Interrupted: Alena restarted.", "Terputus: Alena dimulai ulang.")
    case "failed": return L("Claude failed: \(rest)", "Claude gagal: \(rest)")
    default: return body
    }
}

/// Everything Claude is about to do, never shortened: the owner decides on what is shown.
func exactInput(_ tool: String, _ input: [String: Any]) -> String {
    let text = { (key: String) in input[key] as? String }
    // Anything besides the command (running outside the sandbox, say) is shown above it.
    if tool == "Bash", let command = text("command") {
        let extra = input.keys.filter { !["command", "description"].contains($0) }.sorted().map { "[\($0): \(input[$0] ?? "")]" }
        return (extra + [command]).joined(separator: "\n")
    }
    if tool == "Edit", let path = text("file_path"), let old = text("old_string"), let new = text("new_string") {
        let mark = { (s: String, sign: String) in s.split(separator: "\n", omittingEmptySubsequences: false).map { "\(sign) \($0)" }.joined(separator: "\n") }
        let every = input["replace_all"] as? Bool == true ? L(" (every occurrence)", " (semua kemunculan)") : ""
        return "\(path)\(every)\n\(mark(old, "-"))\n\(mark(new, "+"))"
    }
    if tool == "Write", let path = text("file_path"), let content = text("content") { return "\(path)\n\(content)" }
    if tool == "ExitPlanMode", let plan = text("plan") { return plan }
    let data = try? JSONSerialization.data(withJSONObject: input, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
    return data.flatMap { String(data: $0, encoding: .utf8) } ?? "\(input)"
}

/// Invisible and direction-changing characters are written out, so text cannot read as other
/// than what runs.
func visible(_ text: String) -> String {
    var out = ""
    for scalar in text.unicodeScalars {
        let kind = scalar.properties.generalCategory
        let hidden = kind == .format || kind == .lineSeparator || kind == .paragraphSeparator
            || (kind == .control && scalar != "\n" && scalar != "\t")
        if hidden {
            out += "\\u{\(String(scalar.value, radix: 16, uppercase: true))}"
        } else {
            out.unicodeScalars.append(scalar)
        }
    }
    return out
}

private struct Question: Identifiable {
    var id: String { text }
    let text: String
    let options: [String]
    let multiple: Bool
}

struct AskCard: View {
    let ask: ChatAsk
    let answer: (Bool, [String: String]?) -> Void
    @StateObject private var picked = Box<[String: Set<String>]>([:])
    @StateObject private var typed = Box<[String: String]>([:])
    @StateObject private var read = Box(false)

    private var shown: String { visible(exactInput(ask.tool, ask.input)) }
    private var lineCount: Int { shown.split(separator: "\n", omittingEmptySubsequences: false).count }
    /// Too much to fit the card: the owner confirms having scrolled through it.
    private var long: Bool { lineCount > 10 || shown.count > 700 }

    private var questions: [Question] {
        guard ask.tool == "AskUserQuestion" else { return [] }
        return (ask.input["questions"] as? [[String: Any]] ?? []).map {
            Question(text: $0["question"] as? String ?? "",
                     options: ($0["options"] as? [[String: Any]] ?? []).compactMap { $0["label"] as? String },
                     multiple: $0["multiSelect"] as? Bool ?? false)
        }
    }

    /// The owner's own words win over the ticked options.
    private var answers: [String: String] {
        var out: [String: String] = [:]
        for q in questions {
            let own = (typed.v[q.text] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let chosen = q.options.filter { picked.v[q.text]?.contains($0) == true }.joined(separator: ", ")
            if !own.isEmpty { out[q.text] = own } else if !chosen.isEmpty { out[q.text] = chosen }
        }
        return out
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if questions.isEmpty {
                Text(L("Claude wants to use \(ask.tool)", "Claude ingin memakai \(ask.tool)")).font(.headline)
                if ask.touchesAlena {
                    Label(L("This touches Alena's own data. Allowing it could let Claude approve its own requests.",
                            "Ini menyentuh data Alena sendiri. Mengizinkannya bisa membuat Claude menyetujui permintaannya sendiri."),
                          systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.attentionText)
                }
                ScrollView {
                    Text(verbatim: shown).font(.body.monospaced()).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(minHeight: long ? 160 : nil, maxHeight: 220)
                .scrollIndicators(.visible)
                if long {
                    Toggle(L("I read all \(lineCount) lines", "Saya sudah membaca semua \(lineCount) baris"), isOn: $read.v)
                }
                HStack {
                    Button(L("Allow once", "Izinkan sekali")) { answer(true, nil) }.accessibilityIdentifier("chat-allow").disabled(long && !read.v)
                    Button(L("Deny", "Tolak"), role: .destructive) { answer(false, nil) }.accessibilityIdentifier("chat-deny")
                }
            } else {
                ForEach(questions) { q in
                    Text(verbatim: q.text).font(.headline)
                    ForEach(q.options, id: \.self) { option in
                        Toggle(option, isOn: Binding(get: { picked.v[q.text]?.contains(option) == true }, set: { on in
                            var set = q.multiple ? picked.v[q.text] ?? [] : []
                            if on { set.insert(option) } else { set.remove(option) }
                            picked.v[q.text] = set
                        }))
                    }
                    TextField(L("Or type your answer…", "Atau tulis jawaban Anda…"), text: Binding(get: { typed.v[q.text] ?? "" }, set: { typed.v[q.text] = $0 }))
                        .textFieldStyle(.roundedBorder)
                }
                HStack {
                    Button(L("Answer", "Jawab")) { answer(true, answers) }.disabled(answers.count < questions.count)
                    Button(L("Don't answer", "Tidak dijawab"), role: .destructive) { answer(false, nil) }
                }
            }
        }
        .inset()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("chat-ask")
    }
}

/// Unsent words and attached tasks, kept while the app runs even when the screen is not shown.
@MainActor
final class ChatDrafts: ObservableObject {
    static let shared = ChatDrafts()
    @Published var text: [String: String] = [:]
    @Published var task: [String: TaskItem] = [:]
    /// The open chat of each project, shared by the widget and the main window.
    @Published var open: [String: String] = [:]
    @Published var files: [String: [URL]] = [:]
    /// The message box that has the keyboard, which is where ⌘V goes.
    var focused: String?

    private init() {
        // A text field swallows ⌘V, so files and pictures are taken before it sees the key.
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let paste = event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command && event.charactersIgnoringModifiers == "v"
            guard paste, let self, let key = self.focused else { return event }
            let urls = pastedFiles(NSPasteboard.general)
            if urls.isEmpty { return event }
            self.add(urls, to: key)
            return nil
        }
    }

    func add(_ urls: [URL], to key: String) {
        var list = files[key] ?? []
        list += urls.filter { $0.isFileURL && !list.contains($0) }
        files[key] = list
    }
}

/// Copied files, or a copied picture (a screenshot) saved so it can be attached. Text stays text.
func pastedFiles(_ board: NSPasteboard) -> [URL] {
    let files = board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
    if !files.isEmpty { return files }
    guard board.string(forType: .string) == nil, let image = NSImage(pasteboard: board),
          let tiff = image.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
    else { return [] }
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("pasted-\(UUID().uuidString.prefix(8)).png")
    return (try? png.write(to: url)) == nil ? [] : [url]
}

/// Tool calls in a row are one step list, so they do not drown the conversation.
struct ChatGroup: Identifiable {
    let id: Int
    var entries: [ChatEntry]
    var isSteps: Bool { entries.first.map(isStep) ?? false }
}

private func isStep(_ entry: ChatEntry) -> Bool {
    entry.kind == "tool" || entry.kind == "note" && (entry.body == "waiting" || entry.body.hasPrefix("allowed:"))
}

func chatGroups(_ items: [ChatEntry]) -> [ChatGroup] {
    var groups: [ChatGroup] = []
    for item in items {
        if isStep(item), groups.last?.isSteps == true {
            groups[groups.count - 1].entries.append(item)
        } else {
            groups.append(ChatGroup(id: item.id, entries: [item]))
        }
    }
    return groups
}

struct ToolSteps: View {
    let calls: [String]
    @StateObject private var open = Box(false)

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button { open.v.toggle() } label: {
                HStack(spacing: 6) {
                    Image(systemName: open.v ? "chevron.down" : "chevron.right").frame(width: 10)
                    Image(systemName: "terminal")
                    Text(L(calls.count == 1 ? "1 step" : "\(calls.count) steps", "\(calls.count) langkah")).fontWeight(.medium)
                    if !open.v { Text(verbatim: calls.last ?? "").font(.caption.monospaced()).lineLimit(1).truncationMode(.tail) }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if open.v {
                ForEach(Array(calls.enumerated()), id: \.offset) { _, call in
                    Text(verbatim: call).font(.caption.monospaced()).textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true).padding(.leading, 22)
                }
            }
        }
        .font(.caption)
        .foregroundStyle(Theme.muted)
    }
}

struct ChatTranscript: View {
    let items: [ChatEntry]

    var body: some View {
        ForEach(chatGroups(items)) { group in
            if group.isSteps {
                let calls = group.entries.filter { $0.kind == "tool" }.map(\.body)
                if !calls.isEmpty { ToolSteps(calls: calls) }
            } else if let item = group.entries.first {
                switch item.kind {
                case "user": message(item.body) { Text(verbatim: item.body).textSelection(.enabled).padding(.horizontal, 12).padding(.vertical, 8)
                        .background(Color.accentColor.opacity(0.28), in: RoundedRectangle(cornerRadius: 12))
                        .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 60) }
                case "assistant": message(item.body) { MarkdownText(source: item.body) }
                default:
                    if let note = chatNote(item.body) { Text(verbatim: note).font(.caption).foregroundStyle(Theme.muted) }
                }
            }
        }
    }

    private func message(_ text: String, @ViewBuilder _ content: () -> some View) -> some View {
        content().contextMenu {
            Button(L("Copy message", "Salin pesan")) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        }
    }
}

struct ChatScreen: View {
    @EnvironmentObject var store: AppStore
    /// Set by the widget, which has its own project menu and no room for a sidebar.
    var fixed: String?
    @AppStorage("chatProject") private var chosenProject = ""
    private var project: String { fixed ?? chosenProject }
    @StateObject private var chats = Box<[[String: Any]]>([])
    @StateObject private var trusted = Box(true)
    @StateObject private var folder = Box("")
    @StateObject private var state = Box(ChatState())
    @ObservedObject private var drafts = ChatDrafts.shared
    @FocusState private var typing: Bool
    @StateObject private var problem = Box("")
    @StateObject private var changes = Box<[String: Any]?>(nil)
    @StateObject private var deleting = Box("")
    @StateObject private var nudge = Box(0)
    @StateObject private var tasks = Box<[TaskItem]>([])

    private var projects: [Workspace] { store.workspaces.filter { $0.localPath?.isEmpty == false } }
    private var selected: String {
        get { drafts.open[project] ?? "" }
        nonmutating set { drafts.open[project] = newValue }
    }
    /// What is typed before a chat exists belongs to the project.
    private var key: String { selected.isEmpty ? "new:\(project)" : selected }
    private var draft: Binding<String> {
        Binding(get: { drafts.text[key] ?? "" }, set: { drafts.text[key] = $0 })
    }

    var body: some View {
        HStack(spacing: 0) {
            if fixed == nil {
                sidebar.frame(width: 240)
                Divider()
            }
            VStack(spacing: 0) {
                if fixed != nil && trusted.v { chatBar }
                conversation.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: "\(project) \(store.revision) \(nudge.v)") { await loadList() }
        .task(id: "\(selected) \(store.revision) \(nudge.v)") { await follow() }
        .onChange(of: project) { _, _ in
            state.v = ChatState()
            changes.v = nil
            problem.v = ""
            // Nothing of the last project may be shown, or trusted, under this one.
            (chats.v, tasks.v, trusted.v, folder.v) = ([], [], false, "")
        }
        .onChange(of: selected) { _, _ in
            (state.v, problem.v) = (ChatState(), "")
        }
        .sheet(isPresented: Binding(get: { changes.v != nil }, set: { if !$0 { changes.v = nil } })) { ChangesSheet(changes: changes.v ?? [:]) { changes.v = nil } }
        .confirmationDialog(L("Delete this chat?", "Hapus obrolan ini?"), isPresented: Binding(get: { !deleting.v.isEmpty }, set: { if !$0 { deleting.v = "" } })) {
            Button(L("Delete", "Hapus"), role: .destructive) { delete(deleting.v) }
        }
    }

    private var chatBar: some View {
        HStack {
            Picker(L("Chat", "Chat"), selection: Binding(get: { selected }, set: { selected = $0 })) {
                Text(L("New chat", "Obrolan baru")).tag("")
                ForEach(chats.v.compactMap { $0["id"] as? String }, id: \.self) { id in
                    let title = chats.v.first { $0["id"] as? String == id }?["title"] as? String ?? ""
                    Text(verbatim: title.isEmpty ? L("New chat", "Obrolan baru") : title).tag(id)
                }
            }
            .labelsHidden().frame(maxWidth: 280)
            Button(L("New chat", "Obrolan baru")) { newChat() }.disabled(!store.writable).accessibilityIdentifier("chat-new")
            if !selected.isEmpty {
                Button { deleting.v = selected } label: { Image(systemName: "trash") }
                    .accessibilityLabel(L("Delete chat", "Hapus obrolan"))
            }
            Spacer()
        }
        .padding([.horizontal, .top], 12)
    }

    private var sidebar: some View {
        VStack(alignment: .leading) {
            Picker(L("Project", "Project"), selection: $chosenProject) {
                Text(L("Choose…", "Pilih…")).tag("")
                ForEach(projects) { Text(verbatim: $0.name).tag($0.id) }
            }
            .accessibilityIdentifier("chat-project")
            Button(L("New chat", "Obrolan baru")) { newChat() }
                .disabled(project.isEmpty || !store.writable)
                .accessibilityIdentifier("chat-new")
            List(selection: Binding(get: { selected.isEmpty ? nil : selected }, set: { selected = $0 ?? "" })) {
                ForEach(chats.v.compactMap { $0["id"] as? String }, id: \.self) { id in
                    let chat = chats.v.first { $0["id"] as? String == id } ?? [:]
                    let title = chat["title"] as? String ?? ""
                    HStack {
                        Text(verbatim: title.isEmpty ? L("New chat", "Obrolan baru") : title).lineLimit(1)
                        Spacer()
                        if chat["waiting"] as? Bool == true {
                            Image(systemName: "hand.raised.fill").accessibilityLabel(L("Waiting for you", "Menunggu Anda"))
                        } else if chat["running"] as? Bool == true {
                            ProgressView().controlSize(.mini)
                        }
                    }
                    .tag(id)
                    .contextMenu { Button(L("Delete chat", "Hapus obrolan"), role: .destructive) { deleting.v = id } }
                }
            }
        }
        .padding(8)
    }

    @ViewBuilder private var conversation: some View {
        if project.isEmpty {
            EmptyHint(text: L("Pick a project to talk to Claude about it.", "Pilih project untuk ngobrol dengan Claude."))
        } else if folder.v.isEmpty {
            EmptyHint(text: L("Reading the project…", "Membaca project…"))
        } else if !trusted.v {
            VStack(alignment: .leading, spacing: 10) {
                Text(L("Trust this folder?", "Percayai folder ini?")).font(.title3.bold())
                Text(verbatim: folder.v).font(.body.monospaced()).textSelection(.enabled)
                Text(L("Claude will work in this folder in auto mode: most commands run without asking you. Settings and hooks inside it can run programs too. Your messages, and whatever Claude reads here, go to Anthropic.",
                       "Claude akan bekerja di folder ini dalam mode auto: sebagian besar perintah jalan tanpa bertanya. Pengaturan dan hook di dalamnya juga bisa menjalankan program. Pesan Anda, dan apa pun yang dibaca Claude di sini, dikirim ke Anthropic."))
                Button(L("Trust this folder", "Percayai folder ini")) {
                    Task {
                        await store.send("chat.trust", ["workspace_id": project])
                        nudge.v += 1
                    }
                }
                .accessibilityIdentifier("chat-trust")
            }
            .padding(24).frame(maxWidth: 560)
        } else if selected.isEmpty && fixed == nil {
            EmptyHint(text: L("Start a new chat.", "Mulai obrolan baru."))
        } else {
            VStack(spacing: 8) {
                transcript
                // One at a time, so each card has room to be read.
                if let ask = state.v.asks.first {
                    if state.v.asks.count > 1 { Text(L("1 of \(state.v.asks.count) requests", "1 dari \(state.v.asks.count) permintaan")).font(.caption) }
                    AskCard(ask: ask) { allow, answers in respond(ask.id, allow, answers) }.id(ask.id)
                }
                if !problem.v.isEmpty { Text(verbatim: problem.v).foregroundStyle(Theme.errorText) }
                if let task = drafts.task[key] {
                    HStack {
                        Label { Text(verbatim: task.title) } icon: { Image(systemName: "checklist") }
                        Text(L("Claude will report on this task and you review it.", "Claude melapor untuk task ini dan Anda mereviewnya.")).foregroundStyle(Theme.muted)
                        Button(L("Remove", "Lepas")) { drafts.task[key] = nil }
                        Spacer()
                    }
                    .font(.caption)
                }
                ForEach(drafts.files[key] ?? [], id: \.self) { file in
                    HStack {
                        Label { Text(verbatim: file.lastPathComponent).lineLimit(1) } icon: { Image(systemName: "paperclip") }
                        Button { drafts.files[key]?.removeAll { $0 == file } } label: { Image(systemName: "xmark.circle.fill") }
                            .buttonStyle(.plain).accessibilityLabel(L("Remove \(file.lastPathComponent)", "Lepas \(file.lastPathComponent)"))
                        Spacer()
                    }
                    .font(.caption)
                }
                HStack(alignment: .bottom) {
                    Button(action: choose) { Image(systemName: "paperclip") }
                        .help(L("Attach files. You can also drag them here or press ⌘V.", "Lampirkan file. Bisa juga diseret ke sini atau tekan ⌘V."))
                        .accessibilityLabel(L("Attach files", "Lampirkan file"))
                    TextField(L("Message Claude…", "Tulis ke Claude…"), text: draft, axis: .vertical)
                        .textFieldStyle(.roundedBorder).lineLimit(1...8)
                        .onSubmit(send)
                        .focused($typing)
                        .onChange(of: typing) { _, on in drafts.focused = on ? key : nil }
                        .onChange(of: key) { _, new in if typing { drafts.focused = new } }
                        .onDisappear { if drafts.focused == key { drafts.focused = nil } }
                        .accessibilityIdentifier("chat-message")
                    taskMenu
                    Button(L("Changes", "Perubahan")) { showChanges() }
                    if state.v.running {
                        Button(L("Stop", "Stop")) { Task { await store.send("chat.stop", ["chat_id": selected]); nudge.v += 1 } }
                            .keyboardShortcut(".", modifiers: .command)
                    } else {
                        Button(L("Send", "Kirim"), action: send).disabled((draft.wrappedValue.isEmpty && (drafts.files[key] ?? []).isEmpty) || !store.writable)
                    }
                }
            }
            .padding(12)
            .dropDestination(for: URL.self) { urls, _ in
                drafts.add(urls, to: key)
                return urls.contains { $0.isFileURL }
            }
        }
    }

    private func choose() {
        let target = key
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        if panel.runModal() == .OK { drafts.add(panel.urls, to: target) }
    }

    private var transcript: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                ChatTranscript(items: state.v.items)
                if !state.v.partial.isEmpty { MarkdownText(source: state.v.partial) }
                if state.v.running && state.v.asks.isEmpty { ProgressView().controlSize(.small) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 4)
        }
        .defaultScrollAnchor(.bottom)
    }

    private var taskMenu: some View {
        Menu(L("Task", "Task")) {
            ForEach(tasks.v.filter { !["completed", "cancelled"].contains($0.status) }) { task in
                Button(task.title) {
                    draft.wrappedValue = [task.title, task.description].filter { !$0.isEmpty }.joined(separator: "\n\n")
                    drafts.task[key] = task.isManual ? nil : task
                }
            }
        }
        .fixedSize()
        .help(L("Put a task into the message; nothing is sent until you send it.", "Masukkan task ke pesan; belum terkirim sampai Anda kirim."))
    }

    private func loadList() async {
        guard !project.isEmpty else {
            chats.v = []
            return
        }
        let asked = project
        guard let out = await store.peek("chat.list", ["workspace_id": asked]), !Task.isCancelled, asked == project else { return }
        chats.v = out["items"] as? [[String: Any]] ?? []
        trusted.v = out["trusted"] as? Bool ?? false
        folder.v = out["folder"] as? String ?? ""
        tasks.v = await store.fetch(TaskList.self, "tasks.list", ["workspace_id": project, "limit": 100])?.items ?? []
    }

    /// Polls only while a turn runs; otherwise an event restarts this.
    private func follow() async {
        let id = selected
        guard !id.isEmpty else { return }
        var misses = 0
        repeat {
            let out = await store.peek("chat.get", ["chat_id": id])
            guard !Task.isCancelled, id == selected else { return }
            if let out {
                misses = 0
                state.v = ChatState(out)
                if !state.v.running { return }
            } else {
                misses += 1
                if misses == 20 { return }
            }
            try? await Task.sleep(for: .milliseconds(out == nil ? 1000 : 300))
        } while !Task.isCancelled
    }

    private func newChat() {
        Task {
            guard let out = await store.raw("chat.start", ["workspace_id": project]), let id = out["id"] as? String else { return }
            selected = id
            nudge.v += 1
        }
    }

    private func send() {
        let from = key, message = draft.wrappedValue
        let files = drafts.files[from] ?? []
        guard !state.v.running, !message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !files.isEmpty else { return }
        let task = drafts.task[from]
        drafts.text[from] = ""
        drafts.files[from] = nil
        state.v.running = true
        problem.v = ""
        Task {
            store.errorMessage = nil
            var chat = selected
            // In the widget the first message opens the chat.
            if chat.isEmpty { chat = await store.raw("chat.start", ["workspace_id": project])?["id"] as? String ?? "" }
            var params: [String: Any] = ["chat_id": chat, "message": message]
            if !files.isEmpty { params["files"] = files.map(\.path) }
            if let task {
                params["task_id"] = task.id
                params["expected_version"] = task.version
            }
            let sent = chat.isEmpty ? nil : await store.raw("chat.send", params)
            if !chat.isEmpty { selected = chat }
            if sent == nil {
                problem.v = store.errorMessage ?? L("Not sent.", "Belum terkirim.")
                store.errorMessage = nil
                state.v.running = false
                drafts.text[key] = message
                drafts.files[key] = files
            } else {
                drafts.task[from] = nil
            }
            nudge.v += 1
        }
    }

    private func respond(_ request: String, _ allow: Bool, _ answers: [String: String]?) {
        var params: [String: Any] = ["chat_id": selected, "request_id": request, "allow": allow]
        if let answers { params["answers"] = answers }
        Task {
            await store.send("chat.answer", params)
            nudge.v += 1
        }
    }

    private func delete(_ chat: String) {
        Task {
            await store.send("chat.delete", ["chat_id": chat])
            if selected == chat { selected = "" }
            nudge.v += 1
        }
    }

    private func showChanges() {
        Task { changes.v = await store.raw("chat.changes", ["workspace_id": project]) }
    }
}

struct ChangesSheet: View {
    let changes: [String: Any]
    let close: () -> Void

    var body: some View {
        let files = changes["files"] as? String ?? ""
        VStack(alignment: .leading, spacing: 8) {
            Text(L("Uncommitted changes", "Perubahan belum di-commit")).font(.headline)
            if changes["repository"] as? Bool != true {
                EmptyHint(text: L("This folder is not a Git repository.", "Folder ini bukan repository Git."))
            } else if files.isEmpty {
                EmptyHint(text: L("Nothing has changed.", "Belum ada yang berubah."))
            } else {
                Text(verbatim: files).font(.caption.monospaced()).textSelection(.enabled)
                Divider()
                ScrollView {
                    Text(verbatim: changes["diff"] as? String ?? "").font(.caption.monospaced()).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if changes["truncated"] as? Bool == true { Text(L("The diff is cut off here.", "Diff dipotong di sini.")).font(.caption) }
            }
            HStack {
                Spacer()
                Button(L("Close", "Tutup"), action: close).keyboardShortcut(.cancelAction)
            }
        }
        .padding()
        .frame(minWidth: 640, minHeight: 460)
    }
}
