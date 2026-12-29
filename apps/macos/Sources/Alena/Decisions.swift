import AlenaKit
import SwiftUI

/// The owner's decision and whether the agent has it are two different facts.
@MainActor
func decisionLabel(_ status: String, _ decision: String?) -> String {
    switch (status, decision) {
    case ("decided", "approve"), ("decided", "select"): L("Approved", "Disetujui")
    case ("decided", "reject"): L("Rejected", "Ditolak")
    case ("pending", _): L("Waiting for you", "Menunggu Anda")
    case ("expired", _): L("Expired", "Kedaluwarsa")
    case ("stale", _): L("Stale: the agent changed", "Usang: agent berubah")
    case ("cancelled", _): L("Cancelled", "Dibatalkan")
    default: status
    }
}

@MainActor
func deliveryLabel(_ state: String?) -> String? {
    switch state {
    case nil: nil
    case "queued": L("not collected by the agent yet", "belum diambil agent")
    case "succeeded": L("delivered to the agent", "sudah diterima agent")
    case "failed": L("not delivered", "tidak terkirim")
    case "unknown": L("delivery unknown", "pengiriman tidak diketahui")
    case "cancelled": L("delivery cancelled", "pengiriman dibatalkan")
    default: state
    }
}

struct DecisionsScreen: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var selected = Box<ApprovalSummary?>(nil)

    var body: some View {
        List {
            Section(L("Waiting for you", "Menunggu Anda")) {
                if store.pendingApprovals.isEmpty { EmptyHint(text: L("Nothing to decide.", "Tidak ada keputusan tertunda.")) }
                ForEach(store.pendingApprovals) { row($0) }
            }
            if !store.proposals.isEmpty {
                Section(L("Proposed assignments (nothing sent yet)", "Usulan penugasan (belum dikirim)")) {
                    ForEach(store.proposals) { ProposalRow(proposal: $0) }
                }
            }
            Section(L("History", "Riwayat")) { ForEach(store.approvals.filter { $0.status != "pending" }) { row($0) } }
        }
        .sheet(item: $selected.v) { DecisionSheet(id: $0.id).environmentObject(store) }
    }

    private func row(_ a: ApprovalSummary) -> some View {
        Button { selected.v = a } label: {
            HStack {
                VStack(alignment: .leading) {
                    Text(verbatim: a.question).lineLimit(2)
                    Text(verbatim: [a.workspaceName, a.agentName, a.taskTitle].compactMap { $0 }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(.secondary)
                    Text(verbatim: [codeText(a.risk), decisionLabel(a.status, a.decision), deliveryLabel(a.deliveryState), a.status == "pending" ? "\(L("expires", "kedaluwarsa")) \(when(a.expiresAt))" : nil].compactMap { $0 }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Image(systemName: "chevron.right")
            }
        }.buttonStyle(.plain)
    }
}

struct ProposalRow: View {
    @EnvironmentObject var store: AppStore
    let proposal: Proposal
    @StateObject private var task = Box<TaskItem?>(nil)

    var body: some View {
        HStack {
            VStack(alignment: .leading) {
                Text(verbatim: proposal.taskTitle)
                Text(verbatim: proposal.prompt).font(.caption).lineLimit(2).foregroundStyle(.secondary)
            }
            Spacer()
            Button(L("Review…", "Tinjau…")) { Task { task.v = await store.fetch(TaskItem.self, "tasks.get", ["task_id": proposal.taskId]) } }
        }
        .sheet(item: $task.v) { DispatchSheet(task: $0, proposal: proposal).environmentObject(store) }
    }
}

struct DecisionSheet: View {
    @EnvironmentObject var store: AppStore
    @Environment(\.dismiss) private var dismiss
    let id: String
    @StateObject private var approval = Box<ApprovalDetail?>(nil)
    @StateObject private var action = Box("")
    @StateObject private var reason = Box("")
    @StateObject private var signing = Box(false)

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let a = approval.v {
                Text(verbatim: a.question).font(.title3).textSelection(.enabled)
                Text(verbatim: "\(codeText(a.risk)) · \(codeText(a.source))").font(.caption)
                Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 3) {
                    fact(L("Project", "Project"), a.workspaceName)
                    fact(L("Agent", "Agent"), a.agentName)
                    fact(L("Task", "Tugas"), a.taskTitle)
                    fact(L("Run", "Run"), a.runId)
                    fact(L("Terminal", "Terminal"), a.externalPaneId)
                    fact(L("Asked", "Diminta"), a.createdAt.map(when))
                    fact(L("Expires", "Kedaluwarsa"), when(a.expiresAt))
                    fact(L("Decision", "Keputusan"), [decisionLabel(a.status, a.decision?.decision), a.decision?.optionId].compactMap { $0 }.joined(separator: " · "))
                    fact(L("Delivery", "Pengiriman"), deliveryLabel(a.decision?.deliveryState))
                }
                .font(.caption)
                Text(L("Exact action requested", "Aksi persis yang diminta")).font(.headline)
                ScrollView { Text(verbatim: action.v).font(.body.monospaced()).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading) }
                    .frame(minHeight: 80, maxHeight: 200)
                Text(verbatim: "target \(a.targetFingerprint.prefix(12)) · request \(a.requestFingerprint.prefix(12))")
                    .font(.caption).foregroundStyle(.secondary)
                if a.status == "pending" {
                    TextField(L("Reason (optional)", "Alasan (opsional)"), text: $reason.v)
                    let direct = a.canDirectRespond != 0 && store.flag("direct_approval")
                    if !direct {
                        Label(L("Approving from Alena is off for this request. Answer it in the agent's terminal, or reject here.", "Persetujuan dari Alena tidak aktif untuk permintaan ini. Jawab di terminal agent, atau tolak di sini."), systemImage: "terminal")
                    }
                    ForEach(a.options) { option in
                        HStack {
                            VStack(alignment: .leading) {
                                Text(verbatim: option.label)
                                Text(verbatim: option.meaning).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            // No button is a default action: approval is always a deliberate click.
                            Button(L("Approve once", "Setujui sekali")) { decide(a, a.kind == "choice" ? "select" : "approve", option.id) }
                                .disabled(!direct || !store.writable || signing.v)
                        }
                    }
                    Button(L("Reject", "Tolak"), role: .destructive) { decide(a, "reject", nil) }.disabled(!store.writable)
                }
            } else {
                ProgressView()
            }
            if let error = store.errorMessage { Text(error).foregroundStyle(.red) }
            HStack {
                if let target = approval.v?.agentSessionId {
                    Button(L("Open terminal", "Buka terminal")) { Task { await store.openTerminal(target) } }
                }
                Spacer()
                Button(L("Close without deciding", "Tutup tanpa memutuskan")) { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .padding()
        .frame(minWidth: 520, minHeight: 380)
        .task(id: store.revision) { await load() }
    }

    @ViewBuilder private func fact(_ name: String, _ value: String?) -> some View {
        if let value {
            GridRow {
                Text(verbatim: name).foregroundStyle(.secondary)
                Text(verbatim: value).textSelection(.enabled)
            }
        }
    }

    private func load() async {
        guard let raw = await store.raw("approvals.get", ["approval_id": id]) else { return }
        approval.v = try? decode(ApprovalDetail.self, from: JSONSerialization.data(withJSONObject: raw))
        if let details = raw["action_details"],
           let pretty = try? JSONSerialization.data(withJSONObject: details, options: [.prettyPrinted, .sortedKeys, .fragmentsAllowed]) {
            action.v = String(decoding: pretty, as: UTF8.self)
        }
    }

    private func decide(_ a: ApprovalDetail, _ decision: String, _ option: String?) {
        let confirmation = UUID().uuidString
        var params: [String: Any] = [
            "approval_id": a.id, "expected_version": a.version, "fingerprint": a.requestFingerprint,
            "decision": decision, "confirmation_id": confirmation,
        ]
        if let option { params["option_id"] = option }
        if !reason.v.isEmpty { params["reason"] = reason.v }
        let message = OwnerKey.message(id: a.id, fingerprint: a.requestFingerprint, version: a.version, decision: decision, option: option ?? "", confirmation: confirmation)
        let directory = store.directory
        let reasonText = L("approve this agent request", "menyetujui permintaan agent ini")
        let base = params
        signing.v = true
        Task {
            defer { signing.v = false }
            var params = base
            if decision != "reject" {
                do {
                    // The Touch ID prompt blocks its caller, so it must not be the main thread.
                    params["signature"] = try await Task.detached { try OwnerKey(directory: directory).sign(message, reason: reasonText) }.value
                } catch {
                    store.errorMessage = L("Not approved: \(error.localizedDescription)", "Tidak disetujui: \(error.localizedDescription)")
                    return
                }
            }
            if await store.send("approvals.decide", params) { dismiss() }
        }
    }
}
