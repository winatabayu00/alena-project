import AVFoundation
import CoreAudio
import XCTest

@testable import Alena

/// The parts of the voice that need no microphone or speaker.
final class VoiceTests: XCTestCase {
    func testEverySpeakerOfAnInstalledVoiceCanBePicked() {
        let models: [[String: Any]] = [
            ["id": "nina-v3", "name": "ArboTTS Nina v3 (female)", "kind": "voice", "installed": true, "capabilities": ["speakers": [String]()]],
            ["id": "s3", "name": "Supertonic 3 (10 voices)", "kind": "voice", "installed": true, "capabilities": ["speakers": ["F1", "M1"]]],
            ["id": "other", "name": "Other", "kind": "voice", "installed": false],
            ["id": "turn", "name": "Smart Turn", "kind": "turn", "installed": true],
        ]
        let all = voiceChoices(models, chosen: "s3")
        XCTAssertEqual(all.map(\.model), [nil, "nina-v3", "s3", "s3"])
        XCTAssertEqual(all.map(\.speaker), [0, 0, 0, 1])
        XCTAssertEqual(Set(all.map(\.name)).count, 4)
        XCTAssertEqual(voiceChoices(models, chosen: "other").last?.model, "other", "a chosen voice that is gone stays visible")
    }


    func testSilenceEndsATurnOnlyAfterWords() {
        var end = Endpointer()
        end.sound(at: 0)
        XCTAssertEqual(end.tick(at: 10, analyzing: false), .wait, "noise without words never ends a turn")
        end.sound(at: 10, words: true)
        XCTAssertEqual(end.tick(at: 11.4, analyzing: false), .wait)
        XCTAssertEqual(end.tick(at: 11.5, analyzing: false), .end)
    }

    func testAnalyzerIsAskedOncePerPauseAndStaleAnswersAreIgnored() {
        var end = Endpointer()
        end.sound(at: 0, words: true)
        XCTAssertEqual(end.tick(at: 0.3, analyzing: true), .wait)
        guard case .analyze(let first) = end.tick(at: 0.4, analyzing: true) else { return XCTFail("not asked") }
        XCTAssertEqual(end.tick(at: 0.5, analyzing: true), .wait)
        // Talking again: the answer about the earlier pause no longer counts.
        end.sound(at: 0.6)
        end.verdict(0.9, pause: first)
        XCTAssertEqual(end.tick(at: 0.7, analyzing: true), .wait)
        guard case .analyze(let second) = end.tick(at: 1.0, analyzing: true) else { return XCTFail("not asked again") }
        end.verdict(1, pause: second)
        // Sure, but this speaker already went on once after 0.6 s.
        XCTAssertEqual(end.tick(at: 1.1, analyzing: true), .wait)
        XCTAssertEqual(end.tick(at: 1.4, analyzing: true), .end)
        // An answer about this turn never ends the next one.
        var next = end.next()
        next.sound(at: 2, words: true)
        next.verdict(1, pause: second)
        XCTAssertEqual(next.tick(at: 2.5, analyzing: false), .wait)
    }

    func testTheSurerTheAnalyzerTheShorterThePause() {
        func needed(_ probability: Float?) -> Double {
            var end = Endpointer()
            end.sound(at: 0, words: true)
            guard case .analyze(let pause) = end.tick(at: 0.5, analyzing: true) else { return -1 }
            end.verdict(probability, pause: pause)
            return end.needed(analyzing: true, cue: .open)
        }
        XCTAssertEqual(needed(1), 0.4, accuracy: 0.001)
        XCTAssertEqual(needed(0), 3, accuracy: 0.001)
        XCTAssertTrue(needed(0.9) < needed(0.5) && needed(0.5) < needed(0.1))
        XCTAssertEqual(needed(nil), 1.5, "no answer: the silence rule")
    }

    func testWordsAndEarlierPausesMoveTheEnd() {
        XCTAssertEqual(turnCue("Tolong buatkan rapat, eee"), .dangling)
        XCTAssertEqual(turnCue("Kirim laporan dan"), .dangling)
        XCTAssertEqual(turnCue("Iya, oke."), .short)
        XCTAssertEqual(turnCue("Iya besok jam sembilan"), .open)
        var end = Endpointer()
        end.sound(at: 0, words: true)
        XCTAssertEqual(end.tick(at: 1.6, analyzing: false, cue: .dangling), .wait)
        XCTAssertEqual(end.tick(at: 0.8, analyzing: false, cue: .short), .end)
        // This speaker thought for 1.4 s and went on, so 1.5 s is no longer enough.
        end.sound(at: 1.4)
        XCTAssertEqual(end.tick(at: 2.95, analyzing: false), .wait)
        XCTAssertEqual(end.tick(at: 3.3, analyzing: false), .end)
        XCTAssertEqual(end.tick(at: 1.4 + 3, analyzing: false, cue: .dangling), .end, "grace is the longest")
    }

