import Foundation

public struct Page<T: Decodable & Sendable>: Decodable, Sendable { public let items: [T] }

public struct Workspace: Decodable, Identifiable, Hashable, Sendable {
    public let id: String
    public let name: String
    public let mode: String
    public let timezone: String
    public let version: Int
    public let openCount: Int?
    public let localPath: String?
}

public struct TaskItem: Decodable, Identifiable, Hashable, Sendable {
    public let id: String
    public let workspaceId: String
    public let title: String
    public let description: String
    public let kind: String
    public let status: String
    public let waitingReason: String?
    public let priority: String
    public let dueAt: String?
    public let planDate: String?
    public let dueDate: String?
    public let version: Int
    public let workspaceName: String?
    public let overdue: Int?
    public let subtaskCount: Int?
    public let subtaskDone: Int?
    public var isDone: Bool { status == "completed" }
    public var isManual: Bool { kind == "manual" }
}

public struct TaskList: Decodable, Sendable {
    public let items: [TaskItem]
    public let completed: Int?
    public let total: Int?
    public let localDate: String?
    public let nextCursor: String?
    public init(items: [TaskItem], completed: Int?, total: Int?, localDate: String?) {
        (self.items, self.completed, self.total, self.localDate, nextCursor) = (items, completed, total, localDate, nil)
    }
}

public struct Subtask: Decodable, Identifiable, Sendable {
    public let id: String
    public let title: String
    public let checked: Int
    public let version: Int
}

public struct Run: Decodable, Identifiable, Sendable {
    public let id: String
    public let taskId: String
    public let state: String
    public let version: Int
    public let taskTitle: String?
    public let agentName: String?
    public let agentSessionId: String?
    public let deliveryState: String?
    public let latestReportId: String?
    public let failureReason: String?
    public let taskStatus: String?
    public let taskVersion: Int?
    public let createdAt: String
}

public struct TaskComment: Decodable, Identifiable, Sendable {
    public let id: String
    public let author: String
    public let body: String
    public let createdAt: String
}

public struct TaskDetail: Decodable, Sendable {
    public let id: String
    public let subtasks: [Subtask]
    public let runs: [Run]
    public let comments: [TaskComment]
}

public struct Report: Decodable, Identifiable, Sendable {
    public let id: String
    public let seq: Int
    public let kind: String
    public let outcome: String?
    public let summary: String
    public let limitations: [String]
    public let evidence: Evidence
}

public struct Evidence: Decodable, Sendable {
    public struct Test: Decodable, Sendable {
        public let name: String?
        public let command: String?
        public let status: String?
    }
    public let tests: [Test]?
    public let changedPaths: [String]?
    public let prUrl: String?
}

public struct RunDetail: Decodable, Sendable {
    public let id: String
    public let state: String
    public let reports: [Report]
    public struct Review: Decodable, Sendable {
        public let runId: String
        public let decision: String
        public let notes: String?
        public let overrideReason: String?
        public let reviewedAt: String
    }
    public let reviews: [Review]?
}

public struct Agent: Decodable, Identifiable, Hashable, Sendable {
    public let id: String
    public let provider: String
    public let displayName: String
    public let observedState: String
    public let observedAt: String
    public let connectionStatus: String
    public let connectionName: String
    public let workspaceId: String?
    public let fresh: Bool
    public let targetFingerprint: String
    public let connectionId: String?
    public struct Capabilities: Decodable, Hashable, Sendable { public let externalWorkspaceId: String? }
    public let capabilities: Capabilities?
}

/// A Claude chat that stopped to ask the owner; it is refused after 10 minutes without an answer.
public struct WaitingChat: Identifiable, Equatable, Sendable {
    public let id: String
    public let workspaceId: String
    public let updatedAt: String
    public init(id: String, workspaceId: String, updatedAt: String) {
        (self.id, self.workspaceId, self.updatedAt) = (id, workspaceId, updatedAt)
    }
}

public struct Runtime: Decodable, Identifiable, Sendable {
    public let id: String
    public let kind: String
    public let name: String
    public let status: String
    public let protocolVersion: String?
}

