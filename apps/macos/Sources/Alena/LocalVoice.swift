import AVFoundation
import AlenaKit
import AppKit
import SwiftUI

/// The owner's voice settings as the daemon holds them.
struct VoiceSettings {
    var config: [String: Any]
    var revision: Int

    var enabled: Bool { config["enabled"] as? Bool == true }
    var profile: [String: Any] { config["profile"] as? [String: Any] ?? [:] }
    var model: String? { profile["tts_model_id"] as? String }
    /// The local voice speaks; otherwise the built-in Apple voice does.
    var local: Bool { enabled && model != nil }
    var interaction: [String: Any] { config["interaction"] as? [String: Any] ?? [:] }
    var autoRead: Bool { interaction["auto_read"] as? Bool == true }
    var autoSubmit: Bool { interaction["handsfree_auto_submit"] as? Bool == true }

    @MainActor static func load(_ store: AppStore) async -> VoiceSettings? {
        guard let out = await store.peek("voice.settings.get", [:]),
              let config = out["config"] as? [String: Any], let revision = out["revision"] as? Int else { return nil }
        return VoiceSettings(config: config, revision: revision)
    }
}

/// What the daemon says may be spoken for one committed reply.
@MainActor func speechSegments(_ store: AppStore, conversation: String, message: String) async -> [String] {
    let out = await store.raw("voice.speak", ["conversation_id": conversation, "message_id": message])
    return out?["segments"] as? [String] ?? []
}

/// One segment as samples from the local voice worker.
@MainActor func synthesize(_ store: AppStore, _ text: String) async -> AVAudioPCMBuffer? {
    guard let out = await store.raw("voice.synthesize", ["text": text]),
          let rate = out["sample_rate"] as? Double,
          let data = (out["pcm"] as? String).flatMap({ Data(base64Encoded: $0) }), data.count >= 2,
          let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1),
          let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(data.count / 2))
    else { return nil }
    buffer.frameLength = buffer.frameCapacity
    let samples = buffer.floatChannelData![0]
    data.withUnsafeBytes { raw in
        for i in 0..<data.count / 2 {
            samples[i] = Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768
        }
    }
    return buffer
}

/// Counts what the player still holds, so synthesis stays a little ahead and no more.
@MainActor final class PlayQueue {
    private(set) var waiting = 0

    func schedule(_ buffer: AVAudioPCMBuffer, on player: AVAudioPlayerNode) {
        waiting += 1
        player.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            Task { @MainActor in self?.waiting -= 1 }
        }
    }

    /// Returns false when `live` turned false while waiting.
    func wait(below limit: Int, while live: () -> Bool) async -> Bool {
        while waiting >= limit, live() { try? await Task.sleep(for: .milliseconds(50)) }
        return live()
    }
}

/// The speaker button: reads one reply or the Settings sample, and stops.
@MainActor final class ReadAloud: ObservableObject {
    static let shared = ReadAloud()
    /// The message id being read, or "preview".
    @Published private(set) var playing: String?

    /// Raised on every stop, so late audio from an older request is dropped.
    private var generation = 0
    private var engine: AVAudioEngine?
    private var player: AVAudioPlayerNode?
    private let apple = AVSpeechSynthesizer()

    private init() { onAudioInterruption { [weak self] in self?.stop() } }

    func read(_ store: AppStore, conversation: String, message: String) {
        start(store, message) { [once = Box(false)] in
            guard !once.v else { return nil }
            once.v = true
            return await speechSegments(store, conversation: conversation, message: message)
        }
    }

    func preview(_ store: AppStore, _ text: String) {
        start(store, "preview") { [once = Box(false)] in
            guard !once.v else { return nil }
            once.v = true
            return [text]
        }
    }

