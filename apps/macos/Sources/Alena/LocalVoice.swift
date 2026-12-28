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
    var bargeIn: Bool { interaction["barge_in"] as? Bool == true }
    var smartTurn: Bool { interaction["smart_turn"] as? Bool == true }
    var mode: String { interaction["mic_mode"] as? String ?? "off" }
    var appleFallback: Bool { profile["apple_fallback"] as? Bool == true }
    var bufferSeconds: Double { Double((config["resources"] as? [String: Any])?["max_audio_buffer_ms"] as? Int ?? 3000) / 1000 }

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
    let began = ContinuousClock.now
    defer { VoiceTrace.note("synthesis", since: began) }
    guard let out = await store.raw("voice.synthesize", ["text": text]),
          let rate = out["sample_rate"] as? Double, (8_000...48_000).contains(rate),
          // 4 MiB of samples is under 5.6 MB of base64: refuse more before decoding it.
          let encoded = out["pcm"] as? String, encoded.utf8.count <= 5_600_000,
          let data = Data(base64Encoded: encoded), data.count >= 2, data.count % 2 == 0,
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

/// Counts what the player still holds, in seconds and bytes, so synthesis stays a little ahead and no more.
@MainActor final class PlayQueue {
    /// The same ceiling as one reply of the voice worker.
    static let maxBytes = 4 * 1024 * 1024
    private(set) var seconds = 0.0
    private(set) var bytes = 0

    func schedule(_ buffer: AVAudioPCMBuffer, on player: AVAudioPlayerNode) {
        let length = Double(buffer.frameLength) / buffer.format.sampleRate
        let size = Int(buffer.frameLength) * Int(buffer.format.streamDescription.pointee.mBytesPerFrame)
        add(length, size)
        player.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            Task { @MainActor in self?.add(-length, -size) }
        }
    }

    func add(_ length: Double, _ size: Int) {
        seconds += length
        bytes += size
    }

    /// Waits until less than `limit` seconds are queued. One segment may be longer than the limit;
    /// the next is then held back until it has mostly played. False when `live` turned false.
    func wait(below limit: Double, while live: () -> Bool) async -> Bool {
        while seconds >= limit || bytes >= Self.maxBytes, live() { try? await Task.sleep(for: .milliseconds(50)) }
        return live()
    }
}

/// Text in pieces no longer than the voice worker takes.
func pieces(_ text: String, _ limit: Int = 400) -> [String] {
    var out: [String] = []
    var current = ""
    // Counted in Unicode scalars, as the daemon counts.
    func length(_ s: String) -> Int { s.unicodeScalars.count }
    for word in text.split(whereSeparator: \.isWhitespace) {
        var word = String(word)
        if !current.isEmpty, length(current) + length(word) + 1 > limit {
            out.append(current)
            current = ""
        }
        while length(word) > limit {
            out.append(String(String.UnicodeScalarView(word.unicodeScalars.prefix(limit))))
            word = String(String.UnicodeScalarView(word.unicodeScalars.dropFirst(limit)))
        }
        current += current.isEmpty ? word : " " + word
    }
    if !current.isEmpty { out.append(current) }
    return out
}

/// Where speech comes out while a voice session holds the microphone: the session's own engine,
/// so echo cancellation hears it.
struct SpeechHost {
    let player: AVAudioPlayerNode
    let format: AVAudioFormat
    let began: @MainActor () -> Void
    let ended: @MainActor () -> Void
}

/// One utterance. Stopping it turns `live` off, so late audio from it is dropped everywhere.
final class Utterance: @unchecked Sendable {
    let generation: Int
    var live = true
    /// Set when the Apple voice has rendered its last buffer into the host.
    var rendered = false
    init(_ generation: Int) { self.generation = generation }
}

/// The only owner of speech output: the speaker button, auto-read, the Settings sample and voice
/// mode all speak through here, so one voice plays at a time.
@MainActor final class ReadAloud: ObservableObject {
    static let shared = ReadAloud()
    /// The message id being read, "preview" or "voice".
    @Published private(set) var playing: String?
    /// Why the last utterance was cut short or changed voice.
    @Published private(set) var problem = ""

