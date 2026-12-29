import AVFoundation
import XCTest

@testable import Alena

/// Plays labelled recordings through the detector, the analyzer and the end-of-turn rules on a
/// simulated clock, so the same files give the same result every time. No recordings are in the
/// repository: they need the consent of whoever speaks in them.
///
///     ALENA_TURN_FIXTURES=/path/to/folder swift test --package-path apps/macos --filter TurnEvaluationTests
///
/// The folder holds audio files and `turns.json`:
///     {"tuning": {"silence_ms": 1500}, "turns": [{"file": "a.wav", "speech_end": 4.2, "kind": "filler", "last_words": "besok pagi"}]}
/// `speech_end` is where the whole turn is over, in seconds, pauses inside it included. The recording
/// must go on for some seconds of quiet. `last_words` is optional and only used for the final pause.
struct TurnFixtures: Decodable {
    struct Turn: Decodable {
        let file: String
        let speechEnd: Double
        let kind: String
        let lastWords: String?
    }
    let tuning: [String: Int]?
    let turns: [Turn]
}

struct TurnOutcome: Equatable {
    /// When the turn was ended; nil when it never was.
    let decided: Double?
    let speechEnd: Double

    /// Half a buffer of tolerance: the label is made by ear.
    var early: Bool { decided.map { $0 < speechEnd - 0.05 } == true }
    var delay: Double? { early ? nil : decided.map { $0 - speechEnd } }
}

/// What the app would have decided for one recording at 16 kHz.
func simulateTurn(_ samples: [Float], speechEnd: Double, lastWords: String?, tuning: TurnTuning, analyzer: (any TurnAnalyzer)?) async -> TurnOutcome {
    let rate = 16_000.0
    // As long as the buffers the microphone delivers.
    let step = Int(rate * 4096 / 48_000)
    var activity = VoiceActivity()
    var endpointer = Endpointer(tuning)
    var heard = false
    for start in stride(from: 0, to: samples.count, by: step) {
        let end = min(start + step, samples.count)
        let time = Double(end) / rate
        if samples[start..<end].withUnsafeBufferPointer({ activity.speech($0) }) {
            endpointer.sound(at: time, words: !heard)
            heard = true
        }
        let cue = time >= speechEnd ? turnCue(lastWords ?? "") : .open
        switch endpointer.tick(at: time, analyzing: analyzer != nil, cue: cue) {
        case .end: return TurnOutcome(decided: time, speechEnd: speechEnd)
        case .analyze(let pause):
            let window = Array(samples[max(0, end - 8 * Int(rate))..<end])
            endpointer.verdict(await analyzer?.completion(window), pause: pause)
        case .wait: break
        }
    }
    return TurnOutcome(decided: nil, speechEnd: speechEnd)
}

func turnReport(_ name: String, _ outcomes: [TurnOutcome]) -> String {
    let delays = outcomes.compactMap(\.delay).sorted()
    func at(_ share: Double) -> String {
        delays.isEmpty ? "-" : String(format: "%.2f", delays[min(delays.count - 1, Int((Double(delays.count) * share).rounded(.up)) - 1)])
    }
    return "\(name): \(outcomes.count) turns, \(outcomes.filter(\.early).count) ended early, "
        + "\(outcomes.filter { $0.decided == nil }.count) never ended, delay p50 \(at(0.5)) s p95 \(at(0.95)) s"
}

final class TurnEvaluationTests: XCTestCase {
    /// Sound for the given stretches of seconds, near silence elsewhere.
    private func recording(_ speech: [ClosedRange<Double>], _ seconds: Double) -> [Float] {
        (0..<Int(seconds * 16_000)).map { i in
            let t = Double(i) / 16_000
            return Float(sin(2 * .pi * 220 * t)) * (speech.contains { $0.contains(t) } ? 0.3 : 0.0005)
        }
    }

    /// Checks the harness itself. Tones say nothing about how well real speech is judged.
    func testTheSimulationFindsEarlyAndTimelyEnds() async throws {
        let steady = recording([0.5...3], 8)
        let plain = await simulateTurn(steady, speechEnd: 3, lastWords: nil, tuning: TurnTuning(), analyzer: nil)
        XCTAssertFalse(plain.early)
        XCTAssertEqual(try XCTUnwrap(plain.delay), 1.5, accuracy: 0.2)
        let thinking = recording([0.5...2, 4...6], 11)
        let cut = await simulateTurn(thinking, speechEnd: 6, lastWords: nil, tuning: TurnTuning(), analyzer: nil)
        XCTAssertTrue(cut.early)
        let patient = await simulateTurn(thinking, speechEnd: 6, lastWords: nil, tuning: TurnTuning(["silence_ms": 2500]), analyzer: nil)
        XCTAssertFalse(patient.early)
        XCTAssertEqual(turnReport("both", [cut, patient]).contains("2 turns, 1 ended early"), true)
    }

    func testLabelledRecordings() async throws {
        guard let folder = ProcessInfo.processInfo.environment["ALENA_TURN_FIXTURES"].map({ URL(fileURLWithPath: $0) }) else {
            throw XCTSkip("set ALENA_TURN_FIXTURES to a folder of labelled recordings")
        }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let fixtures = try decoder.decode(TurnFixtures.self, from: Data(contentsOf: folder.appendingPathComponent("turns.json")))
        let tuning = TurnTuning(fixtures.tuning)
        let model = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../../.voice-lab/smart-turn/smart-turn-v3.2-cpu.onnx").standardizedFileURL.path
        let analyzers: [(String, (any TurnAnalyzer)?)] = [("pause only", nil), ("smart turn", SmartTurn(path: model))]
        for (name, analyzer) in analyzers where analyzer != nil || name == "pause only" {
            var all: [String: [TurnOutcome]] = [:]
            for turn in fixtures.turns {
                let outcome = await simulateTurn(try load(folder.appendingPathComponent(turn.file)), speechEnd: turn.speechEnd,
                                                 lastWords: turn.lastWords, tuning: tuning, analyzer: analyzer)
                all[turn.kind, default: []].append(outcome)
            }
            print(turnReport("\(name), all", all.values.flatMap { $0 }))
            for kind in all.keys.sorted() { print("  " + turnReport(kind, all[kind] ?? [])) }
        }
    }

    private func load(_ url: URL) throws -> [Float] {
        let file = try AVAudioFile(forReading: url)
        let target = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1))
        let whole = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)))
        try file.read(into: whole)
        let converter = try XCTUnwrap(AVAudioConverter(from: file.processingFormat, to: target))
        converter.primeMethod = .none
        let out = try XCTUnwrap(convertAudio(whole, with: converter, to: target))
        return Array(UnsafeBufferPointer(start: out.floatChannelData![0], count: Int(out.frameLength)))
    }
}