    /// Reads the answer to one message the owner just sent, sentence by sentence as it is written.
    func follow(_ store: AppStore, conversation: String, question: String) {
        let said = Box<[String]>([])
        let done = Box(false)
        start(store, question) {
            guard !done.v else { return nil }
            try? await Task.sleep(for: .milliseconds(400))
            func unsaid(_ all: [String]) -> [String] {
                let next = Array(all.dropFirst(zip(all, said.v).prefix { $0 == $1 }.count))
                said.v = all
                return next
            }
            let ask = ["conversation_id": conversation, "message_id": question]
            if let out = await store.peek("voice.speak", ask), out["final"] as? Bool == false {
                // The last sentence may still grow.
                return unsaid(Array((out["segments"] as? [String] ?? []).dropLast()))
            }
            let messages = await store.fetch(ConversationDetail.self, "conversations.get", ["conversation_id": conversation])?.messages ?? []
            guard let at = messages.firstIndex(where: { $0.id == question }) else {
                done.v = true
                return []
            }
            if let reply = messages.dropFirst(at + 1).first(where: { $0.senderKind != "owner" }) {
                done.v = true
                return unsaid(await speechSegments(store, conversation: conversation, message: reply.id))
            }
            done.v = !["queued", "claimed"].contains(messages[at].status)
            return []
        }
    }

    func stop() {
        generation += 1
        player?.stop()
        engine?.stop()
        apple.stopSpeaking(at: .immediate)
        (engine, player, playing) = (nil, nil, nil)
    }

    private func start(_ store: AppStore, _ name: String, _ next: @escaping () async -> [String]?) {
        stop()
        playing = name
        let mine = generation
        Task { await play(store, next, mine) }
    }

    /// Plays the batches `next` hands over until it returns nil or the owner stops.
    private func play(_ store: AppStore, _ next: () async -> [String]?, _ mine: Int) async {
        let live = { mine == self.generation }
        let settings = await VoiceSettings.load(store)
        let pause = settings?.profile["pause_ms"] as? Int ?? 180
        let queue = PlayQueue()
        while live(), let segments = await next() {
            for text in segments where live() {
                if settings?.local != true {
                    let utterance = AVSpeechUtterance(string: text)
                    utterance.voice = appleVoice()
                    apple.speak(utterance)
                    continue
                }
                guard await queue.wait(below: 3, while: live),
                      let buffer = await synthesize(store, text), live() else { continue }
                if engine == nil {
                    let engine = AVAudioEngine()
                    let player = AVAudioPlayerNode()
                    engine.attach(player)
                    engine.connect(player, to: engine.mainMixerNode, format: buffer.format)
                    do { try engine.start() } catch {
                        store.errorMessage = error.localizedDescription
                        return stop()
                    }
                    player.play()
                    (self.engine, self.player) = (engine, player)
                }
                if let player {
                    queue.schedule(buffer, on: player)
                    if let gap = silence(pause, buffer.format) { queue.schedule(gap, on: player) }
                }
            }
        }
        while live(), apple.isSpeaking { try? await Task.sleep(for: .milliseconds(100)) }
        _ = await queue.wait(below: 1, while: live)
        if live() { stop() }
    }
}

/// Sleep, screen lock and switching user end whatever is listening or speaking.
@MainActor func onAudioInterruption(_ stop: @escaping @MainActor () -> Void) {
    let workspace = NSWorkspace.shared.notificationCenter
    for (center, name) in [(workspace, NSWorkspace.willSleepNotification),
                           (workspace, NSWorkspace.sessionDidResignActiveNotification),
                           (DistributedNotificationCenter.default(), Notification.Name("com.apple.screenIsLocked"))] {
        // Both owners live as long as the app, or check for themselves that they still do.
        _ = center.addObserver(forName: name, object: nil, queue: .main) { _ in MainActor.assumeIsolated { stop() } }
    }
}

/// The default Apple voice is the small one even when a better one has been downloaded.
func appleVoice() -> AVSpeechSynthesisVoice? {
    AVSpeechSynthesisVoice.speechVoices().filter { $0.language == "id-ID" }.max { $0.quality.rawValue < $1.quality.rawValue }
}

func silence(_ milliseconds: Int, _ format: AVAudioFormat) -> AVAudioPCMBuffer? {
    let frames = AVAudioFrameCount(Double(milliseconds) / 1000 * format.sampleRate)
    guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames) else { return nil }
    buffer.frameLength = frames
    buffer.floatChannelData![0].initialize(repeating: 0, count: Int(frames))
    return buffer
}