    var host: SpeechHost? { willSet { stop() } }
    private var current = Utterance(0)
    private var engine: AVAudioEngine?
    private var player: AVAudioPlayerNode?
    private var apple = AVSpeechSynthesizer()

    private init() { onAudioInterruption { [weak self] in self?.stop() } }

    func read(_ store: AppStore, conversation: String, message: String) {
        start(store, message) { [once = Box(false)] in
            guard !once.v else { return nil }
            once.v = true
            return await speechSegments(store, conversation: conversation, message: message)
        }
    }

    func preview(_ store: AppStore, _ text: String) { say(store, [text], as: "preview") }

    func say(_ store: AppStore, _ segments: [String], as name: String = "voice") {
        let segments = segments.flatMap { pieces($0) }
        guard !segments.isEmpty else { return stop() }
        start(store, name) { [once = Box(false)] in
            guard !once.v else { return nil }
            once.v = true
            return segments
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
        let began = ContinuousClock.now
        current.live = false
        current = Utterance(current.generation + 1)
        apple.stopSpeaking(at: .immediate)
        apple = AVSpeechSynthesizer()
        player?.stop()
        engine?.stop()
        (engine, player) = (nil, nil)
        guard playing != nil else { return }
        playing = nil
        host?.player.stop()
        host?.ended()
        VoiceTrace.note("stop", since: began)
    }

    private func start(_ store: AppStore, _ name: String, _ next: @escaping () async -> [String]?) {
        stop()
        problem = ""
        playing = name
        host?.began()
        let mine = current
        Task { await play(store, next, mine) }
    }

    /// Plays the batches `next` hands over until it returns nil or the owner stops.
    private func play(_ store: AppStore, _ next: () async -> [String]?, _ mine: Utterance) async {
        let began = ContinuousClock.now
        let live = { mine.live }
        let settings = await VoiceSettings.load(store)
        var local = settings?.local == true
        let pause = settings?.profile["pause_ms"] as? Int ?? 180
        let ahead = settings?.bufferSeconds ?? 3
        let queue = PlayQueue()
        var audible = false
        func heard() {
            if !audible { VoiceTrace.note("first_audio", since: began) }
            audible = true
        }
        while live(), let segments = await next() {
            var rest = segments[...]
            while local, live(), let text = rest.first {
                guard await queue.wait(below: ahead, while: live) else { break }
                guard let buffer = await synthesize(store, text) else {
                    guard live() else { break }
                    VoiceTrace.note("synthesis_failed")
                    // Never change voice in the middle of an utterance: the owner's fallback covers
                    // one only from its start.
                    guard !audible, settings?.appleFallback == true else {
                        problem = L("The local voice failed. Try again.", "Suara lokal gagal. Coba lagi.")
                        return stop()
                    }
                    problem = L("The local voice failed; the Apple voice is reading.", "Suara lokal gagal; suara Apple yang membaca.")
                    VoiceTrace.note("apple_fallback")
                    local = false
                    break
                }
                guard live() else { break }
                if let host {
                    guard let converter = AVAudioConverter(from: buffer.format, to: host.format),
                          let converted = convertAudio(buffer, with: converter, to: host.format) else { return stop() }
                    host.player.play()
                    queue.schedule(converted, on: host.player)
                    if let gap = silence(pause, host.format) { queue.schedule(gap, on: host.player) }
                } else {
                    guard let player = output(store, buffer.format) else { return }
                    queue.schedule(buffer, on: player)
                    if let gap = silence(pause, buffer.format) { queue.schedule(gap, on: player) }
                }
                heard()
                rest = rest.dropFirst()
            }
            guard !local, live(), !rest.isEmpty else { continue }
            heard()
            let utterance = AVSpeechUtterance(string: rest.joined(separator: " "))
            utterance.voice = appleVoice()
            if let host {
                mine.rendered = false
                host.player.play()
                Self.render(utterance, with: apple, into: host, for: mine)
                // Rendering is faster than speech; a voice that never says it ended must not keep
                // the microphone shut.
                let deadline = ContinuousClock.now + .seconds(10 + utterance.speechString.count / 8)
                while live(), !mine.rendered {
                    guard ContinuousClock.now < deadline else { return stop() }
                    try? await Task.sleep(for: .milliseconds(50))
                }
            } else {
                apple.speak(utterance)
            }
        }
        while live(), apple.isSpeaking, host == nil { try? await Task.sleep(for: .milliseconds(100)) }
        // The host hears about the end only once the last sample has really been played.
        if let host, live(), let tail = silence(300, host.format) {
            host.player.play()
            queue.schedule(tail, on: host.player)
        }
        _ = await queue.wait(below: 0.001, while: live)
        if live() { stop() }
    }

    private func output(_ store: AppStore, _ format: AVAudioFormat) -> AVAudioPlayerNode? {
        if let player { return player }
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        do { try engine.start() } catch {
            store.errorMessage = error.localizedDescription
            stop()
            return nil
        }
        player.play()
        (self.engine, self.player) = (engine, player)
        return player
    }

    /// The Apple voice into the session's player, buffer by buffer, on the synthesizer's thread.
    nonisolated private static func render(_ utterance: AVSpeechUtterance, with synthesizer: AVSpeechSynthesizer, into host: SpeechHost, for mine: Utterance) {
        let (player, target) = (host.player, host.format)
        var converter: AVAudioConverter?
        synthesizer.write(utterance) { buffer in
            guard let pcm = buffer as? AVAudioPCMBuffer else { return }
            // An empty buffer ends the utterance.
            guard pcm.frameLength > 0 else { return DispatchQueue.main.async { mine.rendered = true } }
            if converter == nil { converter = AVAudioConverter(from: pcm.format, to: target) }
            if let converter, let converted = convertAudio(pcm, with: converter, to: target) {
                // Checked and scheduled where `stop` runs, so nothing lands after a stop.
                DispatchQueue.main.async { if mine.live { player.scheduleBuffer(converted) } }
            }
        }
    }
}

func convertAudio(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter, to target: AVAudioFormat) -> AVAudioPCMBuffer? {
    let size = AVAudioFrameCount(Double(buffer.frameLength) * target.sampleRate / buffer.format.sampleRate) + 32
    guard let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: size) else { return nil }
    var used = false
    converter.convert(to: out, error: nil) { _, status in
        if used {
            status.pointee = .noDataNow
            return nil
        }
        used = true
        status.pointee = .haveData
        return buffer
    }
    return out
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
    /// The model this view asked to install, until the call returns.
    @StateObject private var installing = Box<String?>(nil)
    @StateObject private var asking = Box<[String: Any]?>(nil)

