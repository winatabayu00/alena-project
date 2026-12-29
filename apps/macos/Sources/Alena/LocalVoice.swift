import AVFoundation
import AlenaKit
import AppKit
import SwiftUI

/// The owner's voice settings as the daemon holds them.
struct VoiceSettings {
    var config: [String: Any]
    var revision: Int

    var enabled: Bool { config["enabled"] as? Bool == true }
    var profile: [String: Any] { config["profile"] as? [String: Any] ?? [:] }
    var model: String? { profile["tts_model_id"] as? String }
    /// The local voice speaks; otherwise the built-in Apple voice does.
    var local: Bool { enabled && model != nil }
    var interaction: [String: Any] { config["interaction"] as? [String: Any] ?? [:] }
    var autoRead: Bool { interaction["auto_read"] as? Bool == true }
    var autoSubmit: Bool { interaction["handsfree_auto_submit"] as? Bool == true }
    var bargeIn: Bool { interaction["barge_in"] as? Bool == true }
    var smartTurn: Bool { interaction["smart_turn"] as? Bool == true }
    var mode: String { interaction["mic_mode"] as? String ?? "off" }
    var appleFallback: Bool { profile["apple_fallback"] as? Bool == true }
    /// The owner's speed, for either voice.
    var rate: Double { profile["rate"] as? Double ?? 1 }
    var pause: Int { profile["pause_ms"] as? Int ?? 180 }
    var bufferSeconds: Double { Double((config["resources"] as? [String: Any])?["max_audio_buffer_ms"] as? Int ?? 3000) / 1000 }

    @MainActor static func load(_ store: AppStore) async -> VoiceSettings? {
        guard let out = await store.peek("voice.settings.get", [:]),
              let config = out["config"] as? [String: Any], let revision = out["revision"] as? Int else { return nil }
        return VoiceSettings(config: config, revision: revision)
    }
}

/// One piece of speech and the quiet after it; nil is the owner's usual pause.
struct SpokenPiece: Equatable {
    let text: String
    var pause: Int?
}

func spokenPieces(_ out: [String: Any]?) -> [SpokenPiece] {
    let texts = out?["segments"] as? [String] ?? []
    let pauses = out?["pauses"] as? [Int] ?? []
    return texts.enumerated().map { SpokenPiece(text: $1, pause: pauses.indices.contains($0) ? pauses[$0] : nil) }
}

/// Turns the growing list of pieces of one answer into the pieces not said yet: in order, each once,
/// also when the model starts over after a tool or the final text differs from what was streamed.
struct SpeechFeed {
    private var said: [String] = []

    mutating func take(_ all: [SpokenPiece]) -> [SpokenPiece] {
        let same = zip(all, said).prefix { $0.text == $1 }.count
        guard same < all.count else { return [] }
        var before = Array(said.dropFirst(same))
        let next = all.dropFirst(same).filter { piece in
            guard let at = before.firstIndex(of: piece.text) else { return true }
            before.remove(at: at)
            return false
        }
        said = all.map(\.text)
        return next
    }
}

/// What `ReadAloud` needs from the daemon, so tests can stand in for it.
@MainActor struct SpeechBackend {
    var settings: () async -> VoiceSettings?
    /// One piece as samples. The id is the utterance's, for cancelling.
    var synthesize: (_ text: String, _ utterance: String) async throws -> AVAudioPCMBuffer
    /// Gives up what the utterance still has in work.
    var cancel: (_ utterance: String) -> Void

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

/// The reply of `voice.synthesize`, checked before anything is allocated for it.
func decodeSpeech(_ reply: Data) throws -> AVAudioPCMBuffer {
    guard let out = try JSONSerialization.jsonObject(with: reply) as? [String: Any],
          let rate = out["sample_rate"] as? Double, (8_000...48_000).contains(rate),
          // 4 MiB of samples is under 5.6 MB of base64: refuse more before decoding it.
          let encoded = out["pcm"] as? String, encoded.utf8.count <= 5_600_000,
          let data = Data(base64Encoded: encoded), data.count >= 2, data.count % 2 == 0, data.count <= PlayQueue.maxBytes,
          let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1),
          let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(data.count / 2))
    else { throw CocoaError(.coderInvalidValue) }
    buffer.frameLength = buffer.frameCapacity
    let samples = buffer.floatChannelData![0]
    data.withUnsafeBytes { raw in
        for i in 0..<data.count / 2 {
            samples[i] = Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768
        }
    }
    return buffer
}

