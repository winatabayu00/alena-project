import XCTest

@testable import AlenaKit

/// Stands in for the Mac: answers in the order they were prepared, and remembers what it was asked.
private actor FakeMac {
    private var replies: [String: [Result<String, RPCError>]]
    private(set) var asked: [(method: String, conversation: String?, message: String?)] = []

    init(_ replies: [String: [Result<String, RPCError>]]) { self.replies = replies }

    func answer(_ method: String, _ conversation: String?, _ message: String?) async throws -> Data {
        asked.append((method, conversation, message))
        // Slow enough for a second message to overtake the first, if it could.
        try? await Task.sleep(for: .milliseconds(20))
        guard var list = replies[method], !list.isEmpty else { throw RPCError(code: "TEST", message: "nothing prepared") }
        let next = list.count > 1 ? list.removeFirst() : list[0]
        replies[method] = list
        return Data(try next.get().utf8)
    }
}

@MainActor final class PhoneTalkTests: XCTestCase {
    private let sent = #"{"id":"m","conversation_id":"c"}"#
    private let final = #"{"status":"sent","conversation_id":"c","reply":"Sudah **dicatat**.","partial":null,"segments":["Sudah dicatat."],"pauses":[200],"final":true}"#
    private let gone = Result<String, RPCError>.failure(RPCError(code: "UNAVAILABLE", message: "no network"))

    private func talk(_ mac: FakeMac, patience: Duration = .seconds(5)) -> PhoneTalk {
        PhoneTalk(every: .milliseconds(5), patience: patience) { method, params in
            try await mac.answer(method, params["conversation_id"] as? String, params["message"] as? String)
        }
    }

    private func until(_ what: String, _ test: () -> Bool) async {
        for _ in 0..<400 where !test() { try? await Task.sleep(for: .milliseconds(5)) }
        XCTAssertTrue(test(), what)
    }

    func testAnAnswerGrowsAndSurvivesALostConnection() async {
        let partial = #"{"status":"claimed","conversation_id":"c","reply":null,"partial":"Sudah","segments":[],"pauses":[],"final":false}"#
        let mac = FakeMac(["assistant.message": [.success(sent)], "phone.reply": [.success(partial), gone, .success(final)]])
        let talk = talk(mac)
        let id = talk.send("Catat", in: "w")
        await until("partial") { talk.exchange(id)?.answer == "Sudah" }
        await until("answered") { talk.exchange(id)?.state == .answered }
        XCTAssertEqual(talk.exchange(id)?.segments, ["Sudah dicatat."])
        XCTAssertEqual(talk.exchange(id)?.pauses, [200])
        XCTAssertEqual(talk.draft, "")
    }

    func testMessagesGoInOrderIntoOneConversation() async {
        let mac = FakeMac(["assistant.message": [.success(sent)], "phone.reply": [.success(final)]])
        let talk = talk(mac)
        talk.send("satu", in: "w")
        talk.send("dua", in: "w")
        await until("both answered") { talk.exchanges.allSatisfy { $0.state == .answered } }
        let messages = await mac.asked.filter { $0.method == "assistant.message" }
        XCTAssertEqual(messages.map(\.message), ["satu", "dua"])
        XCTAssertEqual(messages.map(\.conversation), [nil, "c"])
    }

    func testAMessageThatWasNotConfirmedIsKeptAndNeverSentAgain() async {
        let mac = FakeMac(["assistant.message": [gone]])
        let talk = talk(mac)
        talk.draft = "tadi"
        let id = talk.send("Catat", in: "w")
        await until("failed") { talk.exchange(id)?.state == .failed("no network") }
        XCTAssertEqual(talk.draft, "tadi Catat")
        try? await Task.sleep(for: .milliseconds(100))
        let count = await mac.asked.count
        XCTAssertEqual(count, 1)
    }

    func testWaitingEndsAndARefusalEndsItAtOnce() async {
        let waiting = #"{"status":"queued","conversation_id":"c","reply":null}"#
        let slow = talk(FakeMac(["assistant.message": [.success(sent)], "phone.reply": [.success(waiting)]]), patience: .milliseconds(100))
        let first = slow.send("a", in: "w")
        await until("gives up") { if case .failed = slow.exchange(first)?.state { true } else { false } }

        let refused = Result<String, RPCError>.failure(RPCError(code: "AUTH_REQUIRED", message: "refused"))
        let cut = talk(FakeMac(["assistant.message": [.success(sent)], "phone.reply": [refused]]))
        let second = cut.send("b", in: "w")
        await until("refused") { cut.exchange(second)?.state == .failed("refused") }
    }

    func testTheReasonForNoAnswerIsShown() async {
        let failed = #"{"status":"failed","conversation_id":"c","reply":null,"error":"Sign in again."}"#
        let talk = talk(FakeMac(["assistant.message": [.success(sent)], "phone.reply": [.success(failed)]]))
        let id = talk.send("a", in: "w")
        await until("failed") { talk.exchange(id)?.state == .failed("Sign in again.") }
    }

    func testAnotherProjectStartsAFreshConversation() async {
        let mac = FakeMac(["assistant.message": [.success(sent)], "phone.reply": [.success(final)]])
        let talk = talk(mac)
        talk.send("lama", in: "w")
        talk.restart()
        XCTAssertTrue(talk.exchanges.isEmpty)
        talk.send("baru", in: "x")
        await until("answered") { talk.exchanges.last?.state == .answered }
        XCTAssertEqual(talk.exchanges.map(\.said), ["baru"])
        let conversations = await mac.asked.filter { $0.message == "baru" }.map(\.conversation)
        XCTAssertEqual(conversations, [nil])
    }
}
