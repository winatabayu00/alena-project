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
                Label(L("Demo data — nothing here touches your real tasks", "Data demo — tidak menyentuh tugas asli Anda"), systemImage: "theatermasks")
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
