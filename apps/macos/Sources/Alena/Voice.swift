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
    /// A reply is playing that only the button can stop.
    @Published private(set) var interruptible = false

    /// A finished turn. `send` is false when the owner must check the text first.
    var onUtterance: (_ sentence: String, _ send: Bool) -> Void = { _, _ in }
    var mode = Mode.pushToTalk
    /// The owner allows talking over a reply. Used only where the sound output allows it.
    var bargeIn = false
    /// The longest one turn may run, in seconds.
    var longest = 30
    var tuning = TurnTuning()
    /// Judges pauses; nil leaves the silence rule.
    var turns: (any TurnAnalyzer)?
    /// How long late words may still arrive after the recogniser was told to finish.
    var settle = Duration.milliseconds(300)

    private let makeMicrophone: @MainActor () -> any Microphone
    private let now: @MainActor () -> Double
    private let route: @MainActor () -> AudioRoute
    private let reader: ReadAloud

    /// Raised by every `start` and `stop`, so work left over from an earlier session does nothing.
    private var epoch = 0
    private var microphone: (any Microphone)?
    private var heartbeat: Task<Void, Never>?
    private var watching = false
    private var endpointer = Endpointer()
    private var transcript = Transcript()
    /// One answer at a time from the analyzer.
    private var analyzing = false
    private var turnStarted: Double?
    private var listeningSince = 0.0
    private var lastWords = 0.0
    private var voiced = 0.0
    private var sustainedAt = -10.0

    init(microphone: @escaping @MainActor () -> any Microphone = { AppleMicrophone() },
         reader: ReadAloud? = nil,
         route: @escaping @MainActor () -> AudioRoute = { AudioRoute.current() },
         now: @escaping @MainActor () -> Double = { ProcessInfo.processInfo.systemUptime }) {
        (makeMicrophone, self.reader, self.route, self.now) = (microphone, reader ?? .shared, route, now)
    }

    /// No words at all: a single turn ends soon, a hands-free session much later.
    private var silenceLimit: Double { mode == .handsFree ? 300 : 8 }

    func start() async {
        guard state == .off || state == .needsModel else { return }
        epoch += 1
        let mine = epoch
        state = .preparing
        problem = ""
        // The speaker goes quiet before the microphone opens.
        reader.stop()
        if !watching {
            watching = true
            onAudioInterruption { [weak self] in self?.stop() }
        }
        let microphone = makeMicrophone()
        let allowed = await microphone.ask()
        guard mine == epoch else { return }
        guard allowed else { return fail(Self.denied) }
        let installed = await microphone.installed()
        guard mine == epoch else { return }
        guard installed else {
            state = .needsModel
            return
        }
        self.microphone = microphone
        do {
            try await microphone.open { [weak self] event in
                if self?.epoch == mine { self?.take(event) }
            }
            // `stop` meanwhile has closed it.
            guard mine == epoch else { return }
            (listeningSince, lastWords, endpointer) = (now(), now(), Endpointer(tuning))
            state = .listening
            VoiceTrace.note("mic_start")
            reader.host = host(microphone)
            heartbeat = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(100))
                    guard !Task.isCancelled, let self else { return }
                    await self.tick()
                }
            }
        } catch {
            if mine == epoch { fail(error.localizedDescription) }
        }
    }

    private static var denied: String {
        L("Allow the microphone for Alena in System Settings → Privacy & Security.", "Izinkan mikrofon untuk Alena di System Settings → Privacy & Security.")
    }

    /// Apple's Indonesian dictation model, fetched only on the owner's click.
    func download() async {
        guard state == .needsModel else { return }
        epoch += 1
        let mine = epoch
        state = .preparing
        do {
            try await makeMicrophone().install()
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
        heartbeat?.cancel()
        heartbeat = nil
        if let output = microphone?.speaker?.output, reader.host?.output === output { reader.host = nil }
        microphone?.close()
        microphone = nil
        (state, heard, finalizing, interruptible, analyzing) = (.off, "", false, false, false)
        (transcript, endpointer, turnStarted) = (Transcript(), Endpointer(tuning), nil)
        (voiced, sustainedAt) = (0, -10)
    }

    private func fail(_ why: String) {
        stop()
        problem = why
    }

    private func take(_ event: MicrophoneEvent) {
        switch event {
        case .sound(let speech, let seconds):
            voiced = speech ? voiced + seconds : 0
            // Long enough to be a person, not a click or a leak of the speaker.
            if voiced >= route().sustained { sustainedAt = now() }
            if speech, !reader.audible { endpointer.sound(at: now()) }
        case .heard(let text, let final, let until):
            hear(text, final: final, until: until)
        case .rerouted:
            VoiceTrace.note("route_changed")
            // The new output may not allow talking over what is playing.
            if reader.audible { shield() }
        case .failed(let why):
            fail(why)
        }
    }

    private func hear(_ text: String, final: Bool, until: Double) {
        guard transcript.hear(text, final: final, until: until) else { return }
        let spoken = !text.trimmingCharacters(in: .whitespaces).isEmpty
        if reader.audible {
            // Until it is clearly the owner, this may be the reply coming back.
            guard spoken, canTalkOver, now() - sustainedAt < 1.5, interrupts(text, over: reader.saying) else { return }
            VoiceTrace.note("barge_in")
            // What was heard before is echo; the first words of the interruption are kept.
            transcript.restart(with: text, final: final)
            reader.stop()
        }
        if spoken {
            lastWords = now()
            endpointer.sound(at: now(), words: true)
            if turnStarted == nil {
                turnStarted = now()
                VoiceTrace.note("speech_detected")
            }
        }
        heard = transcript.text
    }

    /// Ten times a second: permission, limits, and in review and hands-free the end of the turn.
    func tick() async {
        guard state == .listening, !finalizing, let microphone else { return }
        guard microphone.allowed else { return fail(Self.denied) }
        guard !reader.audible else { return }
        let time = now()
        if transcript.text.isEmpty {
            // Waiting for an answer is not silence.
            if reader.playing != nil { lastWords = time }
            if time - lastWords >= silenceLimit {
                fail(L("No speech heard. The microphone is off.", "Tidak ada ucapan. Mikrofon dimatikan."))
            }
            return
        }
        if mode == .pushToTalk {
            if time - listeningSince >= Double(longest) { await finish() }
            return
        }
        // Talk that never pauses, or a television, is still closed after the longest turn.
        let overlong = turnStarted.map { time - $0 >= Double(longest) } == true
        switch endpointer.tick(at: time, analyzing: turns != nil, cue: turnCue(transcript.text)) {
        case .analyze(let pause):
            VoiceTrace.note("endpoint_candidate")
            analyze(pause, microphone.latest())
            if overlong { await close(cut: true) }
        case .end:
            VoiceTrace.note("endpoint_decision", Int((time - endpointer.lastSound) * 1000))
            await close(cut: false)
        case .wait:
            if overlong { await close(cut: true) }
        }
    }

    private func analyze(_ pause: Int, _ samples: [Float]) {
        // Still busy with an earlier pause: the silence rule decides this one.
        guard !analyzing, let turns else { return endpointer.verdict(nil, pause: pause) }
        analyzing = true
        let (mine, began) = (epoch, ContinuousClock.now)
        Task { [weak self] in
            let probability = await turns.completion(samples)
            guard let self, epoch == mine else { return }
            analyzing = false
            VoiceTrace.note("turn_analysis", since: began)
            endpointer.verdict(probability, pause: pause)
        }
    }

    /// Ends a turn the pauses (or the length limit) decided. A turn that was cut off, sounds
    /// unfinished or lost audio is never sent unchecked.
    private func close(cut: Bool) async {
        let mine = epoch
        await flush(send: mode == .handsFree && !cut)
        // Review closes the microphone; hands-free listens for the next turn.
        if mine == epoch, mode == .review { stop() }
    }

    /// Ends a push-to-talk turn: hand over what was heard and close the microphone.
    func finish() async {
        guard state == .listening, !finalizing else { return }
        let mine = epoch
        await flush(send: false)
        if mine == epoch { stop() }
    }

    /// Hands the turn over exactly once.
    private func flush(send: Bool) async {
        guard !finalizing, let microphone else { return }
        finalizing = true
        let (mine, began) = (epoch, ContinuousClock.now)
        // Without this the recogniser repeats the sentence as final seconds later.
        await bounded(.seconds(3)) { await microphone.finalize() }
        try? await Task.sleep(for: settle)
        guard mine == epoch else { return }
        finalizing = false
        VoiceTrace.note("stt_finalized", since: began)
        let sentence = transcript.take()
        (heard, turnStarted, lastWords) = ("", nil, now())
        // A new count, so an answer about the old turn cannot match a pause of the new one.
        analyzing = false
        endpointer = endpointer.next()
        microphone.forget()
        let lost = microphone.lostAudio()
        let unfinished = turnCue(sentence) == .dangling
        if lost {
            VoiceTrace.note("mic_overflow")
            problem = L("Some audio was lost; check the text.", "Sebagian audio hilang; periksa teksnya.")
        } else if send, unfinished {
            problem = L("That sounded unfinished; check the text.", "Kalimatnya terdengar belum selesai; periksa teksnya.")
        } else {
            problem = ""
        }
        if !sentence.isEmpty { onUtterance(sentence, send && !lost && !unfinished) }
    }

    private var canTalkOver: Bool { bargeIn && microphone?.asksToCancelEcho == true && route().allowsBargeIn }

    /// While a reply is heard: mute the microphone unless the owner may talk over it.
    private func shield() {
        microphone?.mute(!canTalkOver)
        interruptible = !canTalkOver
    }

    /// Replies play through the microphone's engine, so they can be cancelled out of it.
    private func host(_ microphone: any Microphone) -> SpeechHost? {
        guard let speaker = microphone.speaker else { return nil }
        return SpeechHost(output: speaker.output, format: speaker.format) { [weak self] in
            self?.shield()
        } ended: { [weak self] in
            guard let self else { return }
            microphone.mute(false)
            (interruptible, lastWords) = (false, now())
            // Echo of the reply is dropped; the start of an interruption is not.
            if !interrupts(transcript.text, over: reader.saying) {
                _ = transcript.take()
                heard = ""
            }
        }
    }
}

/// Waits for `work`, but no longer than `limit`; it may still finish later on its own.
@MainActor private func bounded(_ limit: Duration, _ work: @escaping @MainActor () async -> Void) async {
    let waiting = Box<CheckedContinuation<Void, Never>?>(nil)
    func done() {
        waiting.v?.resume()
        waiting.v = nil
    }
    await withCheckedContinuation { continuation in
        waiting.v = continuation
        Task { await work(); done() }
        Task { try? await Task.sleep(for: limit); done() }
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
                    Button(L("Interrupt", "Potong"), systemImage: "hand.raised") { reader.stop() }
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
