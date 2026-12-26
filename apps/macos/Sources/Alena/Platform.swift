import AppKit
import AlenaKit
import EventKit
import ServiceManagement
import UserNotifications

/// UserNotifications needs a real .app bundle; unbundled development runs skip it.
@MainActor
final class Notifier: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Notifier()
    private var seen: Set<String> = []
    var available: Bool { Bundle.main.bundleIdentifier != nil && Bundle.main.bundleURL.pathExtension == "app" }
    var open: ((Notice.Screen) -> Void)?

    /// Clicks are delivered only if the delegate is set at launch.
    func activate(open: @escaping (Notice.Screen) -> Void) {
        self.open = open
        if available { UNUserNotificationCenter.current().delegate = self }
    }

    func requestPermission() async -> Bool {
        guard available else { return false }
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        return (try? await center.requestAuthorization(options: [.alert, .sound])) ?? false
    }

    /// Generic text only: nothing sensitive reaches the lock screen. A click opens a screen and decides nothing.
    func attention(_ notices: [Notice], enabled: Bool, quiet: Bool) {
        // What arrives in quiet hours stays unseen and is announced when the hours end.
        if quiet { return }
        let fresh = notices.filter { !seen.contains($0.id) }
        // Forget what is resolved, so an agent that gets blocked again is announced again.
        seen = Set(notices.map(\.id))
        guard available, enabled else { return }
        for notice in fresh {
            let content = UNMutableNotificationContent()
            content.title = "Alena"
            content.body = notice.body
            content.userInfo = ["screen": notice.screen.rawValue]
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: notice.id, content: content, trigger: nil))
        }
    }

    nonisolated func userNotificationCenter(_: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let screen = (response.notification.request.content.userInfo["screen"] as? String).flatMap(Notice.Screen.init)
        await MainActor.run { open?(screen ?? .decisions) }
    }
}

/// Something that waits for the owner.
/// shortcut: a click opens the screen that lists it, not the item's own sheet.
struct Notice: Equatable {
    enum Screen: String { case decisions, agents }
    let id: String
    let body: String
    let screen: Screen
}

@MainActor
func attentionNotices(approvals: [ApprovalSummary], runs: [Run], agents: [Agent]) -> [Notice] {
    approvals.map { Notice(id: $0.id, body: L("A decision is waiting for you.", "Ada keputusan yang menunggu Anda."), screen: .decisions) }
        + runs.filter { $0.taskStatus == "awaiting_review" }.compactMap { run in
            run.latestReportId.map { Notice(id: "review-\($0)", body: L("Work is waiting for your review.", "Ada pekerjaan yang menunggu review Anda."), screen: .agents) }
        }
        + agents.filter { $0.observedState == "blocked" && $0.fresh }.map {
            Notice(id: "blocked-\($0.targetFingerprint)", body: L("An agent is blocked and may need you.", "Ada agent yang terhambat dan mungkin membutuhkan Anda."), screen: .agents)
        }
}

/// `{"start":"22:00","end":"07:00"}`, possibly spanning midnight.
func isQuiet(_ setting: Any?, now: Date = Date()) -> Bool {
    guard let hours = setting as? [String: String], let start = hours["start"], let end = hours["end"], start != end else { return false }
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.dateFormat = "HH:mm"
    let time = formatter.string(from: now)
    return start < end ? (time >= start && time < end) : (time >= start || time < end)
}

enum LoginItem {
    static var enabled: Bool { SMAppService.mainApp.status == .enabled }
    static func set(_ on: Bool) throws {
        if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
    }
}

/// Optional: only adds events for blocks the owner creates. Denial leaves the local schedule intact.
@MainActor
enum CalendarBridge {
    private static let store = EKEventStore()

    static func requestAccess() async -> Bool {
        guard Bundle.main.object(forInfoDictionaryKey: "NSCalendarsWriteOnlyAccessUsageDescription") != nil else { return false }
        return (try? await store.requestWriteOnlyAccessToEvents()) ?? false
    }

    static func add(title: String, start: Date, end: Date) async -> String? {
        guard await requestAccess() else {
            return L("Calendar access is not available. The block is saved in Alena only.", "Akses Calendar tidak tersedia. Blok hanya tersimpan di Alena.")
        }
        let event = EKEvent(eventStore: store)
        event.title = title
        event.startDate = start
        event.endDate = end
        event.calendar = store.defaultCalendarForNewEvents
        do {
            try store.save(event, span: .thisEvent)
            return nil
        } catch {
            return error.localizedDescription
        }
    }
}

/// A script that attaches a terminal to a Herdr session; nil for a name a shell could misread.
func herdrAttachScript(session: String) -> String? {
    guard session.range(of: "^[A-Za-z0-9._-]+$", options: .regularExpression) != nil else { return nil }
    return "#!/bin/zsh -l\nexec herdr\(session == "default" ? "" : " --session \(session)")\n"
}

extension AppStore {
    /// Focus the agent's pane, then bring up a terminal that shows it.
    @MainActor
    func openTerminal(_ agentId: String) async {
        guard await send("agents.open_origin", ["target_session_id": agentId]),
            let name = agents.first(where: { $0.id == agentId })?.connectionName,
            await fetch(Page<Runtime>.self, "runtimes.list")?.items.first(where: { $0.name == name })?.kind == "herdr",
            let script = herdrAttachScript(session: name)
        else { return }
        // shortcut: opens a new window even if one is already attached; Herdr has no "who is attached" query we use.
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("alena-attach-\(name).command")
        do {
            try script.write(to: file, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: file.path)
            NSWorkspace.shared.open(file)
        } catch {
            NSLog("Alena could not open a terminal: \(error.localizedDescription)")
        }
    }
}
