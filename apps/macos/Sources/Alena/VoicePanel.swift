import AlenaKit
import SwiftUI

/// Voice mode on the assistant screen: what is said becomes a message, the answer is read out.
@available(macOS 26, *)
struct VoicePanel: View {
    @EnvironmentObject var store: AppStore
    let messages: [Message]
    var conversation = ""
    /// News about the Claude chat, read out as it arrives.
    var report = ""
    var startNow = false
    /// Cancels a message that has not been answered yet; false when it was too late.
    let cancel: (String) async -> Bool
    let send: (String) -> Void
    /// Push-to-talk text, for the owner to check and send.
    let draft: (String) -> Void

    @StateObject private var voice = VoiceSession()
    /// The messages as they are now, for a sentence that finishes later.
    @StateObject private var latest = Box<[Message]>([])
    /// The loaded turn model, kept between sessions.
    @StateObject private var smartTurn = Box<SmartTurn?>(nil)

    var body: some View {
        VoiceBar(voice: voice)
            .onChange(of: messages.map { "\($0.id) \($0.status) \($0.steps?.count ?? 0) \($0.partial != nil)" }, initial: true) { latest.v = messages }
            // Another conversation: what is being said belongs to the old one. A first message only
            // gives this one its id.
            .onChange(of: conversation) { old, _ in if !old.isEmpty { voice.stop() } }
            .onChange(of: voice.state) {
                bind()
                // Loading the voice takes most of a second, so it starts before the first answer.
                if voice.state == .listening { Task { _ = await store.peek("voice.warm", [:]) } }
            }
            .task(id: "\(store.revision) \(voice.state == .listening)") { await configure() }
            .onChange(of: report) { say([report]) }
            .onDisappear { voice.stop() }
            // Settings first: how a turn ends is fixed when the session starts.
            .task { if startNow { await configure(); await voice.start() } }
    }

    private func configure() async {
        let settings = await VoiceSettings.load(store)
        // A change of how turns end applies from the next session, never mid-turn.
        if voice.state != .listening {
            voice.mode = settings?.autoSubmit == true ? .handsFree : settings?.mode == "review" ? .review : .pushToTalk
            voice.tuning = TurnTuning(settings?.interaction["turn_tuning"] as? [String: Any])
            voice.longest = (settings?.config["resources"] as? [String: Any])?["max_utterance_seconds"] as? Int ?? 30
        }
        voice.bargeIn = settings?.bargeIn == true
        if settings?.smartTurn == true {
            let models = await store.peek("voice.models.list", [:])?["items"] as? [[String: Any]] ?? []
            let path = models.first { $0["kind"] as? String == "turn" }?["path"] as? String
            if let path, smartTurn.v?.path != path { smartTurn.v = await Task.detached { SmartTurn(path: path) }.value }
            if path == nil { smartTurn.v = nil }
        } else {
            smartTurn.v = nil
        }
        // Without the model the pause alone ends a turn.
        voice.turns = smartTurn.v
        bind()
    }

    private func bind() {
        voice.onUtterance = { sentence, send_ in
            guard send_ else { return draft(sentence) }
            Task {
                var said = sentence
                // Talking again before anything was answered or done: both sentences go as one question.
                // Once the assistant has begun, asking again could repeat what it already did.
                if let waiting = latest.v.last, waiting.senderKind == "owner", ["queued", "claimed"].contains(waiting.status),
                   waiting.steps?.isEmpty != false, waiting.partial == nil, await cancel(waiting.id) {
                    said = waiting.content + " " + sentence
                }
                send(said)
            }
        }
    }

    /// News is said only while voice mode is listening. Answers are read by `ReadAloud.follow`.
    private func say(_ segments: [String]) {
        let segments = segments.filter { !$0.isEmpty }
        guard voice.state == .listening, !segments.isEmpty else { return }
        ReadAloud.shared.say(store, segments)
    }
}
