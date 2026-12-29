#if os(macOS)
import Foundation
import SwiftUI

public enum ConnectionState: Equatable, Sendable {
    case connecting, online, offline(String)
}

/// Single source of view state. It holds only what the daemon returned; a write
/// becomes visible when the daemon confirms it.
@MainActor
public final class AppStore: ObservableObject {
    @Published public private(set) var connection = ConnectionState.connecting
    @Published public private(set) var workspaces: [Workspace] = []
    @Published public private(set) var today = TaskList(items: [], completed: 0, total: 0, localDate: nil)
    @Published public private(set) var agents: [Agent] = []
    @Published public private(set) var approvals: [ApprovalSummary] = []
    @Published public private(set) var runs: [Run] = []
    @Published public private(set) var proposals: [Proposal] = []
    @Published public private(set) var waitingChats: [WaitingChat] = []
    @Published public private(set) var widgets: [WidgetInstance] = []
    @Published public private(set) var focus: FocusSession?
    @Published public private(set) var focusObserved = Date()
    @Published public private(set) var settings: [String: Any] = [:]
    /// Bumped after every refresh so detail views reload.
    @Published public private(set) var revision = 0
    @Published public var errorMessage: String?
    @Published public private(set) var demo = false

    public private(set) var directory: URL
    private var rpc: RPCConnection
    private var watcher: Task<Void, Never>?
    private var pending: Task<Void, Never>?

    public init() {
        directory = DaemonControl.dataDirectory(demo: false)
        rpc = RPCConnection(directory: directory)
    }

    public var pendingApprovals: [ApprovalSummary] { approvals.filter { $0.status == "pending" } }
    public var runsToReview: [Run] { runs.filter { $0.taskStatus == "awaiting_review" && $0.state == "reported" } }
    public var inbox: Workspace? { workspaces.first { $0.mode == "inbox" } }
    public func flag(_ key: String, default value: Bool = false) -> Bool { settings[key] as? Bool ?? value }
    public func string(_ key: String) -> String? { settings[key] as? String }

    public func start() {
        watcher?.cancel()
        let rpc = self.rpc
        watcher = Task { [weak self] in
            var delay = 0.3
            var launched = false
            while !Task.isCancelled {
                do {
                    let snapshot = try await rpc.call("snapshot.get")
                    let seq = (try JSONSerialization.jsonObject(with: snapshot) as? [String: Any])?["seq"] as? Int ?? 0
                    await self?.refresh()
                    delay = 0.3
                    launched = false
                    let events = RPCConnection(directory: rpc.directory)
                    try await events.watch(after: seq) { Task { @MainActor in self?.scheduleRefresh() } }
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    self.connection = .offline(error.localizedDescription)
                    if !launched {
                        launched = true
                        try? DaemonControl.start(directory: self.directory)
                    }
                }
                try? await Task.sleep(for: .seconds(delay))
                delay = min(delay * 2, 10)
            }
        }
    }

    /// Demo data lives in its own directory and daemon, never in the real database.
    public func setDemo(_ on: Bool) {
        watcher?.cancel()
        rpc.close()
        demo = on
        directory = DaemonControl.dataDirectory(demo: on)
        rpc = RPCConnection(directory: directory)
        workspaces = []
        today = TaskList(items: [], completed: 0, total: 0, localDate: nil)
        connection = .connecting
        start()
    }

