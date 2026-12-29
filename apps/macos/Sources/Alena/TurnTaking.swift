import AVFoundation
#if os(macOS)
import CoreAudio
#endif

/// Judges whether the last pause ended the owner's turn. It runs inside the app: the microphone
/// never leaves this process.
protocol TurnAnalyzer: Sendable {
    /// The probability that the turn is complete, from the latest 16 kHz mono samples; nil when it
    /// cannot say.
    func completion(_ samples: [Float]) async -> Float?
}

/// Calibration of the end of a turn, in seconds. The defaults are proposals: nobody has measured them
/// on Indonesian speech yet. `interaction.turn_tuning` in the voice settings overrides them, and
/// `TurnEvaluationTests` compares choices on labelled recordings.
struct TurnTuning: Equatable {
    /// A pause this long is worth asking the analyzer about.
    var candidate = 0.4
    /// Without an answer from an analyzer, this much quiet ends the turn.
    var silence = 1.5
    /// However unfinished it sounds, this much quiet ends the turn.
    var grace = 3.0

    init() {}

    init(_ config: [String: Any]?) {
        func seconds(_ key: String) -> Double? { (config?[key] as? Int).map { Double($0) / 1000 } }
        candidate = seconds("candidate_ms") ?? candidate
        silence = max(candidate, seconds("silence_ms") ?? silence)
        grace = max(silence, seconds("grace_ms") ?? grace)
    }
}

/// What the words so far say about whether more is coming.
enum TurnCue: Equatable {
    case open
    /// A whole answer in a word: "iya", "oke".
    case short
    /// Ends on a filler or a joining word: "eee", "dan", "karena".
    case dangling
}

private func words(_ text: String) -> [String] {
    text.lowercased().split { !$0.isLetter && !$0.isNumber && $0 != "-" }.map(String.init)
}

