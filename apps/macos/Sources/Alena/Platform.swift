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
    var open: (() -> Void)?

    /// Clicks are delivered only if the delegate is set at launch.
    func activate(open: @escaping () -> Void) {
        self.open = open
        if available { UNUserNotificationCenter.current().delegate = self }
    }

    func requestPermission() async -> Bool {
        guard available else { return false }
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        return (try? await center.requestAuthorization(options: [.alert, .sound])) ?? false
    }

    /// Generic text only: nothing sensitive reaches the lock screen.
    func attention(_ approvals: [ApprovalSummary], enabled: Bool, quiet: Bool) {
        // Requests arriving in quiet hours stay unseen and are announced when the hours end.
        if quiet { return }
        let fresh = approvals.filter { !seen.contains($0.id) }
        seen.formUnion(fresh.map(\.id))
        guard available, enabled else { return }
        for approval in fresh {
            let content = UNMutableNotificationContent()
            content.title = "Alena"
            content.body = L("A decision is waiting for you.", "Ada keputusan yang menunggu Anda.")
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: approval.id, content: content, trigger: nil))
        }
    }

    nonisolated func userNotificationCenter(_: UNUserNotificationCenter, didReceive _: UNNotificationResponse) async {
        await MainActor.run { open?() }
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