public struct Endpoint: Decodable, Identifiable, Sendable {
    public let kind: String
    public let name: String
    public let endpoint: String
    public var id: String { endpoint }
}

public struct RuntimeLink: Decodable, Identifiable, Sendable {
    public let id: String
    public let connectionId: String
    public let externalWorkspaceId: String
}

public struct ApprovalSummary: Decodable, Identifiable, Sendable {
    public let id: String
    public let kind: String
    public let risk: String
    public let question: String
    public let status: String
    public let expiresAt: String
    public let canDirectRespond: Int
    public let taskTitle: String?
    public let workspaceId: String?
    public let workspaceName: String?
    public let agentName: String?
    public let agentSessionId: String?
    public let decision: String?
    public let deliveryState: String?
}

public struct ApprovalDetail: Decodable, Identifiable, Sendable {
    public let agentSessionId: String?
    public struct Option: Decodable, Identifiable, Sendable {
        public let id: String
        public let label: String
        public let meaning: String
    }
    public let id: String
    public let kind: String
    public let risk: String
    public let question: String
    public let status: String
    public let version: Int
    public let options: [Option]
    public let requestFingerprint: String
    public let targetFingerprint: String
    public let expiresAt: String
    public let canDirectRespond: Int
    public let source: String
    public let workspaceName: String?
    public let agentName: String?
    public let taskTitle: String?
    public let runId: String?
    public let externalPaneId: String?
    public let createdAt: String?
    public struct Outcome: Decodable, Sendable {
        public let decision: String
        public let optionId: String?
        public let decidedAt: String?
        public let deliveryState: String?
    }
    public let decision: Outcome?
}

public struct Conversation: Decodable, Identifiable, Sendable {
    public let id: String
    public let workspaceId: String?
    public let mode: String
    public let title: String
}

public struct Message: Decodable, Identifiable, Sendable {
    public let id: String
    public let senderKind: String
    public let content: String
    public let status: String
    /// Why it failed, or why the outcome is unknown.
    public let error: String?
    /// What the assistant did while answering this owner message.
    public let steps: [AssistantStep]?
    /// The reply being written, while this owner message is being answered.
    public let partial: String?
}

public struct AssistantStep: Decodable, Hashable, Sendable {
    public let tool: String
    public let target: String

    public init(tool: String, target: String) {
        (self.tool, self.target) = (tool, target)
    }
}

public struct ConversationDetail: Decodable, Sendable { public let messages: [Message] }

public struct Proposal: Decodable, Identifiable, Sendable {
    public let id: String
    public let taskId: String
    public let taskTitle: String
    public let agentSessionId: String
    public let prompt: String
    public let taskVersion: Int
}

public struct Note: Decodable, Identifiable, Sendable {
    public let id: String
    public let workspaceId: String
    public let title: String
    public let body: String
    public let kind: String
    public let version: Int
    public let convertedTaskId: String?
}

public struct TaskTemplate: Decodable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let title: String
}

public struct TimeBlock: Decodable, Identifiable, Sendable {
    public let id: String
    public let workspaceId: String
    public let title: String
    public let startAt: String
    public let endAt: String
}

public struct FocusSession: Decodable, Sendable {
    public let id: String
    public let state: String
    public let elapsedMs: Int
    public let taskTitle: String?
}

public struct MemoryFact: Decodable, Identifiable, Sendable {
    public let id: String
    public let content: String
}

public struct DayStat: Decodable, Identifiable, Sendable {
    public let date: String
    public let completed: Int
    public let focusMs: Int?
    public var id: String { date }
}

public struct WidgetFrame: Codable, Sendable {
    public var x: Double
    public var y: Double
    public var w: Double
    public var h: Double
    public init(x: Double, y: Double, w: Double, h: Double) {
        self.x = x
        self.y = y
        self.w = w
        self.h = h
    }
}

public struct WidgetInstance: Decodable, Identifiable, Sendable {
    public let id: String
    public let widgetType: String
    public let workspaceId: String?
    public var visible: Int
    public var locked: Int
    public var mode: String
    public let displayRef: String?
    public let layoutProfile: String?
    public var frame: WidgetFrame
    public let version: Int
}