private func isFiller(_ word: String) -> Bool {
    word == "anu" || word.wholeMatch(of: #/e+h*|e+m+|a+h*m+|h+m+|u+h*m*/#) != nil
}

private let affirmations: Set<String> = [
    "iya", "ya", "yap", "oke", "ok", "okay", "sip", "betul", "benar", "baik", "boleh", "lanjut", "setuju",
    "tidak", "nggak", "enggak", "gak", "jangan", "belum", "sudah", "yes", "no", "yeah", "right",
]
private let joiners: Set<String> = [
    "dan", "atau", "terus", "lalu", "kemudian", "tapi", "tetapi", "karena", "kalau", "supaya", "sehingga", "yang",
    "untuk", "dengan", "ke", "di", "dari", "pada", "bahwa", "seperti", "misalnya",
    "and", "or", "but", "because", "if", "the", "a", "to", "with", "of", "for",
]

func turnCue(_ text: String) -> TurnCue {
    let all = words(text)
    guard let last = all.last else { return .open }
    if isFiller(last) || joiners.contains(last) { return .dangling }
    return all.count <= 2 && all.allSatisfy(affirmations.contains) ? .short : .open
}

/// When a turn ends. Time is in seconds on any steady clock, so tests can drive it. How much quiet it
/// takes is not one threshold: it follows the analyzer's confidence, the last words, and how long
/// this speaker has paused earlier in the same turn.
struct Endpointer {
    enum Action: Equatable { case wait, analyze(pause: Int), end }
    private enum Answer: Equatable { case none, unknown, probability(Double) }

    var tuning = TurnTuning()
    private(set) var pause = 0
    private(set) var lastSound = 0.0
    private var hasWords = false
    private var asked = false
    private var answer = Answer.none
    /// The longest pause after which this turn went on.
    private var longest = 0.0

    init(_ tuning: TurnTuning = TurnTuning()) { self.tuning = tuning }

    /// Speech heard by the detector or new words from the recogniser.
    mutating func sound(at time: Double, words: Bool = false) {
        // Words arrive late, so only the detector says when a pause was broken.
        if hasWords, !words, time - lastSound >= tuning.candidate { longest = max(longest, time - lastSound) }
        lastSound = time
        hasWords = hasWords || words
        (asked, answer) = (false, .none)
        pause += 1
    }

    /// The recogniser that works in pauses has words. They are old by then, so they break no pause.
    mutating func words() { hasWords = true }

    /// For the next turn. The count goes on, so a late answer about this turn matches nothing.
    func next() -> Endpointer {
        var fresh = Endpointer(tuning)
        fresh.pause = pause + 1
        return fresh
    }

    /// The quiet that ends the turn now.
    func needed(analyzing: Bool, cue: TurnCue) -> Double {
        var need: Double
        switch answer {
        case .probability(let p): need = tuning.grace - (tuning.grace - tuning.candidate) * p
        case .none where analyzing: need = tuning.grace
        case .none, .unknown: need = tuning.silence
        }
        need = max(need, longest * 1.3)
        switch cue {
        case .dangling: need = tuning.grace
        case .short: need = min(need, max(tuning.candidate, tuning.silence / 2))
        case .open: break
        }
        return min(need, tuning.grace)
    }

    mutating func tick(at time: Double, analyzing: Bool, cue: TurnCue = .open) -> Action {
        // Noise without a transcript never ends a turn: nothing would be sent.
        guard hasWords else { return .wait }
        let quiet = time - lastSound
        if quiet >= needed(analyzing: analyzing, cue: cue) { return .end }
        guard analyzing, !asked, quiet >= tuning.candidate else { return .wait }
        asked = true
        return .analyze(pause: pause)
    }

    /// An answer about a pause that sound has since ended is ignored. No answer falls back to silence.
    mutating func verdict(_ probability: Float?, pause answered: Int) {
        guard answered == pause else { return }
        answer = probability.map { .probability(Double(min(max($0, 0), 1))) } ?? .unknown
    }
}

/// The words of one turn, and which part of the recording has already been handed over.
struct Transcript {
    private var finals = ""
    private var partial = ""
    private var submitted = 0.0
    private var heardUntil = 0.0

    var text: String { (finals + partial).trimmingCharacters(in: .whitespacesAndNewlines) }

    /// False for a late result about audio that was already handed over.
    mutating func hear(_ text: String, final: Bool, until: Double) -> Bool {
        guard until > submitted else { return false }
        heardUntil = max(heardUntil, until)
        if final {
            finals += text
            partial = ""
        } else {
            partial = text
        }
        return true
    }

    /// Keeps only what this result says: what came before it was the reply itself.
    mutating func restart(with text: String, final: Bool) {
        (finals, partial) = final ? (text, "") : ("", text)
    }

    /// Hands the text over once; the same audio is never heard again.
    mutating func take() -> String {
        defer { (finals, partial, submitted) = ("", "", heardUntil) }
        return text
    }
}

/// Is this the owner talking over a reply? Not when it is mostly the reply coming back through the
/// microphone, and not when it is only "iya" or "hmm".
func interrupts(_ heard: String, over spoken: String) -> Bool {
    let said = Set(words(spoken))
    let new = words(heard)
    let own = new.filter { !said.contains($0) }
    if own.contains(where: ["stop", "berhenti", "tunggu", "sebentar", "cukup", "diam", "wait"].contains) { return true }
    let meant = new.filter { !isFiller($0) && !affirmations.contains($0) }
    return meant.count >= 2 && Double(own.count) > Double(new.count) * 0.4
}

/// Mostly words that were just read aloud: the reply coming back, not an answer to it.
func echoes(_ heard: String, of spoken: String) -> Bool {
    let said = Set(words(spoken))
    let new = words(heard)
    return new.count >= 3 && Double(new.filter(said.contains).count) >= Double(new.count) * 0.8
}

/// Is someone making a sound: energy well above the room's own noise. Not a speech recogniser,
/// which is why words are still needed before anything is sent.
struct VoiceActivity {
    private var floor: Float = 0.005
    private var speaking = false

    mutating func speech(_ samples: UnsafeBufferPointer<Float>) -> Bool {
        guard !samples.isEmpty else { return false }
        let level = (samples.reduce(0) { $0 + $1 * $1 } / Float(samples.count)).squareRoot()
        // The floor follows quiet at once and noise slowly.
        floor = level < floor ? level : floor * 1.01 + 0.000_01
        // Easier to stay in speech than to enter it, so a soft syllable does not look like a pause.
        speaking = level > (speaking ? max(floor * 2, 0.007) : max(floor * 3, 0.01))
        return speaking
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

/// The turn being spoken at 16 kHz, for a recogniser that takes it whole and only in pauses. In memory
/// only. Written by the audio thread, read by the session.
final class TurnRecorder: @unchecked Sendable {
    private static let rate = 16_000
    /// Kept before the first sound, so that its first syllable is not cut.
    private static let lead = rate * 2 / 5
    /// A pause this long is worth recognising; most turns end in one.
    private static let pause = rate / 4
    /// Shorter sounds are clicks.
    private static let least = rate / 5
    private static let most = 30 * rate

    private let lock = NSLock()
    private var samples: [Float] = []
    /// Positions in the whole recording, in samples.
    private var start = 0
    private var spokenUntil = 0
    private var covered = 0
    private var voiced = 0
    private var voicedNew = 0

    /// How long the turn already is; nothing before somebody speaks.
    var seconds: Double { lock.withLock { voiced == 0 ? 0 : Double(samples.count) / Double(Self.rate) } }

    func append(_ new: UnsafeBufferPointer<Float>, speech: Bool) {
        lock.withLock {
            samples.append(contentsOf: new)
            if speech {
                spokenUntil = start + samples.count
                voiced += new.count
                voicedNew += new.count
            } else if voiced == 0 {
                drop(samples.count - Self.lead)
            }
            // The session closes a turn long before this.
            drop(samples.count - 2 * Self.most)
        }
    }

    /// The turn so far, when it holds speech nobody has recognised yet: in a pause, at once when
    /// `now`, and after half a second of voice when `soon`.
    func due(now: Bool = false, soon: Bool = false) -> (samples: [Float], until: Double)? {
        lock.withLock {
            let end = start + samples.count
            guard voiced >= Self.least, spokenUntil > covered,
                  now || end - spokenUntil >= Self.pause || (soon && voicedNew >= Self.rate / 2) else { return nil }
            let piece = Array(samples.prefix(min(Self.most, spokenUntil + Self.pause - start)))
            (covered, voicedNew) = (start + piece.count, 0)
            return (piece, Double(covered) / Double(Self.rate))
        }
    }

    /// Drops what was recognised; speech after it begins the next turn. Or drops everything.
    func forget(everything: Bool) {
        lock.withLock {
            let end = start + samples.count
            drop((everything ? end : min(covered, end)) - start)
            voiced = everything ? 0 : max(0, spokenUntil - covered)
            voicedNew = voiced
        }
    }

    private func drop(_ count: Int) {
        guard count > 0 else { return }
        samples.removeFirst(count)
        start += count
    }
}

/// Samples as the Mac takes them: 16-bit little-endian.
func pcm16(_ samples: [Float]) -> Data {
    var out = Data(capacity: samples.count * 2)
    for sample in samples {
        withUnsafeBytes(of: Int16(max(-1, min(1, sample)) * 32767).littleEndian) { out.append(contentsOf: $0) }
    }
    return out
}

#if os(iOS)
/// Where the sound comes out, as far as the audio session says.
struct AudioRoute: Equatable {
    var headphones = false
    /// The phone's own speaker or something worn; AirPlay, HDMI and car speakers keep the button only.
    var allowsBargeIn = false

    /// Seconds of unbroken sound that count as a person: longer where the reply may leak back in.
    var sustained: Double { headphones ? 0.2 : 0.3 }

    static func current() -> AudioRoute {
        let ports = AVAudioSession.sharedInstance().currentRoute.outputs.map(\.portType)
        // Bluetooth does not say whether it is a headset or a speaker.
        let known: [AVAudioSession.Port] = [.headphones, .builtInSpeaker, .builtInReceiver, .bluetoothHFP, .bluetoothLE]
        return AudioRoute(headphones: ports == [.headphones], allowsBargeIn: !ports.isEmpty && ports.allSatisfy(known.contains))
    }
}
#else
/// Where the sound comes out, as far as Core Audio says.
struct AudioRoute: Equatable {
    var transport: UInt32
    /// Known to be headphones. Bluetooth does not say whether it is a headset or a speaker.
    var headphones = false

    /// Talking over a reply is only tried where the output can be cancelled out of the microphone.
    /// HDMI, AirPlay, virtual and unknown outputs keep the button only.
    var allowsBargeIn: Bool {
        [kAudioDeviceTransportTypeBuiltIn, kAudioDeviceTransportTypeUSB,
         kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE].contains(transport)
    }

    /// Seconds of unbroken sound that count as a person: longer where the reply may leak back in.
    var sustained: Double { headphones ? 0.2 : 0.3 }

    static func current() -> AudioRoute {
        func read(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope) -> UInt32? {
            var address = AudioObjectPropertyAddress(mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain)
            var value = UInt32(0)
            var size = UInt32(MemoryLayout<UInt32>.size)
            return AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value) == noErr ? value : nil
        }
        guard let device = read(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal) else {
            return AudioRoute(transport: 0)
        }
        // 'hdpn': the headphone jack of a built-in output.
        return AudioRoute(transport: read(device, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal) ?? 0,
                          headphones: read(device, kAudioDevicePropertyDataSource, kAudioDevicePropertyScopeOutput) == 0x6864_706E)
    }
}
#endif
