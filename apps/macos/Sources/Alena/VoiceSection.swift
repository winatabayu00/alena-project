import AlenaKit
import SwiftUI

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
    /// How often the voice worker started, was cancelled or failed.
    @StateObject private var worker = Box<[String: Any]>([:])

    /// The chosen voice as the daemon lists it.
    private var voice: [String: Any]? { models.v.first { $0["id"] as? String == settings.v?.model && settings.v?.enabled == true } }
    /// The Apple voice follows speed and pauses too; a local model says for itself what it can do.
    private func can(_ name: String) -> Bool {
        voice.map { ($0["capabilities"] as? [String: Any])?[name] as? Bool == true } ?? ["rate", "pause"].contains(name)
    }

    /// Who speaks now, and whether it is ready.
    private func speaker(_ current: VoiceSettings) -> String {
        guard current.enabled else { return L("Apple voice (the local voice is off)", "Suara Apple (suara lokal mati)") }
        guard let id = current.model else { return L("Apple voice (no local voice chosen)", "Suara Apple (suara lokal belum dipilih)") }
        let name = voice?["name"] as? String ?? id
        return voice?["installed"] as? Bool == true
            ? L("\(name), ready, works offline", "\(name), siap, bisa tanpa internet")
            : L("\(name) is not installed: install it below", "\(name) belum terpasang: pasang di bawah")
    }

    private var missing: String {
        let names = [("emotion", L("emotion", "emosi")), ("pitch", L("pitch", "tinggi nada")), ("style", L("a described speaking style", "gaya bicara yang dideskripsikan")),
                     ("streaming", L("sound before a whole phrase is ready", "suara sebelum satu frasa selesai dibuat"))]
        return names.filter { !can($0.0) }.map(\.1).joined(separator: ", ")
    }

    var body: some View {
        Section(L("Voice", "Suara")) {
            if let current = settings.v {
                Toggle(L("Local voice (runs on this Mac)", "Suara lokal (diproses di Mac ini)"), isOn: flag(current, ["enabled"]))
                LabeledContent(L("Speaking now", "Yang berbicara"), value: speaker(current))
                ForEach(models.v.indices, id: \.self) { i in model(models.v[i], current) }
                Toggle(L("Judge pauses with Smart Turn (experimental)", "Nilai jeda dengan Smart Turn (eksperimental)"), isOn: flag(current, ["interaction", "smart_turn"]))
                    .disabled(!current.smartTurn && !models.v.contains { $0["kind"] as? String == "turn" && $0["installed"] as? Bool == true })
                Text(L("For Review first and Hands-free: it listens for whether you have finished, on this Mac. Off or not installed: a pause of about 1.5 seconds ends the turn, longer after words like “and”. Not yet measured on Indonesian speech.",
                       "Untuk Periksa dulu dan Tanpa tangan: menilai di Mac ini apakah kamu sudah selesai bicara. Mati atau belum terpasang: jeda sekitar 1,5 detik mengakhiri giliran, lebih lama setelah kata seperti “dan”. Belum diukur untuk ucapan bahasa Indonesia."))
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
                    Text(L("Only with built-in, USB or Bluetooth sound output, and best with headphones: macOS is asked to cancel echo, but that is not verified for every device. The Interrupt button always works.",
                           "Hanya dengan keluaran suara bawaan, USB, atau Bluetooth, dan paling aman dengan headphone: macOS diminta meredam gema, tetapi belum dipastikan untuk semua perangkat. Tombol Potong selalu bisa dipakai."))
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
                Text(L("Style changes how the assistant words its answers, and the speed and pauses below. It never changes facts.",
                       "Gaya mengubah cara asisten menyusun jawaban, serta kecepatan dan jeda di bawah. Fakta tidak pernah berubah."))
                    .font(.caption).foregroundStyle(.secondary)
                if can("rate") {
                    Stepper(value: Binding(get: { current.rate },
                                           set: { rate in save(current) { $0.set(["profile", "rate"], (rate * 100).rounded() / 100) } }),
                            in: 0.7...1.3, step: 0.05) {
                        Text(L("Speed", "Kecepatan") + String(format: " %.2f×", current.rate))
                    }
                }
                if can("pause") {
                    Stepper(value: Binding(get: { current.pause },
                                           set: { pause in save(current) { $0.set(["profile", "pause_ms"], pause) } }),
                            in: 0...1000, step: 50) {
                        Text(L("Pause between sentences", "Jeda antar kalimat") + " \(current.pause) ms")
                    }
                    Text(L("Commas get a shorter pause, questions and paragraphs a longer one.", "Koma dijeda lebih singkat, pertanyaan dan paragraf lebih lama."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                if !missing.isEmpty {
                    Text(L("This voice cannot do: \(missing).", "Suara ini tidak bisa: \(missing).")).font(.caption).foregroundStyle(.secondary)
                }
                Toggle(L("If the local voice fails, read with the Apple voice", "Kalau suara lokal gagal, baca dengan suara Apple"), isOn: flag(current, ["profile", "apple_fallback"]))
                if !reader.problem.isEmpty { Text(verbatim: reader.problem).font(.caption).foregroundStyle(.red) }
                DisclosureGroup(L("Diagnostics (timings only, in milliseconds)", "Diagnostik (hanya waktu, dalam milidetik)")) {
                    if !worker.v.isEmpty {
                        let n = { (key: String) in worker.v[key] as? Int ?? 0 }
                        Text(verbatim: L("Voice worker: \(n("starts")) starts, \(n("cancelled")) cancelled (\(n("killed")) stopped by force), \(n("failures")) failures",
                                         "Mesin suara: \(n("starts")) kali mulai, \(n("cancelled")) dibatalkan (\(n("killed")) dihentikan paksa), \(n("failures")) gagal"))
                            .font(.caption)
                    }
                    Text(verbatim: VoiceTrace.lines.isEmpty ? L("Nothing recorded yet.", "Belum ada catatan.") : VoiceTrace.lines.suffix(20).joined(separator: "\n"))
                        .font(.caption.monospaced()).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    Text(L("“playback_scheduled” is when sound was handed to macOS, “playback_started” is worked out from the player. Neither measures when you hear it.",
                           "“playback_scheduled” adalah saat suara diserahkan ke macOS, “playback_started” dihitung dari pemutar. Keduanya bukan saat kamu mendengarnya."))
                        .font(.caption).foregroundStyle(.secondary)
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
        .confirmationDialog(asking.v?["installed"] as? Bool == true
                            ? L("Check this model, and download it again if it is damaged?", "Periksa model ini, dan unduh ulang kalau rusak?")
                            : L("Download this model?", "Unduh model ini?"),
                            isPresented: Binding(get: { asking.v != nil }, set: { if !$0 { asking.v = nil } })) {
            Button(asking.v?["installed"] as? Bool == true ? L("Check and repair", "Periksa dan perbaiki") : L("Download", "Unduh")) { if let model = asking.v { install(model) } }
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
                    let whole = model["received"] as? Int ?? 0 >= model["bytes"] as? Int ?? 1
                    Text(whole ? L("Checking…", "Memeriksa…") : L("Downloading…", "Mengunduh…")).font(.caption)
                }
                .frame(width: 180)
                Button(L("Cancel download", "Batalkan unduhan")) {
                    Task { await store.send("voice.models.cancel", ["model_id": id]); await load() }
                }
            } else if model["installed"] as? Bool != true {
                Button(L("Install…", "Pasang…")) { asking.v = model }.disabled(installing.v != nil)
            } else if current.model == id {
                repair(model)
                Text(L("In use", "Dipakai")).foregroundStyle(.secondary)
                Button(L("Stop using", "Lepas")) { save(current) { $0.set(["profile", "tts_model_id"], NSNull()) } }
            } else {
                repair(model)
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

    /// Checks the files, and downloads them again only if they are damaged; so it asks like an install.
    private func repair(_ model: [String: Any]) -> some View {
        Button(L("Check and repair…", "Periksa dan perbaiki…")) { asking.v = model }.disabled(installing.v != nil)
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
        worker.v = await store.peek("voice.capabilities", [:])?["worker"] as? [String: Any] ?? [:]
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
