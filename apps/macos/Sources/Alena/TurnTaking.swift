import CoreAudio
import Foundation

/// Judges whether the last pause ended the owner's turn. It runs inside the app: the microphone
/// never leaves this process.
protocol TurnAnalyzer: Sendable {
    /// The probability that the turn is complete, from the latest 16 kHz mono samples; nil when it
    /// cannot say.
    func completion(_ samples: [Float]) async -> Float?
}

/// When a turn ends. Time is in seconds on any steady clock, so tests can drive it.
struct Endpointer {
    /// Without an analyzer, this much quiet ends the turn.
    static let silence = 1.5
    /// A pause this long is worth asking the analyzer about.
    static let candidate = 0.4
    /// "Not finished yet" holds the turn open for at most this much quiet.
    static let grace = 3.0

    enum Action: Equatable { case wait, analyze(pause: Int), end }

    private(set) var pause = 0
    private var lastSound = 0.0
    private var hasWords = false
    private var asked = false
    private var complete: Bool?

    /// Speech heard by the detector or new words from the recogniser.
    mutating func sound(at time: Double, words: Bool = false) {
        lastSound = time
        hasWords = hasWords || words
        (asked, complete) = (false, nil)
        pause += 1
    }

    mutating func tick(at time: Double, analyzing: Bool) -> Action {
        // Noise without a transcript never ends a turn: nothing would be sent.
        guard hasWords else { return .wait }
        let quiet = time - lastSound
        guard analyzing else { return quiet >= Self.silence ? .end : .wait }
        if quiet >= Self.grace { return .end }
        guard quiet >= Self.candidate else { return .wait }
        if complete == true { return .end }
        guard !asked else { return .wait }
        asked = true
        return .analyze(pause: pause)
    }

    /// An answer about a pause that sound has since ended is ignored. No answer falls back to silence.
    mutating func verdict(_ probability: Float?, pause answered: Int) {
        guard answered == pause else { return }
        if let probability { complete = probability >= 0.5 } else { complete = nil }
    }
}

/// Is someone making a sound: energy well above the room's own noise. Not a speech recogniser,
/// which is why words are still needed before anything is sent.
struct VoiceActivity {
    private var floor: Float = 0.005

    mutating func speech(_ samples: UnsafeBufferPointer<Float>) -> Bool {
        guard !samples.isEmpty else { return false }
        let level = (samples.reduce(0) { $0 + $1 * $1 } / Float(samples.count)).squareRoot()
        // The floor follows quiet at once and noise slowly.
        floor = level < floor ? level : floor * 1.01 + 0.000_01
        return level > max(floor * 3, 0.01)
    }
}

/// The last few seconds of the microphone at 16 kHz, in memory only, emptied after each turn.
final class AudioRing: @unchecked Sendable {
    private let lock = NSLock()
    private var samples: [Float] = []
    let capacity: Int

    init(capacity: Int = 8 * 16_000) { self.capacity = capacity }

    func append(_ new: UnsafeBufferPointer<Float>) {
        lock.lock()
        defer { lock.unlock() }
        samples.append(contentsOf: new)
        if samples.count > capacity { samples.removeFirst(samples.count - capacity) }
    }

    func latest() -> [Float] {
        lock.lock()
        defer { lock.unlock() }
        return samples
    }

    func clear() {
        lock.lock()
        defer { lock.unlock() }
        samples = []
    }
}

/// Talking over a reply is only safe where the speaker output can be cancelled out of the
/// microphone. HDMI, AirPlay, virtual and unknown outputs keep the button only.
func routeAllowsBargeIn(_ transport: UInt32) -> Bool {
    [kAudioDeviceTransportTypeBuiltIn, kAudioDeviceTransportTypeUSB,
     kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE].contains(transport)
}

func outputTransport() -> UInt32 {
    var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice,
                                             mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var device = AudioDeviceID(0)
    var size = UInt32(MemoryLayout<AudioDeviceID>.size)
    guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device) == noErr else { return 0 }
    address.mSelector = kAudioDevicePropertyTransportType
    var transport = UInt32(0)
    size = UInt32(MemoryLayout<UInt32>.size)
    return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &transport) == noErr ? transport : 0
}
