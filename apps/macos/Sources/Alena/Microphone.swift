import AVFoundation
import Speech

enum MicrophoneEvent {
    /// A stretch of audio, and whether it was louder than the room.
    case sound(speech: Bool, seconds: Double)
    /// Recognised words. `until` is where they end in the recording, in seconds.
    case heard(String, final: Bool, until: Double)
    /// The sound devices changed but the microphone still runs.
    case rerouted
    case failed(String)
}

/// Everything the voice session needs from the hardware, so its rules can be tested without any.
@MainActor protocol Microphone: AnyObject {
    /// Permission as it is now; the owner can withdraw it at any time.
    var allowed: Bool { get }
    func ask() async -> Bool
    /// The dictation model is on this Mac.
    func installed() async -> Bool
    func install() async throws
    func open(_ events: @escaping @MainActor (MicrophoneEvent) -> Void) async throws
    /// Makes the recogniser finish what it has heard.
    func finalize() async
    func close()
    /// Throws audio away, so the Mac does not hear itself.
    func mute(_ on: Bool)
    /// Was audio lost since the last call?
    func lostAudio() -> Bool
    /// The last seconds at 16 kHz, for judging a pause.
    func latest() -> [Float]
    /// The turn was handed over, or everything heard so far is of no use.
    func forget(everything: Bool)
    /// Words come only in pauses, for the whole turn so far, and some time after they were said.
    var hearsInPauses: Bool { get }
    /// How long the turn being spoken is; 0 when the microphone does not record turns.
    var turnSeconds: Double { get }
    /// A reply is playing: recognise the owner's voice without waiting for a pause.
    func hurry(_ on: Bool)
    /// Replies are played here while the microphone is open, so they can be cancelled out of it.
    var speaker: (output: any SpeechOutput, format: AVAudioFormat)? { get }
    /// The system accepted the request to cancel echo. Whether that works on a route is not known here.
    var asksToCancelEcho: Bool { get }
}

extension Microphone {
    var hearsInPauses: Bool { false }
    var turnSeconds: Double { 0 }
    func hurry(_ on: Bool) {}
}

/// What the audio thread and the main thread both touch.
private final class MicrophoneGate: @unchecked Sendable {
    private let lock = NSLock()
    private var muted = false
    private var dropped = false

    var open: Bool { lock.withLock { !muted } }
    func mute(_ on: Bool) { lock.withLock { muted = on } }
    func drop() { lock.withLock { dropped = true } }
    func takeDropped() -> Bool {
        lock.withLock {
            defer { dropped = false }
            return dropped
        }
    }
}

/// The default microphone, with Apple's on-device Indonesian dictation, or with a recogniser that takes
/// a whole turn at a time (the owner's Mac, in a call). One object per listening session.
@available(macOS 26, *)
@MainActor final class AppleMicrophone: Microphone {
    private let gate = MicrophoneGate()
    private let ring = AudioRing()
    private let module = DictationTranscriber(
        locale: Locale(identifier: "id-ID"), contentHints: [], transcriptionOptions: [.punctuation],
        reportingOptions: [.volatileResults, .frequentFinalization], attributeOptions: [])
    private var closed = false
    private var engine: AVAudioEngine?
    private var player: AVAudioPlayerNode?
    private var analyzer: SpeechAnalyzer?
    private var results: Task<Void, Never>?
    private var watcher: (any NSObjectProtocol)?
    private(set) var asksToCancelEcho = false
    /// 16 kHz mono 16-bit speech in, words out.
    private let remote: (@Sendable (Data) async throws -> String)?
    private let recorder: TurnRecorder?
    private var events: (@MainActor (MicrophoneEvent) -> Void)?
    private var hurrying = false
    /// The one request to the recogniser, and a count that makes answers about a forgotten turn void.
    private var request: Task<Void, Never>?
    private var turn = 0
    private var unheard = false

    init(remote: (@Sendable (Data) async throws -> String)? = nil) {
        self.remote = remote
        recorder = remote == nil ? nil : TurnRecorder()
    }

