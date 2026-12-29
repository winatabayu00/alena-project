import AVFoundation
import CoreAudio
import XCTest

@testable import Alena

@MainActor private final class FakeMicrophone: Microphone {
    var allowed = true
    var grants = true
    var hasModel = true
    var asksToCancelEcho = true
    var lost = false
    private(set) var muted = false
    private(set) var closed = false
    private(set) var finalized = 0
    var send: (MicrophoneEvent) -> Void = { _ in }
    /// Runs while the microphone is being opened.
    var opening: () async -> Void = {}
    let output = FakeOutput()

    func ask() async -> Bool { grants }
    func installed() async -> Bool { hasModel }
    func install() async throws { hasModel = true }
    func open(_ events: @escaping @MainActor (MicrophoneEvent) -> Void) async throws {
        send = events
        await opening()
    }
    func finalize() async { finalized += 1 }
    func close() { closed = true }
    func mute(_ on: Bool) { muted = on }
    func lostAudio() -> Bool { lost }
    func latest() -> [Float] { [] }
    func forget(everything: Bool) { forgotten.append(everything) }
    var hearsInPauses = false
    var turnSeconds = 0.0
    private(set) var forgotten: [Bool] = []
    var speaker: (output: any SpeechOutput, format: AVAudioFormat)? {
        (output, AVAudioFormat(standardFormatWithSampleRate: 1000, channels: 1)!)
    }
}

/// Holds what it is given until `finish`, like a speaker that takes its time.
@MainActor private final class FakeOutput: SpeechOutput {
    private(set) var frames = 0
    private var waiting: [@MainActor () -> Void] = []
    func begin() {}
    func schedule(_ buffer: AVAudioPCMBuffer, played: @escaping @MainActor () -> Void) {
        frames += Int(buffer.frameLength)
        waiting.append(played)
    }
    func halt() { finish() }
    func finish() {
        let done = waiting
        waiting = []
        done.forEach { $0() }
    }
}

private struct Fixed: TurnAnalyzer {
    let probability: Float
    func completion(_: [Float]) async -> Float? { probability }
}

@available(macOS 26, *)
@MainActor final class VoiceSessionTests: XCTestCase {
    private var time = 100.0
    private var microphone = FakeMicrophone()
    private var reader = ReadAloud()
    private var turns: [(String, Bool)] = []

    private func session(_ mode: VoiceSession.Mode) async -> VoiceSession {
        let session = VoiceSession(microphone: { self.microphone }, reader: reader,
                                   route: { AudioRoute(transport: kAudioDeviceTransportTypeBuiltIn) }, now: { self.time })
        session.mode = mode
        session.settle = .zero
        session.onUtterance = { self.turns.append(($0, $1)) }
        await session.start()
        return session
    }

    private func hear(_ text: String, final: Bool = false, until: Double) {
        microphone.send(.sound(speech: true, seconds: 0.4))
        microphone.send(.heard(text, final: final, until: until))
    }

    private func until(_ what: String, _ test: () -> Bool) async {
        for _ in 0..<200 where !test() { try? await Task.sleep(for: .milliseconds(10)) }
        XCTAssertTrue(test(), what)
    }

    /// One second of sound for every piece.
    private func backend(_ cancelled: Box<[String]> = Box([]), delay: Duration = .zero) -> SpeechBackend {
        SpeechBackend(settings: {
            VoiceSettings(config: ["enabled": true, "profile": ["tts_model_id": "fake", "pause_ms": 0], "resources": ["max_audio_buffer_ms": 1000]], revision: 1)
        }, synthesize: { _, _ in
            try? await Task.sleep(for: delay)
            return silence(1000, AVAudioFormat(standardFormatWithSampleRate: 1000, channels: 1)!)!
        }, cancel: { cancelled.v.append($0) })
    }

    private func speak(_ texts: [String], _ backend: SpeechBackend) {
        let left = Box<[SpokenPiece]?>(texts.map { SpokenPiece(text: $0) })
        reader.start(backend, "voice") {
            defer { left.v = nil }
            return left.v
        }
    }

