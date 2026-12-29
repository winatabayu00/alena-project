import AlenaKit
import SwiftUI

struct AssistantScreen: View {
    @EnvironmentObject var store: AppStore
    var compact = false
    /// The workspace to start in; the Inbox when empty.
    var project = ""
    /// Start the microphone as soon as the screen opens.
    var listening = false
    @StateObject private var conversations = Box<[Conversation]>([])
    @StateObject private var conversation = Box("")
    @StateObject private var messages = Box<[Message]>([])
    @StateObject private var workspace = Box("")
    @StateObject private var text = Box("")
    @StateObject private var include = Box(true)
    @StateObject private var preview = Box<String?>(nil)
    @StateObject private var deleting = Box(false)
    /// What the voice should say about a plan that went to Claude.
    @StateObject private var report = Box("")
    @ObservedObject private var reader = ReadAloud.shared

    var body: some View {
        let mode = store.string("assistant_mode") ?? "off"
        VStack(alignment: .leading) {
            if mode == "off" {
                EmptyHint(text: L("The assistant is off. Choose External PM or Internal in Settings. Everything else works without it.", "Asisten mati. Pilih PM eksternal atau Internal di Pengaturan. Fitur lain tetap berjalan tanpanya."))
                Button(L("Open assistant settings", "Buka pengaturan asisten")) { AppModel.shared.showSettings(.assistant) }.frame(maxWidth: .infinity)
            } else {
                HStack {
                    Picker(L("Scope", "Cakupan"), selection: $workspace.v) {
                        ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
                    }
                    Picker(L("Conversation", "Percakapan"), selection: $conversation.v) {
                        Text(L("New conversation", "Percakapan baru")).tag("")
                        ForEach(conversations.v.filter { $0.workspaceId == workspace.v && $0.mode == mode }) { Text(verbatim: $0.title).tag($0.id) }
                    }
                    if !compact {
                        Button(L("Delete…", "Hapus…"), role: .destructive) { deleting.v = true }.disabled(conversation.v.isEmpty)
                    }
                }
                .labelsHidden()
                .confirmationDialog(L("Delete this conversation?", "Hapus percakapan ini?"), isPresented: $deleting.v) {
                    Button(L("Delete", "Hapus"), role: .destructive) {
                        Task {
                            if await store.send("conversations.delete", ["conversation_id": conversation.v]) { conversation.v = "" }
                        }
                    }
                }
                // A conversation belongs to one workspace; the daemon refuses it from another.
                .onChange(of: workspace.v) { old, _ in if !old.isEmpty { conversation.v = "" } }
                .onChange(of: mode) { conversation.v = "" }
                let vendor = ((store.settings["assistant_provider"] as? [String: Any])?["model"] as? String)?.hasPrefix("gpt-") == true ? "OpenAI" : "Anthropic"
                Label(mode == "internal"
                      ? L("Your message and selected task titles are sent to \(vendor).", "Pesan dan judul tugas terpilih dikirim ke \(vendor).")
                      : L("Your message is typed into the pinned PM session's terminal.", "Pesan diketik ke terminal sesi PM yang dipin."), systemImage: "arrow.up.forward.app")
                    .font(.caption).foregroundStyle(.secondary)
                List {
                    ForEach(messages.v) { m in
                        VStack(alignment: .leading) {
                            HStack {
                                Text(verbatim: [senderText(m.senderKind), ["received", "sent", "succeeded"].contains(m.status) ? nil : codeText(m.status)].compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary)
                                if m.senderKind != "owner" || reader.playing == m.id {
                                    SpeakButton(conversation: conversation.v, message: m.id)
                                }
                            }
                            Text(verbatim: m.content).textSelection(.enabled)
                            if let partial = m.partial {
                                Text(verbatim: partial).foregroundStyle(.secondary).textSelection(.enabled)
                            }
                            ForEach(Array((m.steps ?? []).enumerated()), id: \.offset) { n, step in
                                Text(verbatim: "\(n + 1). \(describe(step))").font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                            }
                            if let error = m.error, m.senderKind == "owner" {
                                Text(verbatim: error).font(.caption).foregroundStyle(.red).textSelection(.enabled)
                                // Never resent by itself. After an unknown outcome it may have arrived already.
                                Button(m.status == "unknown" ? L("Send again (it may have arrived)", "Kirim lagi (mungkin sudah sampai)") : L("Try again", "Coba lagi")) {
                                    text.v = m.content
                                    send()
                                }
                                .disabled(!store.writable)
                            }
                            if m.status == "queued" || (mode == "internal" && m.senderKind == "owner" && m.status == "claimed") {
                                Button(L("Cancel", "Batal")) { Task { await store.send("assistant.cancel", ["message_id": m.id]) } }
                            }
                        }
                    }
                }
                Toggle(L("Include today's task summary", "Sertakan ringkasan tugas hari ini"), isOn: $include.v)
                if mode == "internal", let chosen = store.workspaces.first(where: { $0.id == workspace.v }), let folder = chosen.localPath {
                    Toggle(L("Let the assistant read this project's files (what it reads is sent to \(vendor))", "Izinkan asisten membaca file project ini (yang dibaca dikirim ke \(vendor))"),
                           isOn: Binding(
                            get: { (store.settings["assistant_repo"] as? [String: Any])?[chosen.id] as? String == folder },
                            set: { on in
                                var allowed = store.settings["assistant_repo"] as? [String: Any] ?? [:]
                                allowed[chosen.id] = on ? folder : nil
                                Task { await store.send("settings.update", ["key": "assistant_repo", "value": allowed]) }
                            }))
                        .disabled(!store.writable)
                }
                if mode == "internal", let last = messages.v.last(where: { $0.senderKind == "assistant" }), let plan = planBlock(last.content) {
                    PlanCard(messageId: last.id, workspace: workspace.v, plan: plan) { report.v = $0 }.id(last.id)
                }
                if #available(macOS 26, *), mode == "internal" {
                    VoicePanel(messages: messages.v, conversation: conversation.v, report: report.v, startNow: listening,
                               cancel: { await store.send("assistant.cancel", ["message_id": $0]) },
                               send: { send($0) },
                               draft: { text.v = text.v.isEmpty ? $0 : text.v + " " + $0 })
                }
                if compact, let error = store.errorMessage { Text(verbatim: error).font(.caption).foregroundStyle(Theme.errorText) }
                HStack {
                    TextField(L("Ask Alena…", "Tanya Alena…"), text: $text.v, axis: .vertical).lineLimit(1...5).onSubmit { send() }
                    Button(L("Preview", "Pratinjau")) {
                        Task {
                            preview.v = await store.raw("assistant.preview", ["workspace_id": workspace.v, "include_today": include.v, "message": text.v])?["text"] as? String
                        }
                    }.disabled(text.v.isEmpty)
                    Button(L("Send", "Kirim")) { send() }.disabled(text.v.isEmpty || !store.writable)
                }
            }
        }
        .padding()
        .sheet(isPresented: Binding(get: { preview.v != nil }, set: { if !$0 { preview.v = nil } })) {
            VStack {
                Text(L("Exactly this leaves the app", "Persis ini yang keluar dari aplikasi")).font(.headline)
                ScrollView { Text(verbatim: preview.v ?? "").textSelection(.enabled) }
                Button(L("Close", "Tutup")) { preview.v = nil }.keyboardShortcut(.cancelAction)
            }.padding().frame(width: 480, height: 360)
        }
        .task(id: "\(store.revision)-\(conversation.v)-\(workspace.v)") { await load() }
        // Text arriving raises no event, so look while an answer is being written.
        .task(id: answering) {
            while answering, !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(600))
                await load()
            }
        }
        .onChange(of: conversation.v) { reader.left(conversation.v) }
        .onDisappear { reader.stop() }
    }

    private var answering: Bool {
        store.string("assistant_mode") == "internal"
            && messages.v.last.map { $0.senderKind == "owner" && ["queued", "claimed"].contains($0.status) } == true
    }

    private func load() async {
        if workspace.v.isEmpty { workspace.v = project.isEmpty ? store.inbox?.id ?? "" : project }
        conversations.v = await store.fetch(Page<Conversation>.self, "conversations.list")?.items ?? []
        if conversation.v.isEmpty {
            messages.v = []
        } else {
            let asked = conversation.v
            let found = await store.fetch(ConversationDetail.self, "conversations.get", ["conversation_id": asked])?.messages ?? []
            // Another conversation was opened meanwhile.
            if asked == conversation.v { messages.v = found }
        }
    }

    /// `spoken`: a sentence from voice mode, which leaves whatever is being typed alone.
    private func send(_ spoken: String? = nil) {
        var params: [String: Any] = ["workspace_id": workspace.v, "message": spoken ?? text.v, "include_today": include.v]
        if !conversation.v.isEmpty { params["conversation_id"] = conversation.v }
        if store.string("assistant_mode") == "external_pm" {
            guard let pin = store.settings["pm_target"] as? [String: Any] else {
                store.errorMessage = L("Pin a PM session in Settings first.", "Pin sesi PM di Pengaturan dulu.")
                return
            }
            params["target_session_id"] = pin["agent_session_id"]
            params["target_fingerprint"] = pin["fingerprint"]
        }
        let from = conversation.v
        Task {
            guard let out = await store.raw("assistant.message", params) else {
                // What was said is not lost: it waits in the message box.
                if let spoken { text.v = text.v.isEmpty ? spoken : text.v + " " + spoken }
                return
            }
            VoiceTrace.note("message_submitted")
            if spoken == nil { text.v = "" }
            // Another conversation was opened meanwhile: stay there, and do not read this answer.
            guard conversation.v == from else { return }
            conversation.v = out["conversation_id"] as? String ?? from
            await store.refresh()
            guard let question = out["id"] as? String, conversation.v == out["conversation_id"] as? String else { return }
            // One reader for every way of asking. A spoken question is answered aloud while voice mode
            // is on; a typed or checked one when the owner chose that.
            let listening = reader.host != nil
            let wanted = spoken != nil ? listening : await VoiceSettings.load(store)?.autoRead == true
            if wanted { reader.follow(store, conversation: conversation.v, question: question, announcing: listening) }
        }
    }
}
