import AlenaKit
import SwiftUI

/// Exact target and exact prompt, confirmed by the owner before anything is sent.
struct DispatchSheet: View {
    @EnvironmentObject var store: AppStore
    @Environment(\.dismiss) private var dismiss
    let task: TaskItem
    var proposal: Proposal?
    /// Set when shown inside the workspace instead of as a sheet.
    var close: (() -> Void)?
    @StateObject private var target = Box("")
    @StateObject private var prompt = Box("")
    @StateObject private var criteria = Box("")
    @StateObject private var appended = Box("")

    /// The owner's words; Alena's report instructions are shown separately below.
    private var composed: String {
        criteria.v.isEmpty ? prompt.v : "\(prompt.v)\n\n\(L("Acceptance criteria", "Kriteria penerimaan")):\n\(criteria.v)"
    }

    private func finish() { if let close { close() } else { dismiss() } }

    var body: some View {
        let usable = store.agents.filter { $0.fresh && $0.connectionStatus == "online" && $0.workspaceId == task.workspaceId }
        let agent = usable.first { $0.id == target.v }
        Form {
            Text(verbatim: task.title).font(.headline)
            if usable.isEmpty {
                EmptyHint(text: L("No live agent is linked to this workspace.", "Tidak ada agent aktif yang tertaut ke workspace ini."))
                if store.workspaces.first(where: { $0.id == task.workspaceId })?.localPath?.isEmpty == false {
                    Button(L("Start Claude in this project", "Mulai Claude di project ini")) { Task { await store.startAgent(in: task.workspaceId) } }.disabled(!store.writable)
                } else {
                    Button(L("Link an agent in Settings…", "Tautkan agent di Pengaturan…")) { finish(); AppModel.shared.showSettings(.agents) }
                }
            }
            Picker(L("Target", "Target"), selection: $target.v) {
                Text(L("Choose…", "Pilih…")).tag("")
                ForEach(usable) { a in Text(verbatim: "\(a.displayName) — \(a.provider) — \(a.connectionName)").tag(a.id) }
            }
            if let agent {
                AgentStateLabel(agent: agent)
                LabeledContent(L("Observed", "Diamati"), value: when(agent.observedAt))
            }
            TextField(L("Prompt sent to the agent", "Prompt yang dikirim ke agent"), text: $prompt.v, axis: .vertical).lineLimit(6...14)
            TextField(L("Acceptance criteria (optional)", "Kriteria penerimaan (opsional)"), text: $criteria.v, axis: .vertical).lineLimit(2...6)
            if !appended.v.isEmpty {
                DisclosureGroup(L("Alena adds this below your text", "Alena menambahkan ini di bawah teks Anda")) {
                    Text(verbatim: appended.v).font(.caption.monospaced()).textSelection(.enabled)
                }
            }
            Text(L("This text is typed into the agent's terminal once. It is not retried if the outcome is unknown.", "Teks ini diketik ke terminal agent satu kali. Tidak diulang bila hasilnya tidak diketahui."))
                .font(.caption).foregroundStyle(.secondary)
            if let agent, !["idle", "done"].contains(agent.observedState) {
                Text(L("This agent is busy. Sending opens when its turn ends.", "Agent ini sedang sibuk. Bisa dikirim setelah gilirannya selesai.")).font(.caption).foregroundStyle(.orange)
            }
            HStack {
                Spacer()
                Button(L("Cancel", "Batal")) { finish() }.keyboardShortcut(.cancelAction)
                Button(L("Send to agent", "Kirim ke agent")) {
                    guard let agent else { return }
                    var params: [String: Any] = [
                        "task_id": task.id, "target_session_id": agent.id, "prompt": composed,
                        "expected_version": task.version, "target_fingerprint": agent.targetFingerprint,
                        "owner_confirmation": UUID().uuidString,
                    ]
                    if let proposal { params["proposal_id"] = proposal.id }
                    Task { if await store.send("runs.dispatch", params) { finish() } }
                }
                .disabled(agent == nil || prompt.v.isEmpty || !["idle", "done"].contains(agent?.observedState ?? "") || !store.writable)
            }
            if let error = store.errorMessage { Text(error).foregroundStyle(.red) }
        }
        .formStyle(.grouped)
        .frame(minWidth: close == nil ? 520 : nil, minHeight: close == nil ? 420 : nil)
        .task { appended.v = await store.raw("runs.dispatch_preview", ["task_id": task.id])?["appended"] as? String ?? "" }
        .onAppear {
            target.v = proposal?.agentSessionId ?? ""
            prompt.v = proposal?.prompt ?? [task.title, task.description].filter { !$0.isEmpty }.joined(separator: "\n\n")
        }
    }
}