    func testAHandsFreeTurnIsSentOnceAndLateResultsAreIgnored() async {
        let session = await session(.handsFree)
        XCTAssertEqual(session.state, .listening)
        hear("Buat tugas belanja", until: 2)
        time += 1
        await session.tick()
        XCTAssertTrue(turns.isEmpty)
        time += 1
        await session.tick()
        XCTAssertEqual(turns.map(\.0), ["Buat tugas belanja"])
        XCTAssertEqual(turns.map(\.1), [true])
        // The recogniser repeats the same audio as final.
        hear("Buat tugas belanja", final: true, until: 2)
        time += 5
        await session.tick()
        XCTAssertEqual(turns.count, 1)
        hear("Terima kasih banyak", until: 6)
        time += 2
        await session.tick()
        XCTAssertEqual(turns.count, 2)
        XCTAssertEqual(session.state, .listening)
        session.stop()
        XCTAssertTrue(microphone.closed)
    }

    func testAConversationAlsoSendsAnUnfinishedTurnButNeverOneWithLostAudio() async {
        let session = await session(.handsFree)
        session.sendsUnfinished = true
        hear("Kirim laporan ke Budi dan", until: 1)
        time += 3.1
        await session.tick()
        microphone.lost = true
        hear("Sebagian kata hilang", until: 2)
        time += 2
        await session.tick()
        XCTAssertEqual(turns.map(\.1), [true, false], "\(turns)")
        session.stop()
    }

    func testATurnThatMayBeIncompleteIsNeverSentUnchecked() async {
        let session = await session(.handsFree)
        hear("Kirim laporan ke Budi dan", until: 1)
        time += 2
        await session.tick()
        XCTAssertTrue(turns.isEmpty, "a joining word waits longer")
        time += 1.1
        await session.tick()
        microphone.lost = true
        hear("Sebagian kata hilang", until: 2)
        time += 2
        await session.tick()
        microphone.lost = false
        session.longest = 5
        hear("Bicara terus", until: 3)
        time += 6
        hear("Bicara terus tanpa henti", until: 4)
        await session.tick()
        XCTAssertEqual(turns.map(\.1), [false, false, false], "\(turns)")
        session.stop()
    }

    func testAnAnalyzerEndsAClearTurnSoonerAndReviewClosesTheMicrophone() async {
        let session = await session(.review)
        session.turns = Fixed(probability: 1)
        hear("Buka laporan kemarin", until: 1)
        time += 0.5
        await session.tick()
        await until("the answer arrives") { !VoiceTrace.events.filter { $0.name == "turn_analysis" }.isEmpty }
        await session.tick()
        XCTAssertEqual(turns.map(\.0), ["Buka laporan kemarin"])
        XCTAssertEqual(turns.map(\.1), [false])
        XCTAssertEqual(session.state, .off)
    }

    func testPushToTalkKeepsALongPauseAndHandsOverAtTheLimit() async {
        let session = await session(.pushToTalk)
        hear("Catat ini", until: 1)
        time += 12
        await session.tick()
        XCTAssertEqual(session.state, .listening, "words are never thrown away for a pause")
        time += 20
        await session.tick()
        XCTAssertEqual(turns.map(\.0), ["Catat ini"])
        XCTAssertEqual(session.state, .off)
        // The next session does not inherit the age of the last turn.
        microphone = FakeMicrophone()
        session.mode = .handsFree
        await session.start()
        hear("Halo semuanya", until: 1)
        await session.tick()
        XCTAssertEqual(turns.count, 1)
        session.stop()
    }