    nonisolated private static var playback: AVAudioFormat {
        AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 1)!
    }

    var allowed: Bool { AVCaptureDevice.authorizationStatus(for: .audio) == .authorized }
    func ask() async -> Bool { await AVCaptureDevice.requestAccess(for: .audio) }
    func installed() async -> Bool {
        if remote != nil { return true }
        return await AssetInventory.status(forModules: [module]) >= .installed
    }
    func install() async throws {
        try await AssetInventory.assetInstallationRequest(supporting: [module])?.downloadAndInstall()
    }

    var speaker: (output: any SpeechOutput, format: AVAudioFormat)? { player.map { ($0, Self.playback) } }
    func mute(_ on: Bool) { gate.mute(on) }
    func lostAudio() -> Bool { gate.takeDropped() || unheard }
    func latest() -> [Float] { ring.latest() }
    var hearsInPauses: Bool { remote != nil }
    var turnSeconds: Double { recorder?.seconds ?? 0 }
    func hurry(_ on: Bool) { hurrying = on }
    func forget(everything: Bool) {
        ring.clear()
        turn += 1
        recorder?.forget(everything: everything)
    }
    func finalize() async {
        guard remote != nil else {
            try? await analyzer?.finalize(through: nil)
            return
        }
        unheard = true
        await request?.value
        recognise(now: true)
        await request?.value
        if !closed { unheard = false }
    }

    /// Sends the turn so far to the recogniser, one request at a time. Recognising changes nothing, so a
    /// network that comes and goes is simply asked again.
    private func recognise(now: Bool = false) {
        guard !closed, request == nil, let remote, let piece = recorder?.due(now: now, soon: hurrying) else { return }
        let mine = turn
        let began = ContinuousClock.now
        request = Task { [weak self] in
            let sound = pcm16(piece.samples)
            for attempt in 1... {
                do {
                    let text = try await remote(sound)
                    guard let self, !closed else { return }
                    request = nil
                    VoiceTrace.note("remote_heard", since: began)
                    guard mine == turn else { return }
                    if text.isEmpty { recorder?.forget(everything: false) } else { events?(.heard(text, final: false, until: piece.until)) }
                    return
                } catch {
                    guard let self, !closed else { return }
                    guard attempt < 5 else {
                        request = nil
                        events?(.failed(error.localizedDescription))
                        return
                    }
                    try? await Task.sleep(for: .seconds(1))
                }
            }
        }
    }

    func open(_ events: @escaping @MainActor (MicrophoneEvent) -> Void) async throws {
        #if os(iOS)
        let session = AVAudioSession.sharedInstance()
        // Without this option iOS uses the phone's own microphone and speaker, also with a headset connected.
        let headset = UserDefaults.standard.object(forKey: "talk.headset") as? Bool ?? true
        try session.setCategory(.playAndRecord, mode: .voiceChat, options: headset ? [.defaultToSpeaker, .allowBluetoothHFP] : .defaultToSpeaker)
        try session.setActive(true)
        #endif
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        let input = engine.inputNode
        // Without echo cancellation the microphone is simply muted while a reply plays.
        asksToCancelEcho = (try? input.setVoiceProcessingEnabled(true)) != nil
        if asksToCancelEcho {
            input.voiceProcessingOtherAudioDuckingConfiguration = .init(enableAdvancedDucking: false, duckingLevel: .min)
        }
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: Self.playback)
        if let recorder {
            (self.engine, self.player, self.events) = (engine, player, events)
            try start(engine, events) { [weak self, gate, ring] in
                try Self.tap(input, into: nil, through: gate, ring: ring, recorder: recorder) { speech, seconds in
                    Task { @MainActor in
                        events(.sound(speech: speech, seconds: seconds))
                        self?.recognise()
                    }
                }
            }
            return
        }
        guard let target = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module]) else {
            throw CocoaError(.featureUnsupported)
        }
        guard !closed else { return }
        (self.engine, self.player) = (engine, player)
        // About 10 seconds of the recogniser falling behind; then the oldest audio is dropped.
        let (stream, continuation) = AsyncStream<AnalyzerInput>.makeStream(bufferingPolicy: .bufferingNewest(120))
        let listen = { [gate, ring] in
            try Self.tap(input, into: (continuation, target), through: gate, ring: ring, recorder: nil) { speech, seconds in
                Task { @MainActor in events(.sound(speech: speech, seconds: seconds)) }
            }
        }
        let analyzer = SpeechAnalyzer(modules: [module])
        self.analyzer = analyzer
        results = Task { [module] in
            do {
                for try await result in module.results {
                    events(.heard(String(result.text.characters), final: result.isFinal, until: result.range.end.seconds))
                }
            } catch {
                if !Task.isCancelled { events(.failed(error.localizedDescription)) }
            }
        }
        try await analyzer.start(inputSequence: stream)
        guard !closed else { return }
        try start(engine, events, listen)
    }

    private func start(_ engine: AVAudioEngine, _ events: @escaping @MainActor (MicrophoneEvent) -> Void, _ listen: @escaping () throws -> Void) throws {
        try listen()
        engine.prepare()
        try engine.start()
        // A device that appears or vanishes can stop the engine: say so instead of going deaf.
        watcher = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self, weak engine] _ in
            MainActor.assumeIsolated {
                guard let self, let engine, !self.closed else { return }
                #if os(iOS)
                if !engine.isRunning { self.resume(engine, listen) }
                #endif
                events(engine.isRunning ? .rerouted
                       : .failed(L("The audio device changed. Start talking again.", "Perangkat audio berubah. Mulai ngobrol lagi.")))
            }
        }
    }

    #if os(iOS)
    private var resumed: [ContinuousClock.Instant] = []

    /// iOS stops the engine at every change of route or format, also just after the microphone
    /// opens. Listening goes on with the new format, unless the changes do not end.
    private func resume(_ engine: AVAudioEngine, _ listen: () throws -> Void) {
        let now = ContinuousClock.now
        resumed = resumed.filter { now - $0 < .seconds(5) } + [now]
        guard resumed.count <= 5 else { return }
        // Reports what was still queued as played, so the reading does not wait for it forever.
        player?.stop()
        engine.inputNode.removeTap(onBus: 0)
        guard engine.inputNode.outputFormat(forBus: 0).sampleRate > 0, (try? listen()) != nil else { return }
        engine.prepare()
        do { try engine.start() } catch { VoiceTrace.note("engine_restart_failed", (error as NSError).code) }
    }
    #endif

    func close() {
        closed = true
        if let watcher { NotificationCenter.default.removeObserver(watcher) }
        results?.cancel()
        request?.cancel()
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        if let analyzer { Task { await analyzer.cancelAndFinishNow() } }
        (engine, player, analyzer, results, watcher, request, events) = (nil, nil, nil, nil, nil, nil, nil)
        ring.clear()
        recorder?.forget(everything: true)
        #if os(iOS)
        // Music that was playing may go on.
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    /// Runs on the audio thread: it touches nothing of the session.
    nonisolated private static func tap(_ input: AVAudioInputNode, into feed: (stream: AsyncStream<AnalyzerInput>.Continuation, format: AVAudioFormat)?, through gate: MicrophoneGate, ring: AudioRing, recorder: TurnRecorder?, heard: @escaping @Sendable (Bool, Double) -> Void) throws {
        let natural = input.outputFormat(forBus: 0)
        // Voice processing can report several channels; only the first carries the cleaned voice.
        guard let mono = AVAudioFormat(standardFormatWithSampleRate: natural.sampleRate, channels: 1),
              let narrow = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1),
              let downsampler = AVAudioConverter(from: mono, to: narrow) else { throw CocoaError(.featureUnsupported) }
        let converter = feed.flatMap { AVAudioConverter(from: mono, to: $0.format) }
        guard feed == nil || converter != nil else { throw CocoaError(.featureUnsupported) }
        converter?.primeMethod = .none
        downsampler.primeMethod = .none
        var activity = VoiceActivity()
        input.installTap(onBus: 0, bufferSize: 4096, format: natural) { buffer, _ in
            guard gate.open, let source = buffer.floatChannelData,
                  let first = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: buffer.frameLength) else { return }
            first.frameLength = buffer.frameLength
            first.floatChannelData![0].update(from: source[0], count: Int(buffer.frameLength))
            let speech = activity.speech(UnsafeBufferPointer(start: source[0], count: Int(buffer.frameLength)))
            if let small = convertAudio(first, with: downsampler, to: narrow) {
                let samples = UnsafeBufferPointer(start: small.floatChannelData![0], count: Int(small.frameLength))
                ring.append(samples)
                recorder?.append(samples, speech: speech)
            }
            heard(speech, Double(buffer.frameLength) / natural.sampleRate)
            if let feed, let converter, let converted = convertAudio(first, with: converter, to: feed.format),
               case .dropped = feed.stream.yield(AnalyzerInput(buffer: converted)) {
                gate.drop()
            }
        }
    }
}
