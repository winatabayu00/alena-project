import Foundation
import os

/// Timing of the voice, for diagnosis. Only fixed event names and numbers: never what was said.
@MainActor enum VoiceTrace {
    struct Event {
        /// Seconds since the app first recorded something, on a steady clock.
        let at: Double
        let name: String
        let value: Int?
    }

    static let capacity = 200
    private static let log = Logger(subsystem: "app.alena", category: "voice")
    private static let origin = ContinuousClock.now
    /// The latest events, newest last, for Settings. In memory only.
    private(set) static var events: [Event] = []

    static var lines: [String] {
        events.map { String(format: "%9.3f  ", $0.at) + $0.name + ($0.value.map { " \($0)" } ?? "") }
    }

    static func note(_ event: StaticString, _ value: Int? = nil) {
        let entry = Event(at: Double(milliseconds(since: origin)) / 1000, name: "\(event)", value: value)
        log.info("\(entry.name, privacy: .public) \(value ?? -1, privacy: .public)")
        events.append(entry)
        if events.count > capacity { events.removeFirst(events.count - capacity) }
    }

    /// Milliseconds since `start`.
    static func note(_ event: StaticString, since start: ContinuousClock.Instant) {
        note(event, milliseconds(since: start))
    }

    private static func milliseconds(since start: ContinuousClock.Instant) -> Int {
        let passed = (ContinuousClock.now - start).components
        return Int(passed.seconds * 1000 + passed.attoseconds / 1_000_000_000_000_000)
    }
}