/// Where samples go; an `AVAudioPlayerNode`, or a stand-in in tests.
@MainActor protocol SpeechOutput: AnyObject {
    func begin()
    func schedule(_ buffer: AVAudioPCMBuffer, played: @escaping @MainActor () -> Void)
    func halt()
}

extension AVAudioPlayerNode: SpeechOutput {
    @MainActor func begin() { play() }
    @MainActor func schedule(_ buffer: AVAudioPCMBuffer, played: @escaping @MainActor () -> Void) {
        scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { _ in Task { @MainActor in played() } }
    }
    @MainActor func halt() { stop() }
}

/// Counts what the player still holds, in seconds and bytes. Long pieces are handed over in slices, so
/// the queue never holds more than its limit; the rest of one piece (at most one reply of the
/// worker, 4 MiB) waits outside it.
@MainActor final class PlayQueue {
    /// The same ceiling as one reply of the voice worker.
    nonisolated static let maxBytes = 4 * 1024 * 1024
    nonisolated static let slice = 0.5
    private(set) var seconds = 0.0
    private(set) var bytes = 0

    static func size(_ buffer: AVAudioPCMBuffer) -> (seconds: Double, bytes: Int) {
        (Double(buffer.frameLength) / buffer.format.sampleRate,
         Int(buffer.frameLength) * Int(buffer.format.streamDescription.pointee.mBytesPerFrame))
    }

    func schedule(_ buffer: AVAudioPCMBuffer, on output: any SpeechOutput, played: @escaping @MainActor () -> Void = {}) {
        let size = Self.size(buffer)
        add(size.seconds, size.bytes)
        output.schedule(buffer) { [weak self] in
            self?.add(-size.seconds, -size.bytes)
            played()
        }
    }

    func add(_ length: Double, _ size: Int) {
        seconds += length
        bytes += size
        // Sums of fractions do not return to exactly nothing.
        if bytes <= 0 { (seconds, bytes) = (0, 0) }
    }

    /// Would this much more stay within the limits? An empty queue takes anything, so a limit shorter
    /// than one slice cannot block forever.
    func fits(_ length: Double, _ size: Int, below limit: Double) -> Bool {
        bytes == 0 || (seconds + length <= limit && bytes + size <= Self.maxBytes)
    }

    /// Waits until that fits. False when `live` turned false.
    func wait(for length: Double = 0, _ size: Int = 0, below limit: Double, while live: () -> Bool) async -> Bool {
        while live(), !fits(length, size, below: limit) { try? await Task.sleep(for: .milliseconds(50)) }
        return live()
    }

    func drain(while live: () -> Bool) async {
        while live(), bytes > 0 { try? await Task.sleep(for: .milliseconds(50)) }
    }
}

/// The buffer in pieces of at most `seconds`.
func slices(_ buffer: AVAudioPCMBuffer, _ seconds: Double = PlayQueue.slice) -> [AVAudioPCMBuffer] {
    let step = AVAudioFrameCount(max(1, seconds * buffer.format.sampleRate))
    guard buffer.frameLength > step, let source = buffer.floatChannelData else { return [buffer] }
    return stride(from: 0, to: buffer.frameLength, by: Int(step)).compactMap { start in
        let count = min(step, buffer.frameLength - start)
        guard let part = AVAudioPCMBuffer(pcmFormat: buffer.format, frameCapacity: count) else { return nil }
        part.frameLength = count
        for channel in 0..<Int(buffer.format.channelCount) {
            part.floatChannelData![channel].update(from: source[channel] + Int(start), count: Int(count))
        }
        return part
    }
}

/// Text in pieces no longer than the voice worker takes.
func pieces(_ text: String, _ limit: Int = 400) -> [String] {
    var out: [String] = []
    var current = ""
    // Counted in Unicode scalars, as the daemon counts.
    func length(_ s: String) -> Int { s.unicodeScalars.count }
    for word in text.split(whereSeparator: \.isWhitespace) {
        var word = String(word)
        if !current.isEmpty, length(current) + length(word) + 1 > limit {
            out.append(current)
            current = ""
        }
        while length(word) > limit {
            out.append(String(String.UnicodeScalarView(word.unicodeScalars.prefix(limit))))
            word = String(String.UnicodeScalarView(word.unicodeScalars.dropFirst(limit)))
        }
        current += current.isEmpty ? word : " " + word
    }
    if !current.isEmpty { out.append(current) }
    return out
}

/// Where speech comes out while a voice session holds the microphone: the session's own engine,
/// so echo cancellation hears it.
struct SpeechHost {
    let output: any SpeechOutput
    let format: AVAudioFormat
    /// Called when sound starts and stops, not while an answer is only awaited.
    let began: @MainActor () -> Void
    let ended: @MainActor () -> Void
}