    func testTuningComesFromTheSettingsAndStaysInOrder() {
        XCTAssertEqual(TurnTuning(nil), TurnTuning())
        let odd = TurnTuning(["candidate_ms": 900, "silence_ms": 500, "grace_ms": 1000])
        XCTAssertEqual([odd.candidate, odd.silence, odd.grace], [0.9, 0.9, 1])
    }

    func testOnlyTheOwnersOwnWordsInterrupt() {
        let reply = "Hari ini kamu punya tiga agenda, yang pertama rapat jam sembilan."
        XCTAssertFalse(interrupts("kamu punya tiga agenda", over: reply), "the reply coming back")
        XCTAssertFalse(interrupts("iya", over: reply))
        XCTAssertFalse(interrupts("hmm oke", over: reply))
        XCTAssertFalse(interrupts("nah", over: reply), "one stray word")
        XCTAssertTrue(interrupts("stop", over: reply))
        XCTAssertTrue(interrupts("bukan itu maksudku", over: reply))
    }

    func testAnAnswerIsSaidOnceHoweverItArrives() {
        func pieces(_ texts: String...) -> [SpokenPiece] { texts.map { SpokenPiece(text: $0) } }
        var feed = SpeechFeed()
        XCTAssertEqual(feed.take(pieces("Satu.")).map(\.text), ["Satu."])
        XCTAssertEqual(feed.take(pieces("Satu.")), [])
        XCTAssertEqual(feed.take(pieces("Satu.", "Dua.")).map(\.text), ["Dua."])
        XCTAssertEqual(feed.take(pieces("Satu.")), [], "a shorter look is not news")
        XCTAssertEqual(feed.take(pieces("Satu.", "Dua.", "Tiga.")).map(\.text), ["Tiga."])
        // After a tool the model starts over; the final text repeats one phrase and changes another.
        XCTAssertEqual(feed.take(pieces("Sudah dicatat.", "Tiga.")).map(\.text), ["Sudah dicatat."])
    }

    func testARepliesSamplesAreCheckedBeforeUse() throws {
        func reply(_ rate: Double, _ pcm: Data) -> Data {
            try! JSONSerialization.data(withJSONObject: ["sample_rate": rate, "pcm": pcm.base64EncodedString()])
        }
        let good = try decodeSpeech(reply(22_050, Data([0, 0x40, 0, 0xC0])))
        XCTAssertEqual(good.frameLength, 2)
        XCTAssertEqual(good.floatChannelData![0][0], 0.5)
        XCTAssertEqual(good.floatChannelData![0][1], -0.5)
        for bad in [reply(22_050, Data([0])), reply(22_050, Data()), reply(1, Data([0, 0])), reply(96_000, Data([0, 0])),
                    reply(22_050, Data(count: PlayQueue.maxBytes + 2)), Data("{}".utf8)] {
            XCTAssertThrowsError(try decodeSpeech(bad))
        }
    }

    @MainActor func testLongPiecesAreHandedOverInSlices() {
        let whole = silence(1200, AVAudioFormat(standardFormatWithSampleRate: 1000, channels: 1)!)!
        for i in 0..<1200 { whole.floatChannelData![0][i] = Float(i) }
        let parts = slices(whole)
        XCTAssertEqual(parts.map(\.frameLength), [500, 500, 200])
        XCTAssertEqual(parts[2].floatChannelData![0][199], 1199)
        let queue = PlayQueue()
        XCTAssertTrue(queue.fits(5, 1, below: 3), "an empty queue takes anything")
        queue.add(2.8, 100)
        XCTAssertFalse(queue.fits(0.5, 1, below: 3))
        XCTAssertFalse(queue.fits(0.1, PlayQueue.maxBytes, below: 3))
        XCTAssertTrue(queue.fits(0.1, 1, below: 3))
    }

    func testActivityNeedsMoreThanTheRoomNoise() {
        var activity = VoiceActivity()
        func speech(_ level: Float) -> Bool {
            [Float](repeating: level, count: 1024).withUnsafeBufferPointer { activity.speech($0) }
        }
        for _ in 0..<50 { XCTAssertFalse(speech(0.004)) }
        XCTAssertTrue(speech(0.1))
        XCTAssertFalse(speech(0.004))
    }