    func testStoppingWhileOpeningLeavesNothingOpenAndOldEventsAreIgnored() async {
        let first = microphone
        let session = VoiceSession(microphone: { self.microphone }, reader: reader, now: { self.time })
        first.opening = { session.stop() }
        await session.start()
        XCTAssertEqual(session.state, .off)
        XCTAssertTrue(first.closed)
        XCTAssertNil(reader.host)
        microphone = FakeMicrophone()
        await session.start()
        first.send(.heard("suara lama", final: false, until: 1))
        first.send(.failed("lama"))
        XCTAssertEqual(session.heard, "")
        XCTAssertEqual(session.state, .listening)
        session.stop()
    }

    func testPermissionAndModelAreAskedForAndWithdrawalStops() async {
        microphone.grants = false
        let denied = await session(.handsFree)
        XCTAssertEqual(denied.state, .off)
        XCTAssertFalse(denied.problem.isEmpty)
        microphone = FakeMicrophone()
        microphone.hasModel = false
        let session = await session(.handsFree)
        XCTAssertEqual(session.state, .needsModel)
        await session.download()
        XCTAssertEqual(session.state, .listening)
        microphone.allowed = false
        await session.tick()
        XCTAssertEqual(session.state, .off)
        XCTAssertFalse(session.problem.isEmpty)
    }

    func testTheReplyIsNotHeardAsTheOwnerButTheOwnerCanInterrupt() async {
        let session = await session(.handsFree)
        session.bargeIn = true
        speak(["Hari ini kamu punya tiga agenda."], backend())
        await until("playing") { reader.audible }
        XCTAssertFalse(microphone.muted)
        hear("kamu punya tiga agenda", final: true, until: 1)
        time += 5
        await session.tick()
        XCTAssertTrue(reader.audible)
        XCTAssertTrue(turns.isEmpty)
        hear("bukan itu maksudku", until: 2)
        XCTAssertFalse(reader.audible)
        XCTAssertNil(reader.playing)
        XCTAssertEqual(session.heard, "bukan itu maksudku", "the first words are kept, the echo is not")
        time += 2
        await session.tick()
        XCTAssertEqual(turns.map(\.0), ["bukan itu maksudku"])
        session.stop()
    }

    func testWithoutTalkOverTheMicrophoneIsMutedOnlyWhileSoundPlays() async {
        let session = await session(.handsFree)
        let give = Box(false)
        let end = Box(false)
        reader.start(backend(), "answer") {
            try? await Task.sleep(for: .milliseconds(5))
            if end.v { return nil }
            defer { give.v = false }
            return give.v ? [SpokenPiece(text: "Halo.")] : []
        }
        try? await Task.sleep(for: .milliseconds(50))
        XCTAssertFalse(microphone.muted, "waiting for an answer keeps listening")
        give.v = true
        await until("muted") { microphone.muted && session.interruptible }
        for _ in 0..<4 {
            microphone.output.finish()
            try? await Task.sleep(for: .milliseconds(60))
        }
        await until("open again") { !microphone.muted && !session.interruptible }
        XCTAssertNotNil(reader.playing)
        end.v = true
        await until("finished") { reader.playing == nil }
        session.stop()
    }

    func testStopCancelsTheRequestInWorkAndDropsItsAudio() async {
        let session = await session(.handsFree)
        let cancelled = Box<[String]>([])
        speak(["Satu.", "Dua."], backend(cancelled, delay: .milliseconds(100)))
        await until("asked") { VoiceTrace.events.last?.name == "synthesis_started" }
        reader.stop()
        XCTAssertEqual(cancelled.v.count, 1)
        try? await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(microphone.output.frames, 0, "late audio is dropped")
        XCTAssertFalse(reader.audible)
        session.stop()
    }

    func testTheQueueStaysWithinItsLimit() async {
        let session = await session(.handsFree)
        speak((0..<5).map { "Kalimat \($0)." }, backend())
        try? await Task.sleep(for: .milliseconds(300))
        XCTAssertLessThanOrEqual(microphone.output.frames, 1000, "one second at 1 kHz")
        for _ in 0..<40 where reader.playing != nil {
            microphone.output.finish()
            try? await Task.sleep(for: .milliseconds(60))
        }
        XCTAssertNil(reader.playing)
        XCTAssertEqual(microphone.output.frames, 5300, "every piece once, and the closing silence")
        session.stop()
    }