/// One utterance. Stopping it turns `live` off, so late audio from it is dropped everywhere.
final class Utterance: @unchecked Sendable {
    let id = UUID().uuidString
    var live = true
    /// The daemon is making a piece of it right now.
    var synthesizing = false
    /// Set when the Apple voice has rendered its last buffer into the host.
    var rendered = false
}

/// The only owner of speech output: the speaker button, auto-read, the Settings sample and voice
/// mode all speak through here, so one voice plays at a time.
@MainActor final class ReadAloud: ObservableObject {
    static let shared = ReadAloud()
    /// The message id being read or awaited, "preview" or "voice".
    @Published private(set) var playing: String?
    /// Why the last utterance was cut short or changed voice.
    @Published private(set) var problem = ""
    /// Sound is coming out or about to. False while the next words of an answer are awaited.
    private(set) var audible = false
    /// The last pieces handed to the speaker, to recognise them in the microphone.
    var saying: String { recent.joined(separator: " ") }

    var host: SpeechHost? { willSet { stop() } }
    private var recent: [String] = []
    private var current = Utterance()
    private var backend: SpeechBackend?
    /// The conversation whose answer is being read.
    private var conversation: String?
    private var engine: AVAudioEngine?
    private var player: AVAudioPlayerNode?
    private var watcher: (any NSObjectProtocol)?
    private var apple = AVSpeechSynthesizer()

    init() { onAudioInterruption { [weak self] in self?.stop() } }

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

    private func once(_ work: @escaping () async -> [SpokenPiece]) -> () async -> [SpokenPiece]? {
        let done = Box(false)
        return {
            guard !done.v else { return nil }
            done.v = true
            return await work()
        }
    }

    /// The owner looks at another conversation now.
    func left(_ other: String) {
        if let conversation, conversation != other { stop() }
    }

    /// Ends playback at once. What the assistant is doing or has done is not touched.
    func stop() {
        let began = ContinuousClock.now
        let old = current
        old.live = false
        current = Utterance()
        apple.stopSpeaking(at: .immediate)
        apple = AVSpeechSynthesizer()
        if let watcher { NotificationCenter.default.removeObserver(watcher) }
        player?.stop()
        engine?.stop()
        (engine, player, watcher, conversation) = (nil, nil, nil, nil)
        guard playing != nil else { return }
        playing = nil
        host?.output.halt()
        setAudible(false)
        recent = []
        VoiceTrace.note("stop", since: began)
        if old.synthesizing {
            VoiceTrace.note("cancel_requested")
            backend?.cancel(old.id)
        }
        backend = nil
    }

    func start(_ backend: SpeechBackend, _ name: String, in conversation: String? = nil, _ next: @escaping () async -> [SpokenPiece]?) {
        stop()
        problem = ""
        (playing, self.backend, self.conversation) = (name, backend, conversation)
        let mine = current
        Task { await play(backend, next, mine) }
    }

    private func setAudible(_ on: Bool) {
        guard on != audible else { return }
        audible = on
        on ? host?.began() : host?.ended()
    }