public struct GitStatus: Decodable, Sendable {
    public struct Commit: Decodable, Identifiable, Sendable {
        public let hash: String
        public let author: String
        public let at: String
        public let subject: String
        public var id: String { hash }
    }
    public let branch: String
    public let changedFiles: Int
    public let commits: [Commit]
    public let pullRequests: PullRequests?

    public struct Pull: Decodable, Identifiable, Sendable {
        public let number: Int
        public let title: String
        public let state: String
        public var id: Int { number }
    }
    /// A list, or `{"error": …}` when `gh` could not answer.
    public struct PullRequests: Decodable, Sendable {
        public let items: [Pull]
        public init(from decoder: Decoder) throws {
            items = (try? decoder.singleValueContainer().decode([Pull].self)) ?? []
        }
    }
}

public struct Attachment: Decodable, Identifiable, Sendable {
    public let id: String
    public let displayName: String
    public let byteSize: Int
    public let path: String
}

public struct AutomationRule: Decodable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let workspaceId: String
    public let triggerEvent: String
    public let enabled: Int
    public let lastError: String?
    public let version: Int?
}

/// Fields of every kind behind the Tools menu; each kind fills its own.
public struct ToolData: Decodable, Sendable {
    public let title: String?
    public let target: String?
    public let name: String?
    public let goal: Double?
    public let actual: Double?
    public let unit: String?
    public let colors: [String]?
}

public struct ToolItem: Decodable, Identifiable, Sendable {
    public let id: String
    public let workspaceId: String?
    public let data: ToolData
    public let version: Int
}

public struct McpServer: Decodable, Identifiable, Sendable {
    public let client: String
    public let name: String
    public let transport: String
    public let command: String?
    public let args: [String]
    public let url: String?
    public let envKeys: [String]
    public let headerKeys: [String]
    public var id: String { "\(client)/\(name)" }
}

public struct McpList: Decodable, Sendable {
    public let items: [McpServer]
    public let problems: [String]
}

public struct McpPreview: Decodable, Sendable {
    public let command: String
    public let file: String
}

/// What the daemon said about a message sent from the phone.
public struct PhoneReply: Decodable, Sendable {
    public let status: String
    public let conversationId: String
    public let reply: String?
    /// Why there is no answer, in one sentence.
    public let error: String?
    /// The last thing the assistant looked at.
    public let step: AssistantStep?
    /// The answer so far, while it is being written.
    public let partial: String?
    /// What to read aloud, and the quiet after each piece in milliseconds. Absent on an older Mac.
    public let segments: [String]?
    public let pauses: [Int]?
    /// What the assistant wrote for Claude, for the owner to send with a tap.
    public let plan: String?
}

/// What a talk can use on the Mac.
public struct PhoneCall: Decodable, Sendable {
    public let hear: Bool
    public let say: Bool
    public let work: Bool
}

/// How far Claude is with a plan sent from the phone.
public struct PhoneWork: Decodable, Equatable, Sendable {
    /// `running`, `waiting` (for a permission on the Mac), `done`, `failed` or `stopped`.
    public let state: String
    public let error: String?
    public let waitingFor: [String]
    public let steps: [String]
    /// Uncommitted changes of the project, as `git status` lists them.
    public let files: [String]
    public let filesTotal: Int
    public let text: String?

    public var active: Bool { ["running", "waiting"].contains(state) }
}

public struct PhoneStatus: Decodable, Sendable {
    public struct Device: Decodable, Identifiable, Sendable {
        public let id: String
        public let name: String
        public let createdAt: String
        public let lastSeenAt: String?
    }
    public let enabled: Bool
    /// Questions from the phone may read the project files the owner allowed.
    public let repo: Bool?
    /// A tap on the phone may send the assistant's plan to Claude.
    public let work: Bool?
    public let port: Int
    public let addresses: [String]
    public let devices: [Device]
}

public struct PhonePairing: Decodable, Sendable {
    public let code: String
    public let host: String
    public let port: Int
    public let seconds: Int
}
