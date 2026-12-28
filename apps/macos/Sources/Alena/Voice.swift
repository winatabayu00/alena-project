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

/// Hands-free turns: Indonesian dictation in, a short pause sends, replies read aloud,
/// talking over a reply stops it. The microphone is on only between `start` and `stop`.
/// Audio stays on this Mac.
@available(macOS 26, *)
@MainActor
final class VoiceSession: ObservableObject {
    enum State: Equatable { case off, preparing, needsModel, listening }
    @Published private(set) var state = State.off
    @Published private(set) var heard = ""
    @Published private(set) var problem = ""

    /// A finished sentence from the owner.
    var onUtterance: (String) -> Void = { _ in }
    /// Send after a pause; off, the owner ends the turn and sends the text themselves.
    var autoSubmit = false
    /// The owner allows talking over a reply. Used only when echo cancellation works.
    var bargeIn = false
    private var echoCancelled = false
    /// Shut while the reply plays and cannot be talked over, so the Mac does not hear itself.
    private let gate = Gate()
    private final class Gate: @unchecked Sendable { var open = true }
    /// A reply is playing that only the button can stop.
    @Published private(set) var interruptible = false
    private var idle: Task<Void, Never>?
    private var longRun: Task<Void, Never>?
    /// No words at all: a push-to-talk turn ends soon, a hands-free session much later.
    private var silenceLimit: Duration { autoSubmit ? .seconds(300) : .seconds(8) }
    /// The longest one push-to-talk turn may run.
    private static let longest = Duration.seconds(30)
    private var limit: Task<Void, Never>?
    private var watching = false
    /// The local voice, when the owner turned it on; nil leaves the Apple voice.
    var render: ((String) async -> AVAudioPCMBuffer?)?
    private var queue = PlayQueue()

    private static let silence = Duration.milliseconds(1500)
    private var engine: AVAudioEngine?
    private var player: AVAudioPlayerNode?
    private var synthesizer = AVSpeechSynthesizer()
    private var speech = Speaking()
    private var analyzer: SpeechAnalyzer?
    private var results: Task<Void, Never>?
    private var pause: Task<Void, Never>?
    private var finals = ""
    private var partial = ""

    private final class Speaking: @unchecked Sendable { var live = true }

    private func transcriber() -> DictationTranscriber {
        DictationTranscriber(
            locale: Locale(identifier: "id-ID"), contentHints: [], transcriptionOptions: [.punctuation],
            reportingOptions: [.volatileResults, .frequentFinalization], attributeOptions: [])
    }