/// Settings > Voice. Controls only what the engine can really do.
struct VoiceSection: View {
    @EnvironmentObject var store: AppStore
    @ObservedObject private var reader = ReadAloud.shared
    @StateObject private var settings = Box<VoiceSettings?>(nil)
    @StateObject private var models = Box<[[String: Any]]>([])
    @StateObject private var sample = Box("Hai, ini suara Alena. Hari ini kamu punya tiga agenda.")
    @StateObject private var installing = Box(false)
    @StateObject private var asking = Box<[String: Any]?>(nil)

    var body: some View {
        Section(L("Voice", "Suara")) {
            if let current = settings.v {
                Toggle(L("Local voice (runs on this Mac)", "Suara lokal (diproses di Mac ini)"), isOn: flag(current, ["enabled"]))
                ForEach(models.v.indices, id: \.self) { i in model(models.v[i], current) }
                Toggle(L("Read the answer aloud as it arrives", "Bacakan jawaban saat tiba"), isOn: flag(current, ["interaction", "auto_read"]))
                Toggle(L("Talking sends by itself after a pause", "Saat ngobrol, kirim sendiri setelah jeda"), isOn: handsfree(current))
                if current.autoSubmit {
                    Toggle(L("Talk over the voice to stop it", "Bicara untuk memotong suara"), isOn: flag(current, ["interaction", "barge_in"]))
                }
                Text(L("Off: what you say appears in the message box, and you send it.", "Mati: ucapanmu muncul di kotak pesan, kamu yang mengirim."))
                    .font(.caption).foregroundStyle(.secondary)
                Text(L("Without a local voice, the built-in Apple voice reads. The assistant itself may still need the network.",
                       "Tanpa suara lokal, suara bawaan Apple yang membaca. Asisten sendiri tetap bisa butuh jaringan."))
                    .font(.caption).foregroundStyle(.secondary)
                Picker(L("Style", "Gaya"), selection: Binding(
                    get: { current.profile["preset"] as? String ?? "friendly" },
                    set: { preset in
                        let shape: [String: (Double, Int)] = ["friendly": (1.0, 180), "professional": (1.0, 220), "calm": (0.9, 350), "playful": (1.05, 150)]
                        guard let (rate, pause) = shape[preset] else { return }
                        save(current) { $0.set(["profile", "preset"], preset); $0.set(["profile", "rate"], rate); $0.set(["profile", "pause_ms"], pause) }
                    })) {
                    Text(L("Friendly", "Ramah")).tag("friendly")
                    Text(L("Professional", "Profesional")).tag("professional")
                    Text(L("Calm", "Tenang")).tag("calm")
                    Text(L("Playful", "Santai ceria")).tag("playful")
                }
                Stepper(value: Binding(get: { current.profile["rate"] as? Double ?? 1 },
                                       set: { rate in save(current) { $0.set(["profile", "rate"], (rate * 100).rounded() / 100) } }),
                        in: 0.7...1.3, step: 0.05) {
                    Text(L("Speed", "Kecepatan") + String(format: " %.2f×", current.profile["rate"] as? Double ?? 1))
                }
                Stepper(value: Binding(get: { current.profile["pause_ms"] as? Int ?? 180 },
                                       set: { pause in save(current) { $0.set(["profile", "pause_ms"], pause) } }),
                        in: 0...1000, step: 50) {
                    Text(L("Pause between sentences", "Jeda antar kalimat") + " \(current.profile["pause_ms"] as? Int ?? 180) ms")
                }
                Text(L("This voice has one tone: emotion and pitch cannot be changed.", "Suara ini hanya punya satu nada: emosi dan pitch tidak bisa diubah."))
                    .font(.caption).foregroundStyle(.secondary)
                HStack {
                    TextField(L("Sample text", "Contoh teks"), text: $sample.v).accessibilityLabel(L("Sample text", "Contoh teks"))
                    if reader.playing == "preview" {
                        Button(L("Stop", "Berhenti")) { reader.stop() }
                    } else {
                        Button(L("Play sample", "Putar contoh")) { reader.preview(store, String(sample.v.prefix(400))) }.disabled(sample.v.isEmpty)
                    }
                }
            }
        }
        .task(id: store.revision) { await load() }
        .confirmationDialog(L("Download this voice?", "Unduh suara ini?"),
                            isPresented: Binding(get: { asking.v != nil }, set: { if !$0 { asking.v = nil } })) {
            Button(L("Download", "Unduh")) { if let model = asking.v { install(model) } }
        } message: {
            let size = (asking.v?["bytes"] as? Int ?? 0) / 1_000_000
            Text(verbatim: L("\(size) MB from huggingface.co and github.com, checked against pinned hashes. \(asking.v?["license"] as? String ?? "")",
                             "\(size) MB dari huggingface.co dan github.com, dicek dengan hash yang dikunci. \(asking.v?["license"] as? String ?? "")"))
        }
    }

