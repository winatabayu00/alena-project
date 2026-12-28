import AVFoundation
import AlenaKit
import Speech
import SwiftUI

/// What is worth hearing in a reply: no code, no tables, no Markdown marks.
func speakable(_ reply: String) -> String {
    markdownBlocks(reply).compactMap { block -> String? in
        switch block {
        case .text(let text), .heading(let text), .item(_, _, let text):
            return String(markdownInline(text).characters)
        case .code, .table:
            return nil
        }
    }.joined(separator: ". ")
}

/// Voice mode: Indonesian dictation in, and by the owner's choice a button, a pause to review or
/// hands-free sending ends the turn. Replies are spoken by `ReadAloud` through this session's engine.
/// The microphone is on only between `start` and `stop`, and audio stays on this Mac.
@available(macOS 26, *)
@MainActor
final class VoiceSession: ObservableObject {
    enum State: Equatable { case off, preparing, needsModel, listening }
    /// How a turn ends.
    enum Mode: Equatable { case pushToTalk, review, handsFree }
    @Published private(set) var state = State.off
    @Published private(set) var heard = ""
    @Published private(set) var problem = ""
    /// A turn is being closed: the recogniser is finishing its transcript.
    @Published private(set) var finalizing = false

    /// A finished turn. `send` is false when the owner must check the text first.
    var onUtterance: (_ sentence: String, _ send: Bool) -> Void = { _, _ in }
    var mode = Mode.pushToTalk
    /// The owner allows talking over a reply. Used only where echo cancellation works.
    var bargeIn = false
    /// The longest one turn may run.
    var longest = 30
    /// Judges pauses; nil leaves the silence rule.
    var turns: (any TurnAnalyzer)?

    private var echoCancelled = false
    /// Shut while the reply plays and cannot be talked over, so the Mac does not hear itself.
    private let gate = Gate()
    private final class Gate: @unchecked Sendable {
        var open = true
        /// Microphone audio was thrown away because the recogniser fell behind.
        var dropped = false
    }
    /// A reply is playing that only the button can stop.
    @Published private(set) var interruptible = false
    /// Raised by every `stop`, so work left over from an earlier session does nothing.
    private var epoch = 0
    private var idle: Task<Void, Never>?
    private var limit: Task<Void, Never>?
    private var ticking: Task<Void, Never>?
    private var watching = false
    private var endpointer = Endpointer()
    private let ring = AudioRing()
    private let clock = ContinuousClock.now
    private var voiced = 0.0
    private var sustainedAt = -10.0

    private var engine: AVAudioEngine?
    private var player: AVAudioPlayerNode?
    private var analyzer: SpeechAnalyzer?
    private var results: Task<Void, Never>?
    private var finals = ""
    private var partial = ""
    /// Audio up to here has been handed over; a late result for it is not heard twice.
    private var submitted = CMTime.zero
    private var transcribed = CMTime.zero

    /// No words at all: a single turn ends soon, a hands-free session much later.
    private var silenceLimit: Duration { mode == .handsFree ? .seconds(300) : .seconds(8) }
    private var now: Double {
        let passed = (ContinuousClock.now - clock).components
        return Double(passed.seconds) + Double(passed.attoseconds) / 1e18
    }

    private func transcriber() -> DictationTranscriber {
        DictationTranscriber(
            locale: Locale(identifier: "id-ID"), contentHints: [], transcriptionOptions: [.punctuation],
            reportingOptions: [.volatileResults, .frequentFinalization], attributeOptions: [])
    }

