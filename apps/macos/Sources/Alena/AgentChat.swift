import AlenaKit
import SwiftUI

/// Write to a coding agent's session from the workspace and watch its screen for the answer.
/// Permission prompts are answered in the terminal, never from here.
struct AgentChat: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var chosen = Box("")
    /// A draft per agent, so switching never carries text to another session.
    @StateObject private var drafts = Box<[String: String]>([:])
    /// shortcut: one conversation per agent for this app launch; older ones are in the Alena window.
    @StateObject private var conversations = Box<[String: String]>([:])
    @StateObject private var messages = Box<[Message]>([])
    @StateObject private var problem = Box("")
    @StateObject private var screen = Box("")
    @StateObject private var history = Box(false)

    private var live: [Agent] {
        store.agents.filter { $0.fresh && $0.connectionStatus == "online" && (widgets.project.isEmpty || $0.workspaceId == widgets.project) }
    }
    private var agent: Agent? { live.first { $0.id == chosen.v } ?? live.first }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let agent {
                if !screen.v.isEmpty {
                    ScrollView {
                        Text(verbatim: screen.v).font(.system(size: 11, design: .monospaced))
                            .frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
                    }
                    .defaultScrollAnchor(.bottom)
                    .frame(height: 160).padding(8)
                    .background(Color.black.opacity(0.35), in: RoundedRectangle(cornerRadius: 8))
                    .help(L("Read only. Answer prompts in the terminal.", "Hanya dibaca. Jawab prompt di terminal."))
                    .accessibilityLabel(L("Screen of \(agent.displayName)", "Layar \(agent.displayName)"))
                }
                if let last = messages.v.last {
                    Button { history.v = true } label: {
                        Text(verbatim: "\(L("You", "Anda")) · \(last.status): \(last.content)")
                            .font(.caption).foregroundStyle(Theme.muted).lineLimit(1)
                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
                if agent.observedState == "blocked" {
                    Button(L("Answer it in the terminal: open", "Jawab di terminal: buka")) {
                        Task { await store.openTerminal(agent.id) }
                    }
                }
                HStack {
                    Picker(L("To", "Ke"), selection: Binding(get: { agent.id }, set: { chosen.v = $0 })) {
                        ForEach(live) { Text(verbatim: "\($0.displayName) — \($0.connectionName)").tag($0.id) }
                    }
                    .fixedSize()
                    Spacer()
                    Text(verbatim: agentState(agent, awaiting: store.awaitingApproval(agent)).0).font(.caption).foregroundStyle(Theme.muted)
                }
                HStack(alignment: .bottom) {
                    TextField(L("Message to the agent…", "Pesan ke agent…"), text: Binding(get: { drafts.v[agent.id] ?? "" }, set: { drafts.v[agent.id] = $0 }), axis: .vertical)
                        .textFieldStyle(.roundedBorder).lineLimit(1...4)
                        .onSubmit { send(to: agent) }
                        .accessibilityIdentifier("chat-message")
                    Button(L("Send", "Kirim")) { send(to: agent) }.disabled((drafts.v[agent.id] ?? "").isEmpty || !store.writable)
                }
                Text(L("Typed into this agent's terminal when you press Send.", "Diketik ke terminal agent ini saat Anda menekan Kirim."))
                    .font(.caption).foregroundStyle(Theme.muted)
            } else if !widgets.project.isEmpty {
                Text(L("No agent is running in this project.", "Belum ada agent di project ini.")).font(.callout).foregroundStyle(Theme.muted)
                Button(L("Start Claude here", "Mulai Claude di sini")) { Task { await store.startAgent(in: widgets.project) } }
                    .disabled(!store.writable)
                Text(L("It gets Alena access to this project only, for \((store.settings["agent_grant_days"] as? Int) ?? 30) days. Change or revoke it in Settings.", "Ia mendapat akses Alena hanya ke project ini, selama \((store.settings["agent_grant_days"] as? Int) ?? 30) hari. Ubah atau cabut di Settings."))
                    .font(.caption).foregroundStyle(Theme.muted)
            } else {
                Text(L("No live agent. Run `herdr`, start `claude` inside it, then connect.", "Belum ada agent aktif. Jalankan `herdr`, buka `claude` di dalamnya, lalu hubungkan."))
                    .font(.callout).foregroundStyle(Theme.muted)
                Button(L("Connect Herdr", "Hubungkan Herdr"), action: connect)
                    .disabled(!store.writable)
                    .accessibilityIdentifier("chat-connect")
            }
            // Also shows why adding a project or starting its agent failed.
            if let error = problem.v.isEmpty ? store.errorMessage : problem.v {
                Text(verbatim: error).font(.caption).foregroundStyle(Theme.errorText)
            }
        }
        .padding(.horizontal, 20).padding(.top, 12)
        .task(id: "\(store.revision)-\(agent?.id ?? "")") { await load() }
        .task(id: agent?.targetFingerprint ?? "") { await watch() }
        .sheet(isPresented: $history.v) {
            VStack {
                List(messages.v) { m in
                    VStack(alignment: .leading) {
                        Text(verbatim: "\(m.senderKind) · \(m.status)").font(.caption).foregroundStyle(.secondary)
                        Text(verbatim: m.content).textSelection(.enabled)
                    }
                }
                Button(L("Close", "Tutup")) { history.v = false }.keyboardShortcut(.cancelAction).padding(.bottom, 12)
            }
            .frame(width: 460, height: 520)
        }
    }

    private func load() async {
        guard let agent, let conversation = conversations.v[agent.id] else { return messages.v = [] }
        messages.v = await store.fetch(ConversationDetail.self, "conversations.get", ["conversation_id": conversation])?.messages ?? []
    }

    /// shortcut: polls while the widget lives; subscribe to Herdr output events if this costs too much.
    private func watch() async {
        screen.v = ""
        guard let agent else { return }
        while !Task.isCancelled {
            // A runtime without screen reading answers nothing, and the box stays hidden.
            let text = await store.peek("agents.screen", ["target_session_id": agent.id, "target_fingerprint": agent.targetFingerprint])?["text"] as? String
            screen.v = (text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            try? await Task.sleep(for: .seconds(2))
        }
    }

    /// The owner's click connects; Alena never starts Herdr itself.
    private func connect() {
        Task {
            problem.v = ""
            let found = await store.fetch(Page<Endpoint>.self, "runtimes.discover")?.items.filter { $0.kind == "herdr" } ?? []
            for endpoint in found {
                await store.send("runtimes.connect", ["kind": endpoint.kind, "name": endpoint.name, "endpoint": endpoint.endpoint])
            }
            if found.isEmpty { problem.v = L("No Herdr session found.", "Sesi Herdr tidak ditemukan.") }
        }
    }

    private func send(to agent: Agent) {
        let message = drafts.v[agent.id] ?? ""
        guard !message.isEmpty, let workspace = agent.workspaceId ?? store.inbox?.id else { return }
        Task {
            problem.v = ""
            // Sending is the owner's choice of this session as the one to talk to.
            if store.string("assistant_mode") != "external_pm" {
                guard await store.send("settings.update", ["key": "assistant_mode", "value": "external_pm"]) else { return problem.v = store.errorMessage ?? "" }
            }
            await store.send("settings.update", ["key": "pm_target", "value": ["agent_session_id": agent.id, "fingerprint": agent.targetFingerprint]])
            var params: [String: Any] = [
                "workspace_id": workspace, "message": message, "include_today": false, "reply_hint": false,
                "target_session_id": agent.id, "target_fingerprint": agent.targetFingerprint,
            ]
            if let conversation = conversations.v[agent.id] { params["conversation_id"] = conversation }
            guard let out = await store.raw("assistant.message", params) else { return problem.v = store.errorMessage ?? "" }
            drafts.v[agent.id] = ""
            conversations.v[agent.id] = out["conversation_id"] as? String ?? conversations.v[agent.id]
            await load()
        }
    }
}