struct RunRow: View {
    @EnvironmentObject var store: AppStore
    let run: Run
    @StateObject private var inspecting = Box(false)

    var body: some View {
        HStack {
            VStack(alignment: .leading) {
                Text(verbatim: run.taskTitle ?? run.id)
                Text(verbatim: [codeText(run.state), run.deliveryState.map { "\(L("delivery", "pengiriman")): \(codeText($0))" }, run.agentName].compactMap { $0 }.joined(separator: " · "))
                    .font(.caption).foregroundStyle(.secondary)
                if let why = run.failureReason { Text(verbatim: why).font(.caption).foregroundStyle(.orange) }
            }
            Spacer()
            Button(run.taskStatus == "awaiting_review" ? L("Review…", "Tinjau…") : L("Details…", "Detail…")) { inspecting.v = true }
        }
        .sheet(isPresented: $inspecting.v) { RunInspector(run: run).environmentObject(store) }
    }
}

struct RunInspector: View {
    @EnvironmentObject var store: AppStore
    @Environment(\.dismiss) private var dismiss
    let run: Run
    @StateObject private var detail = Box<RunDetail?>(nil)
    @StateObject private var notes = Box("")
    @StateObject private var override = Box("")
    @StateObject private var checklist = Box<[Subtask]>([])