    var body: some View {
        Section(L("Voice", "Suara")) {
            if let current = settings.v {
                Toggle(L("Local voice (runs on this Mac)", "Suara lokal (diproses di Mac ini)"), isOn: flag(current, ["enabled"]))
                ForEach(models.v.indices, id: \.self) { i in model(models.v[i], current) }
                Toggle(L("Judge pauses with Smart Turn (experimental)", "Nilai jeda dengan Smart Turn (eksperimental)"), isOn: flag(current, ["interaction", "smart_turn"]))
                    .disabled(!current.smartTurn && !models.v.contains { $0["kind"] as? String == "turn" && $0["installed"] as? Bool == true })
                Text(L("For Review first and Hands-free: it listens for whether you have finished, on this Mac. Off or not installed: a pause of 1.5 seconds ends the turn.",
                       "Untuk Periksa dulu dan Tanpa tangan: menilai di Mac ini apakah kamu sudah selesai bicara. Mati atau belum terpasang: jeda 1,5 detik mengakhiri giliran."))
                    .font(.caption).foregroundStyle(.secondary)
                Toggle(L("Read the answer aloud as it arrives", "Bacakan jawaban saat tiba"), isOn: flag(current, ["interaction", "auto_read"]))
                Picker(L("Conversation mode", "Mode percakapan"), selection: conversationMode(current)) {
                    Text(L("Push to talk", "Tekan untuk bicara")).tag("push_to_talk")
                    Text(L("Review first", "Periksa dulu")).tag("review")
                    Text(L("Hands-free", "Tanpa tangan")).tag("hands_free")
                }
                Text(current.autoSubmit
                     ? L("Hands-free: what you say is sent by itself after a pause.", "Tanpa tangan: ucapanmu terkirim sendiri setelah jeda.")
                     : L("What you say appears in the message box, and you send it.", "Ucapanmu muncul di kotak pesan, kamu yang mengirim."))
                    .font(.caption).foregroundStyle(.secondary)
                if current.autoSubmit {
                    Toggle(L("Talk over the voice to stop it", "Bicara untuk memotong suara"), isOn: flag(current, ["interaction", "barge_in"]))
                    Text(L("Only with built-in, USB or Bluetooth sound output; the Interrupt button always works.",
                           "Hanya dengan keluaran suara bawaan, USB, atau Bluetooth; tombol Potong selalu bisa dipakai."))
                        .font(.caption).foregroundStyle(.secondary)
                }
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
                Toggle(L("If the local voice fails, read with the Apple voice", "Kalau suara lokal gagal, baca dengan suara Apple"), isOn: flag(current, ["profile", "apple_fallback"]))
                if !reader.problem.isEmpty { Text(verbatim: reader.problem).font(.caption).foregroundStyle(.red) }
                DisclosureGroup(L("Diagnostics (timings only, in milliseconds)", "Diagnostik (hanya waktu, dalam milidetik)")) {
                    Text(verbatim: VoiceTrace.lines.isEmpty ? L("Nothing recorded yet.", "Belum ada catatan.") : VoiceTrace.lines.suffix(20).joined(separator: "\n"))
                        .font(.caption.monospaced()).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }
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
            Text(verbatim: L("\(size) MB from huggingface.co (and github.com for a voice), checked against pinned hashes. \(asking.v?["license"] as? String ?? "")",
                             "\(size) MB dari huggingface.co (dan github.com untuk suara), dicek dengan hash yang dikunci. \(asking.v?["license"] as? String ?? "")"))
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
            if installing.v == id || model["received"] != nil {
                ProgressView(value: min(1, Double(model["received"] as? Int ?? 0) / Double(max(1, model["bytes"] as? Int ?? 1)))) {
                    Text(L("Downloading and checking…", "Mengunduh dan memeriksa…")).font(.caption)
                }
                .frame(width: 180)
                Button(L("Cancel download", "Batalkan unduhan")) {
                    Task { await store.send("voice.models.cancel", ["model_id": id]); await load() }
                }
            } else if model["installed"] as? Bool != true {
                Button(L("Install…", "Pasang…")) { asking.v = model }.disabled(installing.v != nil)
            } else if current.model == id {
                Text(L("In use", "Dipakai")).foregroundStyle(.secondary)
                Button(L("Stop using", "Lepas")) { save(current) { $0.set(["profile", "tts_model_id"], NSNull()) } }
            } else {
                if model["kind"] as? String == "voice" {
                    Button(L("Use", "Pakai")) { save(current) { $0.set(["profile", "tts_model_id"], id) } }
                } else {
                    Text(L("Installed", "Terpasang")).foregroundStyle(.secondary)
                }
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

    /// Choosing hands-free is the owner's consent to send by itself; the contract allows that, and
    /// talking over, only there.
    private func conversationMode(_ current: VoiceSettings) -> Binding<String> {
        Binding(get: { current.autoSubmit ? "hands_free" : current.mode == "review" ? "review" : "push_to_talk" }, set: { mode in
            save(current) {
                $0.set(["interaction", "mic_mode"], mode)
                $0.set(["interaction", "handsfree_auto_submit"], mode == "hands_free")
                if mode != "hands_free" { $0.set(["interaction", "barge_in"], false) }
            }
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
        installing.v = id
        Task {
            // The call returns when the download ends; meanwhile the list carries its progress.
            let progress = Task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(500))
                    await load()
                }
            }
            await store.send("voice.models.prepare", ["model_id": id, "consent": true])
            progress.cancel()
            installing.v = nil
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