    /// Plays the batches `next` hands over until it returns nil or the owner stops.
    private func play(_ backend: SpeechBackend, _ next: () async -> [SpokenPiece]?, _ mine: Utterance) async {
        let began = ContinuousClock.now
        let live = { mine.live }
        let settings = await backend.settings()
        var local = settings?.local == true
        let ahead = settings?.bufferSeconds ?? 3
        let queue = PlayQueue()
        var scheduled = false
        var full = false
        var quiet = 0

        /// Hands over in slices, waiting for room before each.
        func hand(_ buffer: AVAudioPCMBuffer, to output: any SpeechOutput) async -> Bool {
            for part in slices(buffer) {
                let size = PlayQueue.size(part)
                if !full, !queue.fits(size.seconds, size.bytes, below: ahead) {
                    full = true
                    VoiceTrace.note("queue_full")
                }
                guard await queue.wait(for: size.seconds, size.bytes, below: ahead, while: live) else { return false }
                setAudible(true)
                output.begin()
                if scheduled {
                    queue.schedule(part, on: output)
                } else {
                    scheduled = true
                    VoiceTrace.note("playback_scheduled", since: began)
                    // The player reports the end of a slice; its start is that minus its length.
                    queue.schedule(part, on: output) {
                        if mine.live { VoiceTrace.note("playback_started", since: began + .seconds(size.seconds)) }
                    }
                }
            }
            return true
        }

        while live(), let batch = await next() {
            guard live() else { return }
            if batch.isEmpty {
                // Silent for two looks in a row: the microphone may open while more is awaited.
                quiet = queue.bytes == 0 && !apple.isSpeaking ? quiet + 1 : 0
                if quiet >= 2 { setAudible(false) }
                continue
            }
            quiet = 0
            for piece in batch {
                // Made only when little is left to play.
                guard await queue.wait(below: ahead, while: live) else { return }
                recent = recent.suffix(3) + [piece.text]
                let pause = piece.pause ?? settings?.pause ?? 180
                if local {
                    let supplied = queue.bytes > 0
                    let asked = ContinuousClock.now
                    VoiceTrace.note("synthesis_started")
                    mine.synthesizing = true
                    let made: Result<AVAudioPCMBuffer, Error>
                    do { made = .success(try await backend.synthesize(piece.text, mine.id)) } catch { made = .failure(error) }
                    mine.synthesizing = false
                    guard live() else { return }
                    switch made {
                    case .success(let buffer):
                        VoiceTrace.note("pcm_received", since: asked)
                        if supplied, queue.bytes == 0 { VoiceTrace.note("underrun") }
                        var ready = buffer
                        if let host {
                            guard let converter = AVAudioConverter(from: buffer.format, to: host.format),
                                  let converted = convertAudio(buffer, with: converter, to: host.format) else { return stop() }
                            ready = converted
                        }
                        guard let output = host?.output ?? output(buffer.format) else { return }
                        guard await hand(ready, to: output) else { return }
                        if let gap = silence(pause, ready.format) { queue.schedule(gap, on: output) }
                        continue
                    case .failure(let error):
                        VoiceTrace.note("model_failure")
                        // Never change voice in the middle of an utterance: the owner's fallback covers
                        // one only from its start.
                        guard !scheduled, settings?.appleFallback == true else {
                            stop()
                            problem = L("The local voice failed. Try again.", "Suara lokal gagal. Coba lagi.") + " " + error.localizedDescription
                            return
                        }
                        problem = L("The local voice failed; the Apple voice is reading.", "Suara lokal gagal; suara Apple yang membaca.")
                        VoiceTrace.note("apple_fallback")
                        local = false
                    }
                }
                let utterance = AVSpeechUtterance(string: piece.text)
                utterance.voice = appleVoice()
                utterance.rate = min(max(AVSpeechUtteranceDefaultSpeechRate * Float(settings?.rate ?? 1), AVSpeechUtteranceMinimumSpeechRate), AVSpeechUtteranceMaximumSpeechRate)
                scheduled = true
                setAudible(true)
                guard let host else {
                    utterance.postUtteranceDelay = Double(pause) / 1000
                    apple.speak(utterance)
                    continue
                }
                mine.rendered = false
                host.output.begin()
                // Rendered faster than spoken, so one whole piece may exceed the queue's limit; the
                // next waits for room above.
                Self.render(utterance, with: apple, into: host, queue, for: mine)
                // A voice that never says it ended must not keep the microphone shut.
                let deadline = ContinuousClock.now + .seconds(10 + utterance.speechString.count / 8)
                while live(), !mine.rendered {
                    guard ContinuousClock.now < deadline else { return stop() }
                    try? await Task.sleep(for: .milliseconds(50))
                }
                guard live() else { return }
                if let gap = silence(pause, host.format) { queue.schedule(gap, on: host.output) }
            }
        }
        while live(), apple.isSpeaking, host == nil { try? await Task.sleep(for: .milliseconds(100)) }
        // The host hears about the end only once the last sample has really been played.
        if let host, live(), audible, let tail = silence(300, host.format) { queue.schedule(tail, on: host.output) }
        await queue.drain(while: live)
        if live() { stop() }
    }