    func start() async {
        guard state == .off || state == .needsModel else { return }
        state = .preparing
        problem = ""
        let mine = epoch
        // The speaker goes quiet before the microphone opens.
        ReadAloud.shared.stop()
        if !watching {
            watching = true
            onAudioInterruption { [weak self] in self?.stop() }
        }
        guard await AVCaptureDevice.requestAccess(for: .audio) else {
            return fail(L("Allow the microphone for Alena in System Settings → Privacy & Security.", "Izinkan mikrofon untuk Alena di System Settings → Privacy & Security."))
        }
        let module = transcriber()
        do {
            guard await AssetInventory.status(forModules: [module]) >= .installed else {
                if mine == epoch { state = .needsModel }
                return
            }
            // Cancelled while preparing: the microphone is not opened.
            guard mine == epoch else { return }
            try await listen(module, mine)
            guard mine == epoch else { return }
            state = .listening
            ReadAloud.shared.host = host()
            waitForWords()
            if mode == .pushToTalk {
                limit = Task { [weak self, longest] in
                    try? await Task.sleep(for: .seconds(longest))
                    guard !Task.isCancelled else { return }
                    // `finish` cancels the limit, which here would be the task running it.
                    self?.limit = nil
                    await self?.finish()
                }
            } else {
                watchPauses()
            }
        } catch {
            if mine == epoch { fail(error.localizedDescription) }
        }
    }

    /// Apple's Indonesian dictation model, fetched only on the owner's click.
    func download() async {
        state = .preparing
        let mine = epoch
        do {
            try await AssetInventory.assetInstallationRequest(supporting: [transcriber()])?.downloadAndInstall()
            // Stopped meanwhile (closed, locked, asleep): the microphone stays shut.
            guard mine == epoch else { return }
            state = .needsModel
            await start()
        } catch {
            if mine == epoch { fail(error.localizedDescription) }
        }
    }

    func stop() {
        epoch += 1
        if let player, ReadAloud.shared.host?.player === player { ReadAloud.shared.host = nil }
        limit?.cancel()
        idle?.cancel()
        ticking?.cancel()
        results?.cancel()
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        if let analyzer { Task { await analyzer.cancelAndFinishNow() } }
        (engine, player, analyzer, results, ticking) = (nil, nil, nil, nil, nil)
        (finals, partial, heard, state, finalizing, interruptible) = ("", "", "", .off, false, false)
        (submitted, transcribed, endpointer, voiced, sustainedAt) = (.zero, .zero, Endpointer(), 0, -10)
        gate.open = true
        gate.dropped = false
        ring.clear()
    }

    private func fail(_ why: String) {
        stop()
        problem = why
    }

    private func listen(_ module: DictationTranscriber, _ mine: Int) async throws {
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        let input = engine.inputNode
        // Echo cancellation, so the Mac does not hear its own voice as an interruption. Without it the
        // microphone simply closes while a reply plays.
        echoCancelled = (try? input.setVoiceProcessingEnabled(true)) != nil
        if echoCancelled {
            input.voiceProcessingOtherAudioDuckingConfiguration = .init(enableAdvancedDucking: false, duckingLevel: .min)
        }
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: Self.playback)