    func testTheRingKeepsOnlyTheNewestAndEmpties() {
        let ring = AudioRing(capacity: 4)
        [Float](arrayLiteral: 1, 2, 3).withUnsafeBufferPointer { ring.append($0) }
        [Float](arrayLiteral: 4, 5, 6).withUnsafeBufferPointer { ring.append($0) }
        XCTAssertEqual(ring.latest(), [3, 4, 5, 6])
        ring.clear()
        XCTAssertEqual(ring.latest(), [])
    }

    func testBargeInNeedsACancellableRoute() {
        XCTAssertTrue(AudioRoute(transport: kAudioDeviceTransportTypeBuiltIn).allowsBargeIn)
        XCTAssertTrue(AudioRoute(transport: kAudioDeviceTransportTypeBluetooth).allowsBargeIn)
        for transport in [kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypeAirPlay, kAudioDeviceTransportTypeVirtual, 0] {
            XCTAssertFalse(AudioRoute(transport: transport).allowsBargeIn)
        }
    }

    func testLongTextIsCutIntoPiecesTheWorkerTakes() {
        let text = String(repeating: "kata ", count: 200) + String(repeating: "x", count: 900)
        let cut = pieces(text)
        XCTAssertTrue(cut.allSatisfy { !$0.isEmpty && $0.count <= 400 })
        XCTAssertEqual(cut.joined().filter { $0 != " " }, text.filter { $0 != " " })
        XCTAssertEqual(pieces("  "), [])
        let marks = pieces(String(repeating: "e\u{301}", count: 500))
        XCTAssertTrue(marks.allSatisfy { $0.unicodeScalars.count <= 400 })
    }

    @MainActor func testSynthesisWaitsWhileEnoughAudioIsQueued() async {
        let queue = PlayQueue()
        let free = await queue.wait(below: 3, while: { true })
        XCTAssertTrue(free)
        queue.add(5, 100)
        var turns = 0
        let stopped = await queue.wait(below: 3, while: { turns += 1; return turns < 3 })
        XCTAssertFalse(stopped, "a stop ends the wait")
        Task { queue.add(-4, -100) }
        let drained = await queue.wait(below: 3, while: { true })
        XCTAssertTrue(drained)
    }

    @MainActor func testDiagnosticsStayBounded() {
        for i in 0..<VoiceTrace.capacity + 30 { VoiceTrace.note("synthesis", i) }
        XCTAssertEqual(VoiceTrace.lines.count, VoiceTrace.capacity)
        XCTAssertEqual(VoiceTrace.events.last?.value, VoiceTrace.capacity + 29)
    }

    // MARK: Smart Turn against the upstream analyzer

    private struct Reference: Decodable {
        let points: [[Double]]
        let probability: Float
    }

    private var root: URL { URL(fileURLWithPath: #filePath).deletingLastPathComponent() }

    private func reference() throws -> Reference {
        try JSONDecoder().decode(Reference.self, from: Data(contentsOf: root.appendingPathComponent("Fixtures/smart-turn.json")))
    }

    /// The signal `parity.py` in the voice lab built the reference from.
    private var signal: [Float] {
        (0..<48_000).map { i in
            let n = Double(i)
            let gate: Double = i % 8000 < 6000 ? 1 : 0
            return Float(0.3 * sin(2 * Double.pi * 220 * n / 16_000) * gate + 0.1 * sin(2 * Double.pi * (500 + n * 0.02) * n / 16_000))
        }
    }

    func testFeaturesMatchTheUpstreamExtractor() throws {
        let features = MelFeatures().compute(signal)
        XCTAssertEqual(features.count, 80 * 800)
        for point in try reference().points {
            let (bin, frame, value) = (Int(point[0]), Int(point[1]), Float(point[2]))
            XCTAssertEqual(features[bin * 800 + frame], value, accuracy: 0.002, "bin \(bin) frame \(frame)")
        }
    }

    /// Runs when the model is in the voice lab; it is never committed.
    func testTheModelAnswersAsTheUpstreamRuntimeDoes() async throws {
        let model = root.appendingPathComponent("../../../../.voice-lab/smart-turn/smart-turn-v3.2-cpu.onnx").standardizedFileURL.path
        try XCTSkipUnless(FileManager.default.fileExists(atPath: model), "download Smart Turn to .voice-lab/smart-turn first")
        let analyzer = try XCTUnwrap(SmartTurn(path: model))
        let started = ContinuousClock.now
        let answer = await analyzer.completion(signal)
        print("smart turn analysis: \(ContinuousClock.now - started)")
        XCTAssertEqual(try XCTUnwrap(answer), try reference().probability, accuracy: 0.02)
        XCTAssertNil(SmartTurn(path: "/nonexistent"))
    }
}
