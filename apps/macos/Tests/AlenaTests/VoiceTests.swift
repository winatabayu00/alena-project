import AVFoundation
import CoreAudio
import XCTest

@testable import Alena

/// The parts of the voice that need no microphone or speaker.
final class VoiceTests: XCTestCase {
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
        end.verdict(0.9, pause: second)
        XCTAssertEqual(end.tick(at: 1.1, analyzing: true), .end)
    }

    func testUnfinishedOrUnknownTurnsWaitForTheLongerPause() {
        for probability: Float? in [0.1, nil] {
            var end = Endpointer()
            end.sound(at: 0, words: true)
            guard case .analyze(let pause) = end.tick(at: 0.5, analyzing: true) else { return XCTFail("not asked") }
            end.verdict(probability, pause: pause)
            XCTAssertEqual(end.tick(at: 2.9, analyzing: true), .wait)
            XCTAssertEqual(end.tick(at: 3.0, analyzing: true), .end)
        }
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
        XCTAssertTrue(routeAllowsBargeIn(kAudioDeviceTransportTypeBuiltIn))
        XCTAssertTrue(routeAllowsBargeIn(kAudioDeviceTransportTypeBluetooth))
        for transport in [kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypeAirPlay, kAudioDeviceTransportTypeVirtual, 0] {
            XCTAssertFalse(routeAllowsBargeIn(transport))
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
        for i in 0..<80 { VoiceTrace.note("synthesis", i) }
        XCTAssertEqual(VoiceTrace.lines.count, 50)
        XCTAssertEqual(VoiceTrace.lines.last, "synthesis 79")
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
