import AVFoundation
import AlenaKit
import SwiftUI

// Speech that comes from the daemon of this Mac. The iPhone app shares the other voice files, not this one.

extension VoiceSettings {
    @MainActor static func load(_ store: AppStore) async -> VoiceSettings? {
        guard let out = await store.peek("voice.settings.get", [:]),
              let config = out["config"] as? [String: Any], let revision = out["revision"] as? Int else { return nil }
        return VoiceSettings(config: config, revision: revision)
    }
}

extension SpeechBackend {
    static func daemon(_ store: AppStore) -> SpeechBackend {
        SpeechBackend(settings: { await VoiceSettings.load(store) }, synthesize: { text, utterance in
            let data = try await store.data("voice.synthesize", ["text": text, "utterance_id": utterance, "request_id": UUID().uuidString])
            return try await Task.detached { Decoded(buffer: try decodeSpeech(data)) }.value.buffer
        }, cancel: { utterance in
            Task { _ = await store.peek("voice.cancel", ["utterance_id": utterance]) }
        })
    }

    /// Handed over once and never touched by the task that made it.
    private struct Decoded: @unchecked Sendable { let buffer: AVAudioPCMBuffer }
}

extension ReadAloud {
    func read(_ store: AppStore, conversation: String, message: String) {
        start(.daemon(store), message, in: conversation, once {
            spokenPieces(await store.raw("voice.speak", ["conversation_id": conversation, "message_id": message]))
        })
    }

    func preview(_ store: AppStore, _ text: String) { say(store, [text], as: "preview") }

    func say(_ store: AppStore, _ segments: [String], as name: String = "voice") {
        let segments = segments.flatMap { pieces($0) }.map { SpokenPiece(text: $0) }
        guard !segments.isEmpty else { return stop() }
        start(.daemon(store), name, once { segments })
    }

    /// Reads the answer to one message the owner just sent, piece by piece as it is written. This is
    /// the only way an answer is read by itself, typed or spoken, so it is never read twice.
    /// `announcing`: voice mode also hears about steps and failures.
    func follow(_ store: AppStore, conversation: String, question: String, announcing: Bool) {
        let feed = Box(SpeechFeed())
        let done = Box(false)
        let polled = Box(false)
        let steps = Box(0)
        let announced = Box(ContinuousClock.now)
        let began = ContinuousClock.now
        func first(_ next: [SpokenPiece], _ traced: Box<Bool>) -> [SpokenPiece] {
            if !next.isEmpty, !traced.v {
                traced.v = true
                VoiceTrace.note("first_text", since: began)
            }
            return next
        }
        let traced = Box(false)
        start(.daemon(store), question, in: conversation) { [weak self] in
            guard !done.v else { return nil }
            if polled.v { try? await Task.sleep(for: .milliseconds(300)) }
            polled.v = true
            let ask = ["conversation_id": conversation, "message_id": question]
            if let out = await store.peek("voice.speak", ask), out["final"] as? Bool == false {
                return first(feed.v.take(spokenPieces(out)), traced)
            }
            guard let messages = await store.fetch(ConversationDetail.self, "conversations.get", ["conversation_id": conversation])?.messages,
                  let at = messages.firstIndex(where: { $0.id == question }) else {
                done.v = true
                return []
            }
            if let reply = messages.dropFirst(at + 1).first(where: { $0.senderKind != "owner" }) {
                done.v = true
                let out = await store.raw("voice.speak", ["conversation_id": conversation, "message_id": reply.id])
                return first(feed.v.take(spokenPieces(out)), traced)
            }
            let asked = messages[at]
            if !["queued", "claimed"].contains(asked.status) {
                done.v = true
                // The reason stays on screen: it can hold technical detail.
                return announcing && asked.error != nil
                    ? [SpokenPiece(text: L("That failed. The reason is on screen.", "Gagal. Alasannya ada di layar."))] : []
            }
            // A step is only worth hearing in silence, and not every one of a quick series.
            let count = asked.steps?.count ?? 0
            if announcing, count > steps.v, self?.audible == false, let step = asked.steps?.last,
               steps.v == 0 || ContinuousClock.now - announced.v > .seconds(4) {
                (steps.v, announced.v) = (count, ContinuousClock.now)
                // Only the file name is said; the full path stays on screen.
                let target = String(step.target.split(separator: "/").last ?? "")
                return [SpokenPiece(text: describe(AssistantStep(tool: step.tool, target: target)))]
            }
            return []
        }
    }
}
