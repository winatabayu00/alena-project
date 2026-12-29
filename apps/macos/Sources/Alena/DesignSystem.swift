import AlenaKit
import SwiftUI

/// Local view state. `@State` is a macro the Command Line Tools cannot expand.
final class Box<T>: ObservableObject {
    @Published var v: T
    init(_ v: T) { self.v = v }
}

/// English or Indonesian, chosen in Settings or following the system.
func L(_ en: String, _ id: String) -> String {
    let chosen = UserDefaults.standard.string(forKey: "locale")
    let language = chosen ?? Locale.preferredLanguages.first ?? "en"
    return language.hasPrefix("id") ? id : en
}

var accent: Color { Theme.mint }

func statusText(_ status: String) -> String {
    switch status {
    case "todo": L("To do", "Belum")
    case "in_progress": L("In progress", "Dikerjakan")
    case "waiting": L("Waiting", "Menunggu")
    case "awaiting_review": L("Review", "Ditinjau")
    case "completed": L("Done", "Selesai")
    case "cancelled": L("Cancelled", "Dibatalkan")
    default: status.replacingOccurrences(of: "_", with: " ")
    }
}

/// Codes the daemon stores, in the owner's words. An unknown code is shown as it is.
func codeText(_ code: String) -> String {
    switch code {
    case "project": L("Project", "Project")
    case "personal": L("Personal", "Pribadi")
    case "assigned": L("Sent to the agent", "Dikirim ke agent")
    case "running", "claimed": L("Working", "Dikerjakan")
    case "blocked": L("Blocked", "Terhambat")
    case "reported": L("Report received", "Laporan diterima")
    case "lost": L("Lost contact", "Hilang kontak")
    case "success": L("Succeeded", "Berhasil")
    case "partial": L("Partly done", "Sebagian selesai")
    case "accepted": L("Accepted", "Diterima")
    case "completed", "succeeded": L("Done", "Selesai")
    case "failed": L("Failed", "Gagal")
    case "cancelled": L("Cancelled", "Dibatalkan")
    case "queued": L("Waiting to be sent", "Menunggu dikirim")
    case "sent", "delivered": L("Sent", "Terkirim")
    case "received": L("Received", "Diterima")
    case "unknown": L("Outcome unknown", "Hasil tidak diketahui")
    case "R0", "R1": L("Low risk", "Risiko rendah")
    case "R2": L("Medium risk", "Risiko sedang")
    case "R3": L("High risk", "Risiko tinggi")
    case "progress": L("Progress", "Progres")
    case "block": L("Blocked", "Terhambat")
    case "completion": L("Finished", "Selesai")
    case "failure": L("Failed", "Gagal")
    case "task.created": L("A task is created", "Tugas dibuat")
    case "review.submitted": L("A review is submitted", "Review dikirim")
    case "report.submitted": L("An agent reports", "Agent mengirim laporan")
    case "approval.requested": L("An agent asks for a decision", "Agent meminta keputusan")
    default: code.replacingOccurrences(of: "_", with: " ")
    }
}

func senderText(_ kind: String) -> String {
    switch kind {
    case "owner": L("You", "Anda")
    case "assistant": "Alena"
    case "agent": L("Agent", "Agent")
    default: kind
    }
}

func instant(_ text: String) -> Date? {
    let parser = ISO8601DateFormatter()
    parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return parser.date(from: text) ?? ISO8601DateFormatter().date(from: text)
}

/// A stored UTC instant in the owner's clock and language.
func when(_ text: String) -> String {
    guard let date = instant(text) else { return text }
    return date.formatted(Date.FormatStyle(date: .abbreviated, time: .shortened, locale: Locale(identifier: L("en", "id"))))
}

func priorityText(_ priority: String) -> String {
    switch priority {
    case "urgent": L("Urgent", "Mendesak")
    case "high": L("High priority", "Prioritas tinggi")
    case "low": L("Low priority", "Prioritas rendah")
    default: L("Normal priority", "Prioritas normal")
    }
}

/// Stale or disconnected agents are never shown as idle.
func agentState(_ agent: Agent, awaiting: Bool = false) -> (String, String, Color) {
    if agent.connectionStatus != "online" {
        return (L("Disconnected", "Terputus"), "wifi.slash", .secondary)
    }
    if !agent.fresh {
        return (L("Stale: no recent update", "Usang: belum ada kabar terbaru"), "clock.badge.questionmark", .secondary)
    }
    if awaiting {
        return (L("Awaiting your approval", "Menunggu persetujuan Anda"), "hand.raised", .orange)
    }
    return switch agent.observedState {
    case "working": (L("Working", "Bekerja"), "gearshape.2", .blue)
    case "blocked": (L("Blocked", "Terhambat"), "exclamationmark.octagon", .orange)
    case "idle": (L("Idle (turn ended)", "Idle (giliran selesai)"), "pause.circle", .secondary)
    case "done": (L("Done (turn only)", "Selesai (giliran saja)"), "checkmark.circle", .secondary)
    default: (L("Unknown", "Tidak diketahui"), "questionmark.circle", .secondary)
    }
}

struct AgentStateLabel: View {
    @EnvironmentObject var store: AppStore
    let agent: Agent
    var body: some View {
        let (text, icon, color) = agentState(agent, awaiting: store.awaitingApproval(agent))
        Label(text, systemImage: icon).foregroundStyle(color)
    }
}

struct EmptyHint: View {
    let text: String
    var body: some View {
        Text(text).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .center).padding()
    }
}

struct ConnectionBanner: View {
    @EnvironmentObject var store: AppStore
    var body: some View {
        VStack(spacing: 4) {
            if store.demo {
                HStack {
                    Label(L("Demo data — nothing here touches your real tasks", "Data demo — tidak menyentuh tugas asli Anda"), systemImage: "theatermasks")
                    Button(L("Leave demo", "Keluar dari demo")) { store.setDemo(false) }
                }
                    .padding(4).frame(maxWidth: .infinity).background(.yellow.opacity(0.25))
            }
            if case .offline(let why) = store.connection {
                HStack {
                    Label(L("Disconnected: \(why). Showing the last data; changes are disabled.", "Terputus: \(why). Menampilkan data terakhir; perubahan dinonaktifkan."), systemImage: "bolt.horizontal.circle")
                    Button(L("Retry", "Coba lagi")) { store.start() }
                }
                .padding(4).frame(maxWidth: .infinity).background(.orange.opacity(0.25))
            }
            if let error = store.errorMessage {
                HStack {
                    Label(error, systemImage: "exclamationmark.triangle")
                    Spacer()
                    Button(L("Dismiss", "Tutup")) { store.errorMessage = nil }
                }
                .padding(4).background(.red.opacity(0.15))
                .accessibilityIdentifier("error-banner")
            }
        }
    }
}

extension AppStore {
    var writable: Bool { connection == .online }
}

extension AppStore {
    func awaitingApproval(_ agent: Agent) -> Bool {
        pendingApprovals.contains { $0.agentSessionId == agent.id }
    }
}