    var body: some View {
        VStack(alignment: .leading) {
            Text(verbatim: run.taskTitle ?? L("Run", "Run")).font(.title2)
            List {
                if detail.v?.reports.isEmpty ?? true { EmptyHint(text: L("No report yet.", "Belum ada laporan.")) }
                ForEach(detail.v?.reports ?? []) { report in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: "#\(report.seq) " + [codeText(report.kind), report.outcome.map(codeText)].compactMap { $0 }.joined(separator: " · ")).font(.headline)
                        Text(verbatim: report.summary).textSelection(.enabled)
                        ForEach(Array((report.evidence.tests ?? []).enumerated()), id: \.offset) { _, test in
                            Label("\(test.name ?? test.command ?? "test"): \(test.status ?? "?") (\(L("agent-reported", "klaim agent")))", systemImage: "testtube.2").font(.caption)
                        }
                        ForEach(report.evidence.changedPaths ?? [], id: \.self) { Text(verbatim: $0).font(.caption.monospaced()) }
                        // Shown as text: an agent-supplied link is never opened automatically.
                        if let url = report.evidence.prUrl { Text(verbatim: url).font(.caption).textSelection(.enabled) }
                        ForEach(report.limitations, id: \.self) { Label($0, systemImage: "exclamationmark.circle").font(.caption) }
                        AttachmentList(reportID: report.id)
                    }
                }
                if let reviews = detail.v?.reviews, !reviews.isEmpty {
                    Section(L("Review history", "Riwayat review")) {
                        ForEach(Array(reviews.enumerated()), id: \.offset) { _, review in
                            VStack(alignment: .leading) {
                                Text(verbatim: "\(review.decision == "accept" ? L("Accepted", "Diterima") : L("Changes requested", "Diminta revisi")) · \(when(review.reviewedAt))").font(.caption.bold())
                                ForEach([review.notes, review.overrideReason].compactMap { $0 }, id: \.self) { Text(verbatim: $0).font(.caption).textSelection(.enabled) }
                            }
                        }
                    }
                }
            }
            if !checklist.v.isEmpty {
                Text(L("Review checklist", "Checklist review")).font(.headline)
                ForEach(checklist.v) { step in
                    Toggle(isOn: Binding(get: { step.checked != 0 }, set: { on in
                        Task { await store.send("subtasks.set_checked", ["subtask_id": step.id, "checked": on, "expected_version": step.version]) }
                    })) { Text(verbatim: step.title) }
                }
            }
            if run.taskStatus == "awaiting_review", let report = run.latestReportId {
                TextField(L("Review notes", "Catatan review"), text: $notes.v)
                TextField(L("Reason to accept despite gaps (if any)", "Alasan menerima meski ada celah (bila ada)"), text: $override.v)
                HStack {
                    Button(L("Accept and complete", "Terima dan selesaikan")) { review("accept", report) }
                    Button(L("Request changes", "Minta revisi")) { review("revise", report) }
                }.disabled(!store.writable)
            }
            if run.deliveryState == "unknown" {
                Text(L("The send may or may not have arrived. Check the agent's terminal, then record what you saw. Nothing is sent again.", "Pengiriman mungkin sampai, mungkin tidak. Periksa terminal agent, lalu catat hasilnya. Tidak ada yang dikirim ulang."))
                    .font(.caption)
                HStack {
                    Button(L("It arrived", "Sampai")) { reconcile("sent") }
                    Button(L("It did not arrive", "Tidak sampai")) { reconcile("lost") }
                }.disabled(!store.writable)
            }
            if let error = store.errorMessage { Text(error).foregroundStyle(.red) }
            HStack {
                if ["assigned", "running", "blocked"].contains(run.state) {
                    Button(L("Stop tracking this run", "Berhenti melacak run ini"), role: .destructive) {
                        Task { await store.send("runs.cancel_local", ["run_id": run.id, "expected_version": run.version, "reason": "cancelled by owner"]) }
                    }
                    .help(L("The agent itself keeps running; stop it in its terminal.", "Agent tetap berjalan; hentikan di terminalnya."))
                }
                Spacer()
                Button(L("Close", "Tutup")) { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .padding()
        .frame(minWidth: 560, minHeight: 460)
        .task(id: store.revision) {
            detail.v = await store.fetch(RunDetail.self, "runs.get", ["run_id": run.id])
            checklist.v = await store.fetch(TaskDetail.self, "tasks.get", ["task_id": run.taskId])?.subtasks ?? []
        }
    }

    private func reconcile(_ outcome: String) {
        Task { if await store.send("runs.reconcile", ["run_id": run.id, "outcome": outcome, "reason": "checked in the terminal by the owner"]) { dismiss() } }
    }

    private func review(_ decision: String, _ report: String) {
        var params: [String: Any] = [
            "task_id": run.taskId, "run_id": run.id, "report_id": report, "decision": decision,
            "expected_version": run.taskVersion ?? 0,
        ]
        if !notes.v.isEmpty { params["notes"] = notes.v }
        if !override.v.isEmpty { params["override_reason"] = override.v }
        Task { if await store.send("reviews.submit", params) { dismiss() } }
    }
}

struct AgentsScreen: View {
    @EnvironmentObject var store: AppStore
    @AppStorage("agentsTab") private var tab = "agents"
    @StateObject private var runtimes = Box<[Runtime]>([])
    @StateObject private var found = Box<[Endpoint]>([])