    private func output(_ format: AVAudioFormat) -> AVAudioPlayerNode? {
        if let player { return player }
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        do { try engine.start() } catch {
            stop()
            problem = error.localizedDescription
            return nil
        }
        // A device change stops the engine, and nothing would ever finish playing.
        watcher = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self, weak engine] _ in
            MainActor.assumeIsolated {
                guard let self, let engine, self.engine === engine, !engine.isRunning else { return }
                self.stop()
                self.problem = L("The audio device changed. Play it again.", "Perangkat audio berubah. Putar lagi.")
            }
        }
        (self.engine, self.player) = (engine, player)
        return player
    }

    /// The Apple voice into the session's player, buffer by buffer, on the synthesizer's thread.
    nonisolated private static func render(_ utterance: AVSpeechUtterance, with synthesizer: AVSpeechSynthesizer, into host: SpeechHost, _ queue: PlayQueue, for mine: Utterance) {
        let (output, target) = (host.output, host.format)
        var converter: AVAudioConverter?
        synthesizer.write(utterance) { buffer in
            guard let pcm = buffer as? AVAudioPCMBuffer else { return }
            // An empty buffer ends the utterance.
            guard pcm.frameLength > 0 else { return DispatchQueue.main.async { mine.rendered = true } }
            if converter == nil { converter = AVAudioConverter(from: pcm.format, to: target) }
            if let converter, let converted = convertAudio(pcm, with: converter, to: target) {
                // Checked and scheduled where `stop` runs, so nothing lands after a stop.
                DispatchQueue.main.async { if mine.live { queue.schedule(converted, on: output) } }
            }
        }
    }
}

func convertAudio(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter, to target: AVAudioFormat) -> AVAudioPCMBuffer? {
    let size = AVAudioFrameCount(Double(buffer.frameLength) * target.sampleRate / buffer.format.sampleRate) + 32
    guard let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: size) else { return nil }
    var used = false
    converter.convert(to: out, error: nil) { _, status in
        if used {
            status.pointee = .noDataNow
            return nil
        }
        used = true
        status.pointee = .haveData
        return buffer
    }
    return out
}

/// Sleep, screen lock and switching user end whatever is listening or speaking.
@MainActor func onAudioInterruption(_ stop: @escaping @MainActor () -> Void) {
    let workspace = NSWorkspace.shared.notificationCenter
    for (center, name) in [(workspace, NSWorkspace.willSleepNotification),
                           (workspace, NSWorkspace.sessionDidResignActiveNotification),
                           (DistributedNotificationCenter.default(), Notification.Name("com.apple.screenIsLocked"))] {
        // Both owners live as long as the app, or check for themselves that they still do.
        _ = center.addObserver(forName: name, object: nil, queue: .main) { _ in MainActor.assumeIsolated { stop() } }
    }
}

/// The default Apple voice is the small one even when a better one has been downloaded.
func appleVoice() -> AVSpeechSynthesisVoice? {
    AVSpeechSynthesisVoice.speechVoices().filter { $0.language == "id-ID" }.max { $0.quality.rawValue < $1.quality.rawValue }
}

func silence(_ milliseconds: Int, _ format: AVAudioFormat) -> AVAudioPCMBuffer? {
    let frames = AVAudioFrameCount(Double(milliseconds) / 1000 * format.sampleRate)
    guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames) else { return nil }
    buffer.frameLength = frames
    buffer.floatChannelData![0].initialize(repeating: 0, count: Int(frames))
    return buffer
}

/// Settings > Voice. Controls only what the engine can really do.
struct VoiceSection: View {
    @EnvironmentObject var store: AppStore
    @ObservedObject private var reader = ReadAloud.shared
    @StateObject private var settings = Box<VoiceSettings?>(nil)
    @StateObject private var models = Box<[[String: Any]]>([])
    @StateObject private var sample = Box("Hai, ini suara Alena. Hari ini kamu punya tiga agenda.")
    /// The model this view asked to install, until the call returns.
    @StateObject private var installing = Box<String?>(nil)
    @StateObject private var asking = Box<[String: Any]?>(nil)
    /// How often the voice worker started, was cancelled or failed.
    @StateObject private var worker = Box<[String: Any]>([:])

    /// The chosen voice as the daemon lists it.
    private var voice: [String: Any]? { models.v.first { $0["id"] as? String == settings.v?.model && settings.v?.enabled == true } }
    /// The Apple voice follows speed and pauses too; a local model says for itself what it can do.
    private func can(_ name: String) -> Bool {
        voice.map { ($0["capabilities"] as? [String: Any])?[name] as? Bool == true } ?? ["rate", "pause"].contains(name)
    }

    /// Who speaks now, and whether it is ready.
    private func speaker(_ current: VoiceSettings) -> String {
        guard current.enabled else { return L("Apple voice (the local voice is off)", "Suara Apple (suara lokal mati)") }
        guard let id = current.model else { return L("Apple voice (no local voice chosen)", "Suara Apple (suara lokal belum dipilih)") }
        let name = voice?["name"] as? String ?? id
        return voice?["installed"] as? Bool == true
            ? L("\(name), ready, works offline", "\(name), siap, bisa tanpa internet")
            : L("\(name) is not installed: install it below", "\(name) belum terpasang: pasang di bawah")
    }