    @ViewBuilder private func model(_ model: [String: Any], _ current: VoiceSettings) -> some View {
        let id = model["id"] as? String ?? ""
        HStack {
            VStack(alignment: .leading) {
                Text(verbatim: model["name"] as? String ?? id)
                Text(verbatim: model["license"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            if installing.v {
                ProgressView().controlSize(.small)
                Text(L("Downloading and checking…", "Mengunduh dan memeriksa…"))
            } else if model["installed"] as? Bool != true {
                Button(L("Install…", "Pasang…")) { asking.v = model }
            } else if current.model == id {
                Text(L("In use", "Dipakai")).foregroundStyle(.secondary)
                Button(L("Stop using", "Lepas")) { save(current) { $0.set(["profile", "tts_model_id"], NSNull()) } }
            } else {
                Button(L("Use", "Pakai")) { save(current) { $0.set(["profile", "tts_model_id"], id) } }
                Button(L("Remove", "Hapus"), role: .destructive) {
                    Task { await store.send("voice.models.remove", ["model_id": id]); await load() }
                }
            }
        }
    }

    private func flag(_ current: VoiceSettings, _ path: [String]) -> Binding<Bool> {
        Binding(get: {
            let parent = path.dropLast().reduce(current.config) { $0[$1] as? [String: Any] ?? [:] }
            return parent[path.last ?? ""] as? Bool == true
        }, set: { on in save(current) { $0.set(path, on) } })
    }

    /// The contract allows sending by itself only in hands-free mode.
    private func handsfree(_ current: VoiceSettings) -> Binding<Bool> {
        Binding(get: { current.autoSubmit }, set: { on in
            save(current) { $0.set(["interaction", "mic_mode"], on ? "hands_free" : "off"); $0.set(["interaction", "handsfree_auto_submit"], on); if !on { $0.set(["interaction", "barge_in"], false) } }
        })
    }

    private func save(_ current: VoiceSettings, _ change: (inout [String: Any]) -> Void) {
        var config = current.config
        change(&config)
        Task {
            // A conflict is reported by the store; reloading shows what is really saved.
            await store.send("voice.settings.update", ["expected_revision": current.revision, "config": config])
            await load()
        }
    }

    private func install(_ model: [String: Any]) {
        let id = model["id"] as? String ?? ""
        installing.v = true
        Task {
            await store.send("voice.models.prepare", ["model_id": id, "consent": true])
            installing.v = false
            await load()
        }
    }

    private func load() async {
        settings.v = await VoiceSettings.load(store)
        models.v = await store.peek("voice.models.list", [:])?["items"] as? [[String: Any]] ?? []
    }
}

extension [String: Any] {
    mutating func set(_ path: [String], _ value: Any) {
        guard let first = path.first else { return }
        if path.count == 1 {
            self[first] = value
        } else {
            var child = self[first] as? [String: Any] ?? [:]
            child.set(Array(path.dropFirst()), value)
            self[first] = child
        }
    }
}

struct SpeakButton: View {
    @EnvironmentObject var store: AppStore
    @ObservedObject private var reader = ReadAloud.shared
    let conversation: String
    let message: String

    var body: some View {
        let playing = reader.playing == message
        Button(playing ? L("Stop reading", "Berhenti membaca") : L("Read aloud", "Bacakan"),
               systemImage: playing ? "stop.circle" : "speaker.wave.2") {
            playing ? reader.stop() : reader.read(store, conversation: conversation, message: message)
        }
        .labelStyle(.iconOnly).buttonStyle(.borderless)
        .help(playing ? L("Stop reading", "Berhenti membaca") : L("Read aloud", "Bacakan"))
    }
}
