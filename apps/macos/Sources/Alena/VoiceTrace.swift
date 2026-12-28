import Foundation
import os

/// Timing of the voice, for diagnosis. Only fixed event names and numbers: never what was said.
@MainActor enum VoiceTrace {
    private static let log = Logger(subsystem: "app.alena", category: "voice")
    /// The latest events, newest last, for Settings.
    private(set) static var lines: [String] = []

    static func note(_ event: StaticString, _ value: Int? = nil) {
        let line = value.map { "\(event) \($0)" } ?? "\(event)"
        log.info("\(line, privacy: .public)")
        lines.append(line)
        if lines.count > 50 { lines.removeFirst(lines.count - 50) }
    }

    /// Milliseconds since `start`.
    static func note(_ event: StaticString, since start: ContinuousClock.Instant) {
        let passed = (ContinuousClock.now - start).components
        note(event, Int(passed.seconds * 1000 + passed.attoseconds / 1_000_000_000_000_000))
    }
}