    private var missing: String {
        let names = [("emotion", L("emotion", "emosi")), ("pitch", L("pitch", "tinggi nada")), ("style", L("a described speaking style", "gaya bicara yang dideskripsikan")),
                     ("streaming", L("sound before a whole phrase is ready", "suara sebelum satu frasa selesai dibuat"))]
        return names.filter { !can($0.0) }.map(\.1).joined(separator: ", ")
    }

    var body: some View {
        Section(L("Voice", "Suara")) {
            if let current = settings.v {
                Toggle(L("Local voice (runs on this Mac)", "Suara lokal (diproses di Mac ini)"), isOn: flag(current, ["enabled"]))
                LabeledContent(L("Speaking now", "Yang berbicara"), value: speaker(current))
                ForEach(models.v.indices, id: \.self) { i in model(models.v[i], current) }
                Toggle(L("Judge pauses with Smart Turn (experimental)", "Nilai jeda dengan Smart Turn (eksperimental)"), isOn: flag(current, ["interaction", "smart_turn"]))
                    .disabled(!current.smartTurn && !models.v.contains { $0["kind"] as? String == "turn" && $0["installed"] as? Bool == true })
                Text(L("For Review first and Hands-free: it listens for whether you have finished, on this Mac. Off or not installed: a pause of about 1.5 seconds ends the turn, longer after words like “and”. Not yet measured on Indonesian speech.",
                       "Untuk Periksa dulu dan Tanpa tangan: menilai di Mac ini apakah kamu sudah selesai bicara. Mati atau belum terpasang: jeda sekitar 1,5 detik mengakhiri giliran, lebih lama setelah kata seperti “dan”. Belum diukur untuk ucapan bahasa Indonesia."))
                    .font(.caption).foregroundStyle(.secondary)
                Toggle(L("Read the answer aloud as it arrives", "Bacakan jawaban saat tiba"), isOn: flag(current, ["interaction", "auto_read"]))
                Picker(L("Conversation mode", "Mode percakapan"), selection: conversationMode(current)) {
                    Text(L("Push to talk", "Tekan untuk bicara")).tag("push_to_talk")
                    Text(L("Review first", "Periksa dulu")).tag("review")
                    Text(L("Hands-free", "Tanpa tangan")).tag("hands_free")
                }
                Text(current.autoSubmit
                     ? L("Hands-free: what you say is sent by itself after a pause.", "Tanpa tangan: ucapanmu terkirim sendiri setelah jeda.")
                     : L("What you say appears in the message box, and you send it.", "Ucapanmu muncul di kotak pesan, kamu yang mengirim."))
                    .font(.caption).foregroundStyle(.secondary)
                if current.autoSubmit {
                    Toggle(L("Talk over the voice to stop it", "Bicara untuk memotong suara"), isOn: flag(current, ["interaction", "barge_in"]))
                    Text(L("Only with built-in, USB or Bluetooth sound output, and best with headphones: macOS is asked to cancel echo, but that is not verified for every device. The Interrupt button always works.",
                           "Hanya dengan keluaran suara bawaan, USB, atau Bluetooth, dan paling aman dengan headphone: macOS diminta meredam gema, tetapi belum dipastikan untuk semua perangkat. Tombol Potong selalu bisa dipakai."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Text(L("Without a local voice, the built-in Apple voice reads. The assistant itself may still need the network.",
                       "Tanpa suara lokal, suara bawaan Apple yang membaca. Asisten sendiri tetap bisa butuh jaringan."))
                    .font(.caption).foregroundStyle(.secondary)
                Picker(L("Style", "Gaya"), selection: Binding(
                    get: { current.profile["preset"] as? String ?? "friendly" },
                    set: { preset in
                        let shape: [String: (Double, Int)] = ["friendly": (1.0, 180), "professional": (1.0, 220), "calm": (0.9, 350), "playful": (1.05, 150)]
                        guard let (rate, pause) = shape[preset] else { return }
                        save(current) { $0.set(["profile", "preset"], preset); $0.set(["profile", "rate"], rate); $0.set(["profile", "pause_ms"], pause) }
                    })) {
                    Text(L("Friendly", "Ramah")).tag("friendly")
                    Text(L("Professional", "Profesional")).tag("professional")
                    Text(L("Calm", "Tenang")).tag("calm")
                    Text(L("Playful", "Santai ceria")).tag("playful")
                }
                Text(L("Style changes how the assistant words its answers, and the speed and pauses below. It never changes facts.",
                       "Gaya mengubah cara asisten menyusun jawaban, serta kecepatan dan jeda di bawah. Fakta tidak pernah berubah."))
                    .font(.caption).foregroundStyle(.secondary)
                if can("rate") {
                    Stepper(value: Binding(get: { current.rate },
                                           set: { rate in save(current) { $0.set(["profile", "rate"], (rate * 100).rounded() / 100) } }),
                            in: 0.7...1.3, step: 0.05) {
                        Text(L("Speed", "Kecepatan") + String(format: " %.2f×", current.rate))
                    }
                }
                if can("pause") {
                    Stepper(value: Binding(get: { current.pause },
                                           set: { pause in save(current) { $0.set(["profile", "pause_ms"], pause) } }),
                            in: 0...1000, step: 50) {
                        Text(L("Pause between sentences", "Jeda antar kalimat") + " \(current.pause) ms")
                    }
                    Text(L("Commas get a shorter pause, questions and paragraphs a longer one.", "Koma dijeda lebih singkat, pertanyaan dan paragraf lebih lama."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                if !missing.isEmpty {
                    Text(L("This voice cannot do: \(missing).", "Suara ini tidak bisa: \(missing).")).font(.caption).foregroundStyle(.secondary)
                }
                Toggle(L("If the local voice fails, read with the Apple voice", "Kalau suara lokal gagal, baca dengan suara Apple"), isOn: flag(current, ["profile", "apple_fallback"]))
                if !reader.problem.isEmpty { Text(verbatim: reader.problem).font(.caption).foregroundStyle(.red) }
                DisclosureGroup(L("Diagnostics (timings only, in milliseconds)", "Diagnostik (hanya waktu, dalam milidetik)")) {
                    if !worker.v.isEmpty {
                        let n = { (key: String) in worker.v[key] as? Int ?? 0 }
                        Text(verbatim: L("Voice worker: \(n("starts")) starts, \(n("cancelled")) cancelled (\(n("killed")) stopped by force), \(n("failures")) failures",
                                         "Mesin suara: \(n("starts")) kali mulai, \(n("cancelled")) dibatalkan (\(n("killed")) dihentikan paksa), \(n("failures")) gagal"))
                            .font(.caption)
                    }
                    Text(verbatim: VoiceTrace.lines.isEmpty ? L("Nothing recorded yet.", "Belum ada catatan.") : VoiceTrace.lines.suffix(20).joined(separator: "\n"))
                        .font(.caption.monospaced()).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    Text(L("“playback_scheduled” is when sound was handed to macOS, “playback_started” is worked out from the player. Neither measures when you hear it.",
                           "“playback_scheduled” adalah saat suara diserahkan ke macOS, “playback_started” dihitung dari pemutar. Keduanya bukan saat kamu mendengarnya."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                HStack {
                    TextField(L("Sample text", "Contoh teks"), text: $sample.v).accessibilityLabel(L("Sample text", "Contoh teks"))
                    if reader.playing == "preview" {
                        Button(L("Stop", "Berhenti")) { reader.stop() }
                    } else {
                        Button(L("Play sample", "Putar contoh")) { reader.preview(store, String(sample.v.prefix(400))) }.disabled(sample.v.isEmpty)
                    }
                }
            }
        }
        .task(id: store.revision) { await load() }
        .confirmationDialog(asking.v?["installed"] as? Bool == true
                            ? L("Check this model, and download it again if it is damaged?", "Periksa model ini, dan unduh ulang kalau rusak?")
                            : L("Download this model?", "Unduh model ini?"),
                            isPresented: Binding(get: { asking.v != nil }, set: { if !$0 { asking.v = nil } })) {
            Button(asking.v?["installed"] as? Bool == true ? L("Check and repair", "Periksa dan perbaiki") : L("Download", "Unduh")) { if let model = asking.v { install(model) } }
        } message: {
            let size = (asking.v?["bytes"] as? Int ?? 0) / 1_000_000
            Text(verbatim: L("\(size) MB from huggingface.co (and github.com for a voice), checked against pinned hashes. \(asking.v?["license"] as? String ?? "")",
                             "\(size) MB dari huggingface.co (dan github.com untuk suara), dicek dengan hash yang dikunci. \(asking.v?["license"] as? String ?? "")"))
        }
    }

    @ViewBuilder private func model(_ model: [String: Any], _ current: VoiceSettings) -> some View {
        let id = model["id"] as? String ?? ""
        HStack {
            VStack(alignment: .leading) {
                Text(verbatim: model["name"] as? String ?? id)
                Text(verbatim: model["license"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            if installing.v == id || model["received"] != nil {
                ProgressView(value: min(1, Double(model["received"] as? Int ?? 0) / Double(max(1, model["bytes"] as? Int ?? 1)))) {
                    let whole = model["received"] as? Int ?? 0 >= model["bytes"] as? Int ?? 1
                    Text(whole ? L("Checking…", "Memeriksa…") : L("Downloading…", "Mengunduh…")).font(.caption)
                }
                .frame(width: 180)
                Button(L("Cancel download", "Batalkan unduhan")) {
                    Task { await store.send("voice.models.cancel", ["model_id": id]); await load() }
                }
            } else if model["installed"] as? Bool != true {
                Button(L("Install…", "Pasang…")) { asking.v = model }.disabled(installing.v != nil)
            } else if current.model == id {
                repair(model)
                Text(L("In use", "Dipakai")).foregroundStyle(.secondary)
                Button(L("Stop using", "Lepas")) { save(current) { $0.set(["profile", "tts_model_id"], NSNull()) } }
            } else {
                repair(model)
                if model["kind"] as? String == "voice" {
                    Button(L("Use", "Pakai")) { save(current) { $0.set(["profile", "tts_model_id"], id) } }
                } else {
                    Text(L("Installed", "Terpasang")).foregroundStyle(.secondary)
                }
                Button(L("Remove", "Hapus"), role: .destructive) {
                    Task { await store.send("voice.models.remove", ["model_id": id]); await load() }
                }
            }
        }
    }

    /// Checks the files, and downloads them again only if they are damaged; so it asks like an install.
    private func repair(_ model: [String: Any]) -> some View {
        Button(L("Check and repair…", "Periksa dan perbaiki…")) { asking.v = model }.disabled(installing.v != nil)
    }

    private func flag(_ current: VoiceSettings, _ path: [String]) -> Binding<Bool> {
        Binding(get: {
            let parent = path.dropLast().reduce(current.config) { $0[$1] as? [String: Any] ?? [:] }
            return parent[path.last ?? ""] as? Bool == true
        }, set: { on in save(current) { $0.set(path, on) } })
    }

    /// Choosing hands-free is the owner's consent to send by itself; the contract allows that, and
    /// talking over, only there.
    private func conversationMode(_ current: VoiceSettings) -> Binding<String> {
        Binding(get: { current.autoSubmit ? "hands_free" : current.mode == "review" ? "review" : "push_to_talk" }, set: { mode in
            save(current) {
                $0.set(["interaction", "mic_mode"], mode)
                $0.set(["interaction", "handsfree_auto_submit"], mode == "hands_free")
                if mode != "hands_free" { $0.set(["interaction", "barge_in"], false) }
            }
        })
    }

    private func save(_ current: VoiceSettings, _ change: (inout [String: Any]) -> Void) {
        var config = current.config
        change(&config)
        Task {
            // A conflict is reported by the store; reloading shows what is really saved.
            await store.send("voice.settings.update", ["expected_revision": current.revision, "config": config])
            await load()
        }
    }

    private func install(_ model: [String: Any]) {
        let id = model["id"] as? String ?? ""
        installing.v = id
        Task {
            // The call returns when the download ends; meanwhile the list carries its progress.
            let progress = Task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(500))
                    await load()
                }
            }
            await store.send("voice.models.prepare", ["model_id": id, "consent": true])
            progress.cancel()
            installing.v = nil
            await load()
        }
    }

    private func load() async {
        settings.v = await VoiceSettings.load(store)
        models.v = await store.peek("voice.models.list", [:])?["items"] as? [[String: Any]] ?? []
        worker.v = await store.peek("voice.capabilities", [:])?["worker"] as? [String: Any] ?? [:]
    }
}

extension [String: Any] {
    mutating func set(_ path: [String], _ value: Any) {
        guard let first = path.first else { return }
        if path.count == 1 {
            self[first] = value
        } else {
            var child = self[first] as? [String: Any] ?? [:]
            child.set(Array(path.dropFirst()), value)
            self[first] = child
        }
    }
}

struct SpeakButton: View {
    @EnvironmentObject var store: AppStore
    @ObservedObject private var reader = ReadAloud.shared
    let conversation: String
    let message: String

    var body: some View {
        let playing = reader.playing == message
        Button(playing ? L("Stop reading", "Berhenti membaca") : L("Read aloud", "Bacakan"),
               systemImage: playing ? "stop.circle" : "speaker.wave.2") {
            playing ? reader.stop() : reader.read(store, conversation: conversation, message: message)
        }
        .labelStyle(.iconOnly).buttonStyle(.borderless)
        .help(playing ? L("Stop reading", "Berhenti membaca") : L("Read aloud", "Bacakan"))
    }
}