    public func scheduleRefresh() {
        pending?.cancel()
        pending = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(200))
            if !Task.isCancelled { await self?.refresh() }
        }
    }

    public func fetch<T: Decodable>(_ type: T.Type, _ method: String, _ params: [String: Any] = [:]) async -> T? {
        do {
            return try decode(T.self, from: try await rpc.call(method, params))
        } catch {
            report(error)
            return nil
        }
    }

    public func raw(_ method: String, _ params: [String: Any] = [:]) async -> [String: Any]? {
        do {
            return try JSONSerialization.jsonObject(with: try await rpc.call(method, params)) as? [String: Any]
        } catch {
            report(error)
            return nil
        }
    }

    /// A background poll: a failure is shown by the empty result, not by an error banner.
    public func peek(_ method: String, _ params: [String: Any]) async -> [String: Any]? {
        guard let data = try? await rpc.call(method, params) else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }

    /// The reply as it came, for one too big to read on the main thread. The caller shows the error.
    public func data(_ method: String, _ params: [String: Any]) async throws -> Data {
        try await rpc.call(method, params)
    }

    /// Returns true only after the daemon acknowledged the write.
    @discardableResult
    public func send(_ method: String, _ params: [String: Any] = [:]) async -> Bool {
        // An old failure must not look like the result of this write.
        errorMessage = nil
        let ok = await raw(method, params) != nil
        await refresh()
        return ok
    }

    private func report(_ error: Error) {
        if let rpcError = error as? RPCError, rpcError.code == "UNAVAILABLE" {
            connection = .offline(rpcError.message)
        } else {
            errorMessage = error.localizedDescription
        }
    }

    public func refresh() async {
        do {
            let rpc = self.rpc
            func load<T: Decodable>(_ type: T.Type, _ method: String, _ params: [String: Any] = [:]) async throws -> T {
                try decode(T.self, from: try await rpc.call(method, params))
            }
            workspaces = try await load(Page<Workspace>.self, "workspaces.list", ["limit": 200]).items
            today = try await load(TaskList.self, "tasks.list", ["view": "today", "limit": 200])
            agents = try await load(Page<Agent>.self, "agents.list").items
            approvals = try await load(Page<ApprovalSummary>.self, "approvals.list", ["limit": 100]).items
            runs = try await load(Page<Run>.self, "runs.list", ["limit": 100]).items
            proposals = try await load(Page<Proposal>.self, "runs.proposals.list").items
            waitingChats = await chatsWaiting()
            widgets = try await load(Page<WidgetInstance>.self, "widgets.list").items
            struct Focus: Decodable { let session: FocusSession? }
            focus = try await load(Focus.self, "focus.get").session
            focusObserved = Date()
            let values = try JSONSerialization.jsonObject(with: try await rpc.call("settings.get")) as? [String: Any]
            settings = values?["values"] as? [String: Any] ?? [:]
            connection = .online
            revision += 1
        } catch {
            report(error)
        }
    }

    /// shortcut: one call per project folder; ask the daemon for all chats at once if projects reach dozens.
    private func chatsWaiting() async -> [WaitingChat] {
        var found: [WaitingChat] = []
        for w in workspaces where w.localPath?.isEmpty == false {
            let chats = await peek("chat.list", ["workspace_id": w.id])?["items"] as? [[String: Any]] ?? []
            found += chats.filter { $0["waiting"] as? Bool == true }.compactMap { chat in
                (chat["id"] as? String).map { WaitingChat(id: $0, workspaceId: w.id, updatedAt: chat["updated_at"] as? String ?? "") }
            }
        }
        return found
    }

    // MARK: Actions

    public func toggle(_ task: TaskItem) async {
        await send(task.isDone ? "tasks.reopen" : "tasks.complete", ["task_id": task.id, "expected_version": task.version])
    }

    @discardableResult
    public func addTask(_ title: String, workspace: String?, today planToday: Bool, kind: String = "manual") async -> Bool {
        guard let workspace = workspace ?? inbox?.id, !title.trimmingCharacters(in: .whitespaces).isEmpty else { return false }
        var params: [String: Any] = ["workspace_id": workspace, "title": title, "kind": kind]
        if planToday, let date = today.localDate { params["plan_date"] = date }
        return await send("tasks.create", params)
    }

    public func seedDemo() async {
        guard demo, inbox != nil, today.items.isEmpty else { return }
        for (name, mode) in [("TicketHub", "project"), ("Asterion", "project"), ("Personal", "personal")] {
            await send("workspaces.create", ["name": name, "mode": mode])
        }
        func id(_ name: String) -> String? { workspaces.first { $0.name == name }?.id }
        guard let date = today.localDate, let hub = id("TicketHub"), let asterion = id("Asterion"), let personal = id("Personal") else { return }
        await send("tasks.create", ["workspace_id": personal, "title": "Review catatan kemarin", "plan_date": date])
        await send("tasks.create", ["workspace_id": hub, "title": "Integrasi AI Tools", "plan_date": date, "priority": "high", "kind": "delegated"])
        await send("tasks.create", ["workspace_id": asterion, "title": "Review strategi XAUUSD", "plan_date": date])
        if let note = today.items.first(where: { $0.title == "Review catatan kemarin" }) { await toggle(note) }
    }
}
#endif