    func start() async {
        guard state == .off || state == .needsModel else { return }
        state = .preparing
        problem = ""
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
                state = .needsModel
                return
            }
            try await listen(module)
            state = .listening
            waitForWords()
            if !autoSubmit {
                limit = Task { [weak self] in
                    try? await Task.sleep(for: Self.longest)
                    guard !Task.isCancelled else { return }
                    // `finish` cancels the limit, which here would be the task running it.
                    self?.limit = nil
                    await self?.finish()
                }
            }
        } catch {
            fail(error.localizedDescription)
        }
    }

    /// Apple's Indonesian dictation model, fetched only on the owner's click.
    func download() async {
        state = .preparing
        do {
            try await AssetInventory.assetInstallationRequest(supporting: [transcriber()])?.downloadAndInstall()
            state = .needsModel
            await start()
        } catch {
            fail(error.localizedDescription)
        }
    }

    func stop() {
        hush()
        pause?.cancel()
        limit?.cancel()
        idle?.cancel()
        longRun?.cancel()
        longRun = nil
        results?.cancel()
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        if let analyzer { Task { await analyzer.cancelAndFinishNow() } }
        (engine, player, analyzer, results, pause) = (nil, nil, nil, nil, nil)
        (finals, partial, heard, state) = ("", "", "", .off)
    }

    private func fail(_ why: String) {
        stop()
        problem = why
    }

    private func listen(_ module: DictationTranscriber) async throws {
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
        (self.engine, self.player) = (engine, player)

        guard let target = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module]) else {
            throw CocoaError(.featureUnsupported)
        }
        let (stream, continuation) = AsyncStream<AnalyzerInput>.makeStream()
        try Self.tap(input, into: continuation, as: target, through: gate)
        let analyzer = SpeechAnalyzer(modules: [module])
        self.analyzer = analyzer
        results = Task { [weak self] in
            do {
                for try await result in module.results {
                    self?.hear(String(result.text.characters), final: result.isFinal)
                }
            } catch {
                if !Task.isCancelled { self?.fail(error.localizedDescription) }
            }
        }
        try await analyzer.start(inputSequence: stream)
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
    nonisolated private static func tap(_ input: AVAudioInputNode, into feed: AsyncStream<AnalyzerInput>.Continuation, as target: AVAudioFormat, through gate: Gate) throws {
        let natural = input.outputFormat(forBus: 0)
        // Voice processing can report several channels; only the first carries the cleaned voice.
        guard let mono = AVAudioFormat(standardFormatWithSampleRate: natural.sampleRate, channels: 1),
              let converter = AVAudioConverter(from: mono, to: target) else { throw CocoaError(.featureUnsupported) }
        converter.primeMethod = .none
        input.installTap(onBus: 0, bufferSize: 4096, format: natural) { buffer, _ in
            guard gate.open, let source = buffer.floatChannelData,
                  let first = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: buffer.frameLength) else { return }
            first.frameLength = buffer.frameLength
            first.floatChannelData![0].update(from: source[0], count: Int(buffer.frameLength))
            if let converted = convert(first, with: converter, to: target) {
                feed.yield(AnalyzerInput(buffer: converted))
            }
        }
    }

    nonisolated static func convert(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter, to target: AVAudioFormat) -> AVAudioPCMBuffer? {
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

    /// Ends listening when nothing is said at all.
    private func waitForWords() {
        idle?.cancel()
        idle = Task { [weak self, silenceLimit] in
            try? await Task.sleep(for: silenceLimit)
            guard !Task.isCancelled else { return }
            self?.fail(L("No speech heard. The microphone is off.", "Tidak ada ucapan. Mikrofon dimatikan."))
        }
    }

    private func hear(_ text: String, final: Bool) {
        if !text.trimmingCharacters(in: .whitespaces).isEmpty { waitForWords() }
        if final {
            finals += text
            partial = ""
        } else {
            partial = text
            // A stray sound makes a letter or two; a word means the owner is talking.
            if text.trimmingCharacters(in: .whitespaces).count >= 3 { hush() }
        }
        heard = (finals + partial).trimmingCharacters(in: .whitespacesAndNewlines)
        guard autoSubmit, !heard.isEmpty else { return }
        // Talk that never pauses, or a television, is still sent in pieces.
        if longRun == nil {
            longRun = Task { [weak self] in
                try? await Task.sleep(for: Self.longest)
                guard !Task.isCancelled else { return }
                self?.pause?.cancel()
                await self?.flush()
            }
        }
        pause?.cancel()
        pause = Task { [weak self] in
            try? await Task.sleep(for: Self.silence)
            guard !Task.isCancelled else { return }
            await self?.flush()
        }
    }

    /// Ends a push-to-talk turn: hand over what was heard and close the microphone.
    func finish() async {
        guard state == .listening else { return }
        limit?.cancel()
        await flush()
        stop()
    }

    private func flush() async {
        // Without this the recogniser repeats the sentence as final seconds later.
        try? await analyzer?.finalize(through: nil)
        try? await Task.sleep(for: .milliseconds(300))
        guard !Task.isCancelled else { return }
        longRun?.cancel()
        longRun = nil
        let sentence = heard
        (finals, partial, heard) = ("", "", "")
        if !sentence.isEmpty { onUtterance(sentence) }
    }

    func say(_ text: String) { say([text]) }

    func say(_ segments: [String]) {
        hush()
        let segments = segments.filter { !$0.isEmpty }
        guard state == .listening, player != nil, !segments.isEmpty else { return }
        let speech = Speaking()
        self.speech = speech
        synthesizer = AVSpeechSynthesizer()
        queue = PlayQueue()
        if !(bargeIn && echoCancelled) { (gate.open, interruptible) = (false, true) }
        idle?.cancel()
        Task { await speak(segments, speech) }
    }

    /// Played through the same engine as the microphone, so it can be cancelled out.
    private func speak(_ segments: [String], _ speech: Speaking) async {
        var rest = segments[...]
        if let render {
            while let text = rest.first {
                // Segments longer than the worker takes are only free-form notices; Apple reads those.
                guard text.count <= 400, await queue.wait(below: 3, while: { speech.live }),
                      let buffer = await render(text), speech.live, let player,
                      let converter = AVAudioConverter(from: buffer.format, to: Self.playback),
                      let converted = Self.convert(buffer, with: converter, to: Self.playback) else { break }
                player.play()
                queue.schedule(converted, on: player)
                rest = rest.dropFirst()
            }
        }
        guard speech.live, let player else { return }
        guard !rest.isEmpty else { return spoken(speech, on: player) }
        let utterance = AVSpeechUtterance(string: rest.joined(separator: " "))
        utterance.voice = appleVoice()
        player.play()
        Self.render(utterance, with: synthesizer, into: player, while: speech) { [weak self] in
            Task { @MainActor in
                if let player = self?.player { self?.spoken(speech, on: player) }
            }
        }
    }

    nonisolated private static func render(_ utterance: AVSpeechUtterance, with synthesizer: AVSpeechSynthesizer, into player: AVAudioPlayerNode, while speech: Speaking, then done: @escaping @Sendable () -> Void) {
        let target = playback
        var converter: AVAudioConverter?
        synthesizer.write(utterance) { buffer in
            guard speech.live, let pcm = buffer as? AVAudioPCMBuffer else { return }
            // An empty buffer ends the utterance.
            guard pcm.frameLength > 0 else { return done() }
            if converter == nil { converter = AVAudioConverter(from: pcm.format, to: target) }
            if let converter, let converted = convert(pcm, with: converter, to: target) {
                player.scheduleBuffer(converted)
            }
        }
    }

    /// Listens again once the last buffer has really been played.
    private func spoken(_ speech: Speaking, on player: AVAudioPlayerNode) {
        guard let end = Alena.silence(300, Self.playback) else { return reopen() }
        player.scheduleBuffer(end, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            Task { @MainActor in
                if speech.live { self?.reopen() }
            }
        }
    }

    private func reopen() {
        (gate.open, interruptible) = (true, false)
        if state == .listening { waitForWords() }
    }

    func hush() {
        if !gate.open { reopen() }
        speech.live = false
        synthesizer.stopSpeaking(at: .immediate)
        player?.stop()
    }
}

