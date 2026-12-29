import Foundation

/// The phone's talk with the assistant on the Mac. A message is sent once; only reading is repeated.
@MainActor public final class PhoneTalk: ObservableObject {
    public struct Exchange: Identifiable, Equatable {
        public enum State: Equatable { case sending, waiting, answered, failed(String) }
        public let id = UUID()
        public let said: String
        public internal(set) var answer = ""
        /// The pieces to read aloud so far, and the quiet after each in milliseconds.
        public internal(set) var segments: [String] = []
        public internal(set) var pauses: [Int] = []
        /// What the assistant is looking at.
        public internal(set) var step: AssistantStep?
        public internal(set) var state = State.sending
    }

    @Published public private(set) var exchanges: [Exchange] = []
    /// The message box. A message the Mac did not confirm comes back here.
    @Published public var draft = ""

    public typealias Call = @Sendable (_ method: String, _ params: [String: Any]) async throws -> Data
    private let call: Call
    private let every: Duration
    private let patience: Duration
    private var conversation: String?
    /// Raised by `restart`, so late answers of an earlier conversation change nothing.
    private var epoch = 0
    private var last: Task<Void, Never>?

    public init(every: Duration = .milliseconds(250), patience: Duration = .seconds(180), call: @escaping Call) {
        (self.every, self.patience, self.call) = (every, patience, call)
    }

    public func exchange(_ id: UUID) -> Exchange? { exchanges.first { $0.id == id } }

    /// Starts a new conversation, for another project.
    public func restart() {
        epoch += 1
        (conversation, exchanges, last) = (nil, [], nil)
    }

    /// Text for the owner to check, after what is already in the box.
    public func keep(_ text: String) { draft = draft.isEmpty ? text : draft + " " + text }

    @discardableResult
    public func send(_ text: String, in workspace: String) -> UUID {
        let exchange = Exchange(said: text)
        exchanges.append(exchange)
        let (before, mine) = (last, epoch)
        // One after another: the first answer from the Mac names the conversation for the next message.
        last = Task {
            await before?.value
            await deliver(exchange, workspace, mine)
        }
        return exchange.id
    }

    private func deliver(_ exchange: Exchange, _ workspace: String, _ mine: Int) async {
        guard mine == epoch else { return }
        var params: [String: Any] = ["workspace_id": workspace, "message": exchange.said]
        if let conversation { params["conversation_id"] = conversation }
        struct Sent: Decodable {
            let id: String
            let conversationId: String
        }
        do {
            let sent = try decode(Sent.self, from: try await call("assistant.message", params))
            guard mine == epoch else { return }
            conversation = sent.conversationId
            change(exchange.id) { $0.state = .waiting }
            Task { await follow(exchange.id, sent.id, mine) }
        } catch {
            guard mine == epoch else { return }
            change(exchange.id) { $0.state = .failed(error.localizedDescription) }
            keep(exchange.said)
        }
    }

    private func follow(_ id: UUID, _ message: String, _ mine: Int) async {
        var began = ContinuousClock.now
        var problem = "No answer yet. Check the assistant on the Mac."
        while mine == epoch, ContinuousClock.now - began < patience {
            try? await Task.sleep(for: every)
            do {
                let news = try decode(PhoneReply.self, from: try await call("phone.reply", ["message_id": message]))
                guard mine == epoch else { return }
                let failed = news.reply == nil && ["failed", "unknown"].contains(news.status)
                let before = exchange(id)
                change(id) {
                    $0.step = news.step
                    $0.answer = news.reply ?? news.partial ?? $0.answer
                    $0.segments = news.segments ?? news.reply.map { [$0] } ?? []
                    $0.pauses = news.pauses ?? []
                    if news.reply != nil { $0.state = .answered }
                    if failed { $0.state = .failed(news.error ?? "The assistant could not answer. The reason is on the Mac.") }
                }
                if news.reply != nil || failed { return }
                // A long look through a project is not a missing answer.
                if exchange(id) != before { began = .now }
            } catch let error as RPCError where error.code == "UNAVAILABLE" {
                // The network of a phone comes and goes.
                problem = error.localizedDescription
            } catch {
                problem = error.localizedDescription
                break
            }
        }
        guard mine == epoch else { return }
        change(id) { $0.state = .failed(problem) }
    }

    private func change(_ id: UUID, _ work: (inout Exchange) -> Void) {
        guard let at = exchanges.firstIndex(where: { $0.id == id }) else { return }
        var next = exchanges[at]
        work(&next)
        if next != exchanges[at] { exchanges[at] = next }
    }
}