    var body: some View {
        VStack(spacing: 0) {
            Picker("", selection: $tab) {
                Text(L("Agents and runs", "Agent dan run")).tag("agents")
                Text(L("Claude chat", "Chat Claude") + (store.waitingChats.isEmpty ? "" : " (\(store.waitingChats.count))")).tag("chat")
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize().padding(8)
            .accessibilityIdentifier("agents-tab")
            if tab == "chat" { ChatScreen() } else { overview }
        }
    }

    private var overview: some View {
        List {
            if !store.runsToReview.isEmpty {
                Section(L("Waiting for your review", "Menunggu review Anda")) { ForEach(store.runsToReview) { RunRow(run: $0) } }
            }
            Section(L("Agents", "Agent")) {
                if store.agents.isEmpty { EmptyHint(text: L("No agents. Connect Herdr below, then link a workspace.", "Belum ada agent. Hubungkan Herdr di bawah, lalu tautkan workspace.")) }
                ForEach(store.agents) { agent in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(verbatim: agent.displayName)
                            Text(verbatim: "\(agent.provider) · \(agent.connectionName) · \(when(agent.observedAt))").font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        AgentStateLabel(agent: agent)
                        Button(L("Open pane", "Buka pane")) {
                            Task { await store.openTerminal(agent.id) }
                        }.disabled(agent.connectionStatus != "online")
                    }
                }
            }
            Section("Herdr") {
                ForEach(runtimes.v) { runtime in
                    HStack {
                        Text(verbatim: "\(runtime.name) — \(runtime.status == "online" ? L("connected", "tersambung") : runtime.status == "connecting" ? L("connecting…", "menyambung…") : L("not connected", "tidak tersambung"))")
                        Spacer()
                        Button(L("Disconnect", "Putuskan")) { Task { await store.send("runtimes.disconnect", ["connection_id": runtime.id]) } }
                    }
                }
                Button(L("Look for Herdr sessions", "Cari sesi Herdr")) {
                    Task { found.v = await store.fetch(Page<Endpoint>.self, "runtimes.discover")?.items ?? [] }
                }
                ForEach(found.v) { endpoint in
                    HStack {
                        Text(verbatim: "\(endpoint.name) — \(endpoint.endpoint)").lineLimit(1)
                        Spacer()
                        Button(L("Connect", "Hubungkan")) {
                            Task { await store.send("runtimes.connect", ["kind": endpoint.kind, "name": endpoint.name, "endpoint": endpoint.endpoint]) }
                        }
                    }
                }
            }
            Section(L("Runs", "Run")) {
                if store.runs.isEmpty { EmptyHint(text: L("No runs yet. Send a task to an agent to start one.", "Belum ada run. Kirim tugas ke agent untuk memulainya.")) }
                ForEach(store.runs.filter { run in !store.runsToReview.contains { $0.id == run.id } }) { RunRow(run: $0) }
            }
        }
        .task(id: store.revision) { runtimes.v = await store.fetch(Page<Runtime>.self, "runtimes.list")?.items ?? [] }
    }
}

/// Files the owner chose to keep with a report; copied into Alena's own folder.
struct AttachmentList: View {
    @EnvironmentObject var store: AppStore
    let reportID: String
    @StateObject private var files = Box<[Attachment]>([])

    var body: some View {
        VStack(alignment: .leading) {
            ForEach(files.v) { file in
                HStack {
                    // Reveal only: the file is never opened or executed by Alena.
                    Button(file.displayName) { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: file.path)]) }
                        .buttonStyle(.link)
                    Text(verbatim: ByteCountFormatter.string(fromByteCount: Int64(file.byteSize), countStyle: .file)).font(.caption)
                    Button(role: .destructive) { Task { await store.send("attachments.delete", ["id": file.id]) } } label: { Image(systemName: "trash") }
                        .buttonStyle(.plain).accessibilityLabel(L("Remove attachment", "Hapus lampiran"))
                }
            }
            Button(L("Attach a file…", "Lampirkan file…"), action: choose).disabled(!store.writable)
        }
        .task(id: store.revision) { files.v = await store.fetch(Page<Attachment>.self, "attachments.list", ["report_id": reportID])?.items ?? [] }
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await store.send("attachments.add", ["report_id": reportID, "path": url.path]) }
    }
}
