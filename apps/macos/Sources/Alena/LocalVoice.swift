import AVFoundation
import AlenaKit
import SwiftUI

/// The owner's voice settings as the daemon holds them.
struct VoiceSettings {
    var config: [String: Any]
    var revision: Int

    var enabled: Bool { config["enabled"] as? Bool == true }
    var profile: [String: Any] { config["profile"] as? [String: Any] ?? [:] }
    var model: String? { profile["tts_model_id"] as? String }
    /// Position in the model's `speakers`.
    var speaker: Int { profile["tts_speaker"] as? Int ?? 0 }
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
}

/// One line of the voice picker. No model means the built-in Apple voice.
struct VoiceChoice: Hashable {
    var model: String?
    var speaker = 0
    var name: String
}

/// Every voice that can speak now, one line per speaker, and the chosen one even if it is not installed.
func voiceChoices(_ models: [[String: Any]], chosen: String?) -> [VoiceChoice] {
    let local = models.filter { $0["kind"] as? String == "voice" && ($0["installed"] as? Bool == true || $0["id"] as? String == chosen) }
    return [VoiceChoice(name: L("Apple voice", "Suara Apple"))] + local.flatMap { model -> [VoiceChoice] in
        let id = model["id"] as? String ?? ""
        // Without the remark in brackets.
        var name = (model["name"] as? String ?? id).components(separatedBy: " (")[0]
        if model["installed"] as? Bool != true { name += L(" (not installed)", " (belum terpasang)") }
        let speakers = (model["capabilities"] as? [String: Any])?["speakers"] as? [String] ?? []
        if speakers.isEmpty { return [VoiceChoice(model: id, name: name)] }
        return speakers.enumerated().map { i, speaker in
            let kind = speaker.hasPrefix("F") ? L("female", "perempuan") : L("male", "laki-laki")
            return VoiceChoice(model: id, speaker: i, name: "\(name), \(kind) \(speaker.dropFirst())")
        }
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
    /// Quieter while the owner may be talking over it.
    func soften(_ on: Bool)
}

extension SpeechOutput {
    func soften(_ on: Bool) {}
}

extension AVAudioPlayerNode: SpeechOutput {
    @MainActor func begin() { play() }
    @MainActor func schedule(_ buffer: AVAudioPCMBuffer, played: @escaping @MainActor () -> Void) {
        scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { _ in Task { @MainActor in played() } }
    }
    @MainActor func halt() { stop() }
    @MainActor func soften(_ on: Bool) { volume = on ? 0.2 : 1 }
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

    func once(_ work: @escaping () async -> [SpokenPiece]) -> () async -> [SpokenPiece]? {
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

    func soften(_ on: Bool) { host?.output.soften(on) }

    private func setAudible(_ on: Bool) {
        guard on != audible else { return }
        soften(false)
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

#if os(iOS)
/// Locking the phone, leaving the app and a phone call end whatever is listening or speaking.
@MainActor func onAudioInterruption(_ stop: @escaping @MainActor () -> Void) {
    for name in [UIApplication.didEnterBackgroundNotification, AVAudioSession.interruptionNotification,
                 AVAudioSession.mediaServicesWereResetNotification] {
        _ = NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { note in
            // The end of a phone call is not a reason to stop.
            let ended = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.ended.rawValue
            if !ended { MainActor.assumeIsolated { stop() } }
        }
    }
}
#else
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
#endif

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