        guard let target = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module]) else {
            throw CocoaError(.featureUnsupported)
        }
        guard mine == epoch else { return }
        (self.engine, self.player) = (engine, player)
        // About 10 seconds of the recogniser falling behind; then the oldest audio is dropped.
        let (stream, continuation) = AsyncStream<AnalyzerInput>.makeStream(bufferingPolicy: .bufferingNewest(120))
        try Self.tap(input, into: continuation, as: target, through: gate, ring: ring) { [weak self] speech, seconds in
            Task { @MainActor in self?.sound(speech, seconds, mine) }
        }
        let analyzer = SpeechAnalyzer(modules: [module])
        self.analyzer = analyzer
        results = Task { [weak self] in
            do {
                for try await result in module.results {
                    self?.hear(String(result.text.characters), final: result.isFinal, until: result.range.end, mine)
                }
            } catch {
                if !Task.isCancelled, self?.epoch == mine { self?.fail(error.localizedDescription) }
            }
        }
        try await analyzer.start(inputSequence: stream)
        guard mine == epoch else { return }
        engine.prepare()
        try engine.start()
        // A device that appears or vanishes stops the engine: end the turn instead of going deaf.
        NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self, weak engine] _ in
            MainActor.assumeIsolated {
                if let engine, !engine.isRunning, self?.engine === engine {
                    self?.fail(L("The audio device changed. Start talking again.", "Perangkat audio berubah. Mulai ngobrol lagi."))
                }
            }
        }
    }

    nonisolated private static var playback: AVAudioFormat {
        AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 1)!
    }

    /// Runs on the audio thread: it touches nothing of the session.
    nonisolated private static func tap(_ input: AVAudioInputNode, into feed: AsyncStream<AnalyzerInput>.Continuation, as target: AVAudioFormat, through gate: Gate, ring: AudioRing, heard: @escaping @Sendable (Bool, Double) -> Void) throws {
        let natural = input.outputFormat(forBus: 0)
        // Voice processing can report several channels; only the first carries the cleaned voice.
        guard let mono = AVAudioFormat(standardFormatWithSampleRate: natural.sampleRate, channels: 1),
              let narrow = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1),
              let converter = AVAudioConverter(from: mono, to: target),
              let downsampler = AVAudioConverter(from: mono, to: narrow) else { throw CocoaError(.featureUnsupported) }
        converter.primeMethod = .none
        downsampler.primeMethod = .none
        var activity = VoiceActivity()
        input.installTap(onBus: 0, bufferSize: 4096, format: natural) { buffer, _ in
            guard gate.open, let source = buffer.floatChannelData,
                  let first = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: buffer.frameLength) else { return }
            first.frameLength = buffer.frameLength
            first.floatChannelData![0].update(from: source[0], count: Int(buffer.frameLength))
            heard(activity.speech(UnsafeBufferPointer(start: source[0], count: Int(buffer.frameLength))),
                  Double(buffer.frameLength) / natural.sampleRate)
            if let small = convertAudio(first, with: downsampler, to: narrow) {
                ring.append(UnsafeBufferPointer(start: small.floatChannelData![0], count: Int(small.frameLength)))
            }
            if let converted = convertAudio(first, with: converter, to: target),
               case .dropped = feed.yield(AnalyzerInput(buffer: converted)) {
                gate.dropped = true
            }
        }
    }

    private func sound(_ speech: Bool, _ seconds: Double, _ mine: Int) {
        guard mine == epoch else { return }
        voiced = speech ? voiced + seconds : 0
        // Long enough to be a person, not a click or a leak of the speaker.
        if voiced >= 0.2 { sustainedAt = now }
        if speech { endpointer.sound(at: now) }
    }

    /// Ends listening when nothing is said at all.
    private func waitForWords() {
        idle?.cancel()
        idle = Task { [weak self, silenceLimit] in
            try? await Task.sleep(for: silenceLimit)
            guard !Task.isCancelled else { return }
            self?.fail(L("No speech heard. The microphone is off.", "Tidak ada ucapan. Mikrofon dimatikan."))
        }
    }

    private func hear(_ text: String, final: Bool, until: CMTime, _ mine: Int) {
        guard mine == epoch, until > submitted else { return }
        transcribed = max(transcribed, until)
        let words = !text.trimmingCharacters(in: .whitespaces).isEmpty
        if words {
            waitForWords()
            endpointer.sound(at: now, words: true)
            if turnStarted == nil { turnStarted = now }
        }
        if final {
            finals += text
            partial = ""
        } else {
            partial = text
            // A stray sound makes a letter or two; a word after sustained sound is the owner talking.
            if text.trimmingCharacters(in: .whitespaces).count >= 3, now - sustainedAt < 1.5,
               ReadAloud.shared.playing != nil, canTalkOver {
                VoiceTrace.note("barge_in")
                ReadAloud.shared.stop()
            }
        }
        heard = (finals + partial).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var turnStarted: Double?

    /// Review and hands-free: looks for the end of the turn ten times a second.
    private func watchPauses() {
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(100))
                await self?.tick()
            }
        }
    }

    private func tick() async {
        guard state == .listening, !finalizing, !heard.isEmpty else { return }
        // Talk that never pauses, or a television, is still closed after the longest turn.
        let overlong = turnStarted.map { now - $0 >= Double(longest) } == true
        switch endpointer.tick(at: now, analyzing: turns != nil) {
        case .analyze(let pause):
            let (turns, samples, mine, began) = (turns, ring.latest(), epoch, ContinuousClock.now)
            Task { [weak self] in
                let probability = await turns?.completion(samples)
                VoiceTrace.note("turn_analysis", since: began)
                if self?.epoch == mine { self?.endpointer.verdict(probability, pause: pause) }
            }
            if overlong { await close(cut: true) }
        case .end:
            await close(cut: false)
        case .wait:
            if overlong { await close(cut: true) }
        }
    }

    /// Ends a turn the pauses (or the length limit) decided. A turn that was cut off, or that lost
    /// audio, is never sent unchecked.
    private func close(cut: Bool) async {
        let mine = epoch
        let send = mode == .handsFree && !cut
        await flush(send: send)
        // Review closes the microphone; hands-free listens for the next turn.
        if mine == epoch, mode == .review { stop() }
    }

    /// Ends a push-to-talk turn: hand over what was heard and close the microphone.
    func finish() async {
        guard state == .listening, !finalizing else { return }
        limit?.cancel()
        let mine = epoch
        await flush(send: false)
        if mine == epoch { stop() }
    }

    /// Hands the turn over exactly once.
    private func flush(send: Bool) async {
        guard !finalizing else { return }
        finalizing = true
        let (mine, began) = (epoch, ContinuousClock.now)
        // Without this the recogniser repeats the sentence as final seconds later.
        try? await analyzer?.finalize(through: nil)
        try? await Task.sleep(for: .milliseconds(300))
        guard mine == epoch else { return }
        finalizing = false
        VoiceTrace.note("finalize", since: began)
        let sentence = heard
        (finals, partial, heard) = ("", "", "")
        (submitted, turnStarted, endpointer) = (transcribed, nil, Endpointer())
        ring.clear()
        let lost = gate.dropped
        gate.dropped = false
        if lost {
            VoiceTrace.note("mic_overflow")
            problem = L("Some audio was lost; check the text.", "Sebagian audio hilang; periksa teksnya.")
        }
        if !sentence.isEmpty { onUtterance(sentence, send && !lost) }
    }

    private var canTalkOver: Bool { bargeIn && echoCancelled && routeAllowsBargeIn(outputTransport()) }

    /// Replies play through the microphone's engine, so they can be cancelled out of it.
    private func host() -> SpeechHost? {
        guard let player else { return nil }
        return SpeechHost(player: player, format: Self.playback) { [weak self] in
            guard let self else { return }
            idle?.cancel()
            if !canTalkOver {
                (gate.open, interruptible) = (false, true)
            }
        } ended: { [weak self] in
            guard let self else { return }
            (gate.open, interruptible) = (true, false)
            if state == .listening { waitForWords() }
        }
    }
}