    /// The recogniser on the Mac: words come after the pause began, and break no silence.
    func testWordsThatComeInAPauseEndTheTurnWithoutMoreWaiting() async {
        microphone.hearsInPauses = true
        let session = await session(.handsFree)
        session.tuning.silence = 0.8
        microphone.send(.sound(speech: true, seconds: 0.4))
        time += 1.6
        await session.tick()
        XCTAssertTrue(turns.isEmpty, "no words yet")
        microphone.send(.heard("Cek repo Alena", final: false, until: 2))
        await session.tick()
        XCTAssertEqual(turns.map(\.0), ["Cek repo Alena"])
        XCTAssertEqual(turns.map(\.1), [true])
        XCTAssertEqual(microphone.forgotten, [false], "speech after the turn is kept")
        // Talk without a pause is closed before the recogniser's limit, and still sent as a turn.
        session.sendsUnfinished = true
        microphone.send(.sound(speech: true, seconds: 0.4))
        microphone.turnSeconds = 28
        microphone.send(.heard("Panjang sekali ceritanya", final: false, until: 30))
        await session.tick()
        XCTAssertEqual(turns.last?.0, "Panjang sekali ceritanya")
        session.stop()
    }

    func testTheMacsWordsInterruptAReplyButItsEchoDoesNot() async {
        microphone.hearsInPauses = true
        let session = await session(.handsFree)
        session.bargeIn = true
        speak(["Tugas belanja sudah selesai kemarin"], backend())
        await until("audible") { reader.audible }
        microphone.send(.sound(speech: true, seconds: 0.5))
        time += 3
        microphone.send(.heard("belanja sudah selesai", final: false, until: 1))
        XCTAssertTrue(reader.audible, "its own echo")
        XCTAssertEqual(microphone.forgotten, [false])
        microphone.send(.heard("tunggu, yang kedua dulu", final: false, until: 2))
        XCTAssertFalse(reader.audible)
        await session.tick()
        XCTAssertTrue(turns.isEmpty, "the owner may still be speaking")
        time += 2
        await session.tick()
        XCTAssertEqual(turns.map(\.0), ["tunggu, yang kedua dulu"])
        session.stop()
    }

    func testTheRecorderHandsOverWholeTurnsInPauses() {
        let recorder = TurnRecorder()
        func add(_ seconds: Double, _ speech: Bool) {
            [Float](repeating: speech ? 0.5 : 0, count: Int(seconds * 16_000)).withUnsafeBufferPointer { recorder.append($0, speech: speech) }
        }
        add(5, false)
        XCTAssertEqual(recorder.seconds, 0)
        add(0.1, true)
        add(1, false)
        XCTAssertNil(recorder.due(), "a click")
        recorder.forget(everything: true)
        add(2, false)
        add(1, true)
        XCTAssertNil(recorder.due(), "still speaking")
        XCTAssertNotNil(recorder.due(soon: true), "but a reply is playing")
        add(0.3, false)
        XCTAssertNil(recorder.due(), "nothing new was said")
        add(0.5, true)
        add(0.3, false)
        let whole = recorder.due()
        // 0.4 s before the first sound, 1.8 s of turn, 0.25 s after it.
        XCTAssertEqual(Double(whole?.samples.count ?? 0) / 16_000, 2.45, accuracy: 0.06)
        // Said while the turn was being closed: it begins the next one.
        add(0.5, true)
        recorder.forget(everything: false)
        XCTAssertEqual(recorder.seconds, 0.55, accuracy: 0.06)
        XCTAssertNotNil(recorder.due(now: true))
        recorder.forget(everything: true)
        XCTAssertNil(recorder.due(now: true))
    }

    func testSamplesForTheMacAreLittleEndianAndClamped() {
        XCTAssertEqual(pcm16([0, 1, -2]), Data([0, 0, 0xFF, 0x7F, 0x01, 0x80]))
    }
}