/// The microphone button and what it currently hears.
@available(macOS 26, *)
struct VoiceBar: View {
    @ObservedObject var voice: VoiceSession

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
                Button(voice.autoSubmit ? L("Stop talking", "Selesai ngobrol") : L("Done", "Selesai"), systemImage: "mic.fill") {
                    if voice.autoSubmit { voice.stop() } else { Task { await voice.finish() } }
                }
                .keyboardShortcut("m", modifiers: [.command, .shift])
                .tint(.red)
                if !voice.autoSubmit { Button(L("Cancel", "Batal")) { voice.stop() } }
                if voice.interruptible {
                    Button(L("Interrupt", "Potong"), systemImage: "hand.raised") { voice.hush() }
                        .keyboardShortcut(".", modifiers: .command)
                }
                Text(verbatim: voice.heard.isEmpty ? L("Listening…", "Mendengarkan…") : voice.heard)
                    .foregroundStyle(.secondary).lineLimit(2)
            }
            if !voice.problem.isEmpty { Text(verbatim: voice.problem).font(.caption).foregroundStyle(.red) }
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

    var body: some View {
        VoiceBar(voice: voice)
            .onChange(of: messages.map { "\($0.id) \($0.status) \($0.steps?.count ?? 0)" }) { answer() }
            .onChange(of: voice.state) { bind() }
            .task(id: "\(store.revision) \(voice.state == .listening)") {
                let settings = await VoiceSettings.load(store)
                let local = settings?.local == true
                voice.autoSubmit = settings?.autoSubmit == true
                voice.bargeIn = settings?.interaction["barge_in"] as? Bool == true
                bind()
                voice.render = local ? { [store] in await synthesize(store, $0) } : nil
            }
            .onChange(of: report) { voice.say(report) }
            .onDisappear { voice.stop() }
            .task { if startNow { await voice.start() } }
    }

    private func bind() {
        voice.onUtterance = { sentence in
            guard voice.autoSubmit else { return draft(sentence) }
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

    private func answer() {
        guard let seen = before.v, let last = messages.last, !seen.contains(last.id) else { return }
        if last.senderKind != "owner" {
            before.v = nil
            // The daemon's spoken form of the reply; the plain text if it cannot be asked.
            Task {
                let segments = await speechSegments(store, conversation: conversation, message: last.id)
                voice.say(segments.isEmpty ? [speakable(last.content)] : segments)
            }
        } else if let error = last.error {
            before.v = nil
            voice.say(L("That failed. ", "Gagal. ") + error)
        } else if let step = last.steps?.last, Date().timeIntervalSince(spokeStep.v) > 4 {
            spokeStep.v = Date()
            // Only the file name is said; the full path stays on screen.
            voice.say(describe(AssistantStep(tool: step.tool, target: String(step.target.split(separator: "/").last ?? ""))))
        }
    }
}