/// The microphone button and what it currently hears.
@available(macOS 26, *)
struct VoiceBar: View {
    @ObservedObject var voice: VoiceSession
    @ObservedObject private var reader = ReadAloud.shared

    var body: some View {
        HStack {
            switch voice.state {
            case .off:
                Button(L("Talk", "Ngobrol"), systemImage: "mic") { Task { await voice.start() } }
                    .keyboardShortcut("m", modifiers: [.command, .shift])
            case .preparing:
                ProgressView().controlSize(.small)
                Text(L("Preparing the microphone…", "Menyiapkan mikrofon…"))
            case .needsModel:
                Button(L("Download Indonesian dictation from Apple", "Unduh dikte Indonesia dari Apple")) { Task { await voice.download() } }
                Button(L("Cancel", "Batal")) { voice.stop() }
            case .listening:
                Button(voice.mode == .handsFree ? L("Stop talking", "Selesai ngobrol") : L("Done", "Selesai"), systemImage: "mic.fill") {
                    if voice.mode == .handsFree { voice.stop() } else { Task { await voice.finish() } }
                }
                .keyboardShortcut("m", modifiers: [.command, .shift])
                .tint(.red)
                if voice.mode != .handsFree { Button(L("Cancel", "Batal")) { voice.stop() } }
                if voice.interruptible {
                    Button(L("Interrupt", "Potong"), systemImage: "hand.raised") { ReadAloud.shared.stop() }
                        .keyboardShortcut(".", modifiers: .command)
                }
                Text(verbatim: voice.finalizing ? L("Preparing the transcript…", "Menyiapkan transkrip…")
                     : voice.heard.isEmpty ? L("Listening…", "Mendengarkan…") : voice.heard)
                    .foregroundStyle(.secondary).lineLimit(2)
            }
            if !voice.problem.isEmpty { Text(verbatim: voice.problem).font(.caption).foregroundStyle(.red) }
            if !reader.problem.isEmpty { Text(verbatim: reader.problem).font(.caption).foregroundStyle(.red) }
            Spacer(minLength: 0)
        }
    }
}

