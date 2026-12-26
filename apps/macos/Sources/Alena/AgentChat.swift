import AlenaKit
import SwiftUI

/// Write to a coding agent's session from the workspace. It uses the pinned-PM route, so the
/// reply comes back here through `alena pm reply`.
struct AgentChat: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var chosen = Box("")
    @StateObject private var text = Box("")
    /// shortcut: one conversation per agent for this app launch; older ones are in the Alena window.
    @StateObject private var conversations = Box<[String: String]>([:])
    @StateObject private var messages = Box<[Message]>([])
    @StateObject private var problem = Box("")
    @StateObject private var history = Box(false)

    private var live: [Agent] { store.agents.filter { $0.fresh && $0.connectionStatus == "online" } }
    private var agent: Agent? { live.first { $0.id == chosen.v } ?? live.first }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let agent {
                if let last = messages.v.last {
                    Button { history.v = true } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: "\(last.senderKind == "owner" ? L("You", "Anda") : agent.displayName) · \(last.status)")
                                .font(.caption).foregroundStyle(Theme.muted)
                            Text(verbatim: last.content).lineLimit(4).multilineTextAlignment(.leading)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
                HStack {
                    Picker(L("To", "Ke"), selection: Binding(get: { agent.id }, set: { chosen.v = $0 })) {
                        ForEach(live) { Text(verbatim: "\($0.displayName) — \($0.connectionName)").tag($0.id) }
                    }
                    .fixedSize()
                    Spacer()
                    Text(verbatim: agentState(agent).0).font(.caption).foregroundStyle(Theme.muted)
                }
                HStack(alignment: .bottom) {
                    TextField(L("Message to the agent…", "Pesan ke agent…"), text: $text.v, axis: .vertical)
                        .textFieldStyle(.roundedBorder).lineLimit(1...4)
                        .onSubmit { send(to: agent) }
                        .accessibilityIdentifier("chat-message")
                    Button(L("Send", "Kirim")) { send(to: agent) }.disabled(text.v.isEmpty || !store.writable)
                }
                Text(L("Typed into this agent's terminal when you press Send.", "Diketik ke terminal agent ini saat Anda menekan Kirim."))
                    .font(.caption).foregroundStyle(Theme.muted)
            } else {
                Text(L("No live agent. Run `herdr`, start `claude` inside it, then connect.", "Belum ada agent aktif. Jalankan `herdr`, buka `claude` di dalamnya, lalu hubungkan."))
                    .font(.callout).foregroundStyle(Theme.muted)
                Button(L("Connect Herdr", "Hubungkan Herdr"), action: connect)
                    .disabled(!store.writable)
                    .accessibilityIdentifier("chat-connect")
            }
            if !problem.v.isEmpty { Text(verbatim: problem.v).font(.caption).foregroundStyle(Theme.errorText) }
        }
        .padding(.horizontal, 20).padding(.top, 12)
        .task(id: "\(store.revision)-\(agent?.id ?? "")") { await load() }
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
        let message = text.v
        guard !message.isEmpty, let workspace = agent.workspaceId ?? store.inbox?.id else { return }
        Task {
            problem.v = ""
            // Sending is the owner's choice of this session as the one to talk to.
            if store.string("assistant_mode") != "external_pm" {
                guard await store.send("settings.update", ["key": "assistant_mode", "value": "external_pm"]) else { return problem.v = store.errorMessage ?? "" }
            }
            await store.send("settings.update", ["key": "pm_target", "value": ["agent_session_id": agent.id, "fingerprint": agent.targetFingerprint]])
            var params: [String: Any] = [
                "workspace_id": workspace, "message": message, "include_today": false,
                "target_session_id": agent.id, "target_fingerprint": agent.targetFingerprint,
            ]
            if let conversation = conversations.v[agent.id] { params["conversation_id"] = conversation }
            guard let out = await store.raw("assistant.message", params) else { return problem.v = store.errorMessage ?? "" }
            text.v = ""
            conversations.v[agent.id] = out["conversation_id"] as? String ?? conversations.v[agent.id]
            await load()
        }
    }
}