/// One step of the assistant in the owner's language, for the list and for the voice.
func describe(_ step: AssistantStep) -> String {
    switch step.tool {
    case "repo_list": return L("Listing files \(step.target)", "Melihat daftar file \(step.target)")
    case "repo_search": return L("Searching for \(step.target)", "Mencari \(step.target)")
    case "repo_read": return L("Reading \(step.target)", "Membaca \(step.target)")
    case "repo_git": return L("Checking git \(step.target)", "Mengecek git \(step.target)")
    default: return L("Using \(step.tool)", "Memakai \(step.tool)")
    }
}

/// Voice mode on the assistant screen: what is said becomes a message, the answer is read out.
@available(macOS 26, *)
struct VoicePanel: View {
    @EnvironmentObject var store: AppStore
    let messages: [Message]
    var conversation = ""
    /// News about the Claude chat, read out as it arrives.
    var report = ""
    var startNow = false
    /// Cancels a message that has not been answered yet.
    let cancel: (String) async -> Void
    let send: (String) -> Void
    /// Push-to-talk text, for the owner to check and send.
    let draft: (String) -> Void

    @StateObject private var voice = VoiceSession()
    /// Message ids that existed when the owner last spoke; nil when no answer is awaited.
    @StateObject private var before = Box<Set<String>?>(nil)
    /// Steps are spoken no more often than this allows, so one sentence can finish.
    @StateObject private var spokeStep = Box(Date.distantPast)
    /// The loaded turn model, kept between sessions.
    @StateObject private var smartTurn = Box<SmartTurn?>(nil)

    var body: some View {
        VoiceBar(voice: voice)
            .onChange(of: messages.map { "\($0.id) \($0.status) \($0.steps?.count ?? 0)" }) { answer() }
            .onChange(of: voice.state) { bind() }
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
                // Talking again before the answer: both sentences go as one question.
                if let waiting = messages.last, waiting.senderKind == "owner", ["queued", "claimed"].contains(waiting.status) {
                    await cancel(waiting.id)
                    said = waiting.content + " " + sentence
                }
                before.v = Set(messages.map(\.id))
                send(said)
            }
        }
    }

    /// One speech rule for answers, failures, news and steps: the newest replaces what is playing,
    /// and nothing is said unless voice mode is listening.
    private func say(_ segments: [String]) {
        let segments = segments.filter { !$0.isEmpty }
        guard voice.state == .listening, !segments.isEmpty else { return }
        ReadAloud.shared.say(store, segments)
    }

    private func answer() {
        guard let seen = before.v, let last = messages.last, !seen.contains(last.id) else { return }
        if last.senderKind != "owner" {
            before.v = nil
            // The daemon's spoken form of the reply; the plain text if it cannot be asked.
            Task {
                let segments = await speechSegments(store, conversation: conversation, message: last.id)
                say(segments.isEmpty ? [speakable(last.content)] : segments)
            }
        } else if let error = last.error {
            before.v = nil
            say([L("That failed. ", "Gagal. ") + error])
        } else if let step = last.steps?.last, ReadAloud.shared.playing == nil, Date().timeIntervalSince(spokeStep.v) > 4 {
            // A step is only worth hearing in silence: it never cuts or follows other speech.
            spokeStep.v = Date()
            // Only the file name is said; the full path stays on screen.
            say([describe(AssistantStep(tool: step.tool, target: String(step.target.split(separator: "/").last ?? "")))])
        }
    }
}
