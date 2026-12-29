import AVFoundation
import AlenaKit
import SwiftUI

/// A call with the assistant on the Mac. The voice session is the Mac app's own
/// (`apps/macos/Sources/Alena/Voice.swift`). With Whisper installed on the Mac, what is said goes there
/// over Tailscale to be recognised and nowhere else; without it, this phone recognises it.
struct TalkView: View {
    @EnvironmentObject var mac: Mac
    @StateObject private var talk: PhoneTalk
    @StateObject private var voice: VoiceSession
    /// What the Mac can do for this talk; asked when it starts.
    @StateObject private var ready: Box<PhoneCall?>
    private let client: PhoneClient
    @State private var problem = ""
    @State private var connecting = false
    /// The talk of each project and the plan Claude had from it, so a call goes on where it ended.
    @AppStorage("talk.memory") private var memory = Data()
    @ObservedObject private var reader = ReadAloud.shared
    @AppStorage("talk.review") private var review = false
    @AppStorage("talk.barge_in") private var bargeIn = true
    @AppStorage("talk.headset") private var headset = true
    @State private var workspace = ""
    /// The message box is only for who wants to type; a sentence that was not sent also opens it.
    @State private var typing = false
    /// The microphone iOS chose, while listening.
    @State private var input: AVAudioSessionPortDescription?

    private struct Memory: Codable, Equatable {
        var conversation: String?
        var sent: PhoneTalk.Plan?
    }

    init(client: PhoneClient) {
        self.client = client
        let ready = Box<PhoneCall?>(nil)
        _ready = StateObject(wrappedValue: ready)
        _talk = StateObject(wrappedValue: PhoneTalk { try await client.call($0, $1) })
        _voice = StateObject(wrappedValue: VoiceSession(microphone: {
            guard ready.v?.hear == true else { return AppleMicrophone() }
            return AppleMicrophone { sound in
                struct Heard: Decodable { let text: String }
                return try decode(Heard.self, from: try await client.call("phone.hear", ["pcm": sound.base64EncodedString()])).text
            }
        }))
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                conversation
                claude
                status
                source
                microphone
                if typing || !talk.draft.isEmpty { message }
            }
            .padding(.bottom, 8)
            .navigationTitle(L("Talk", "Ngobrol"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { options }
            .onChange(of: mac.workspaces, initial: true) {
                if workspace.isEmpty { workspace = mac.workspaces.first?.id ?? "" }
            }
            .onChange(of: workspace) {
                quiet()
                let past = memories[workspace]
                talk.restart(past?.conversation, sent: past?.sent)
            }
            .onChange(of: Memory(conversation: talk.conversation, sent: talk.sent)) { _, now in
                guard !workspace.isEmpty else { return }
                var all = memories
                all[workspace] = now
                memory = (try? JSONEncoder().encode(all)) ?? Data()
            }
            .onAppear { talk.onWork = { tell($0) } }
            // The screen stays on while listening: locking the phone closes the microphone.
            .onChange(of: voice.state) {
                UIApplication.shared.isIdleTimerDisabled = voice.state == .listening
                look()
            }
            .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(on: RunLoop.main)) { _ in look() }
            .onChange(of: bargeIn) { voice.bargeIn = bargeIn }
            .onDisappear {
                quiet()
                UIApplication.shared.isIdleTimerDisabled = false
            }
        }
    }

    private var options: some View {
        Menu {
            Picker(L("Project", "Proyek"), selection: $workspace) {
                ForEach(mac.workspaces) { Text($0.name).tag($0.id) }
            }
            // How a turn ends is fixed when listening starts.
            Toggle(L("Check before sending", "Periksa sebelum dikirim"), isOn: $review).disabled(voice.state != .off)
            Toggle(L("Type a message", "Ketik pesan"), isOn: $typing)
            Toggle(L("Talk over answers", "Boleh menyela jawaban"), isOn: $bargeIn)
            Button(L("New topic", "Topik baru"), systemImage: "plus.bubble") {
                reader.stop()
                talk.restart()
            }
            // Claude's report belongs to this talk.
            .disabled(talk.work?.active == true)
        } label: {
            Label(L("Options", "Pilihan"), systemImage: "slider.horizontal.3")
        }
    }

    private var conversation: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                ForEach(talk.exchanges) { one in
                    if one.automatic {
                        Text(L("Claude's report", "Laporan Claude")).font(.footnote).foregroundStyle(.secondary)
                    } else {
                        Text(one.said)
                            .padding(10)
                            .background(.tint.opacity(0.15), in: RoundedRectangle(cornerRadius: 12))
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                    if !one.answer.isEmpty {
                        Text(markdownInline(one.answer)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if case .failed(let why) = one.state {
                        Text(why).font(.footnote).foregroundStyle(.red)
                    }
                }
            }
            .padding()
        }
        .defaultScrollAnchor(.bottom)
    }

    /// The plan to send, and what Claude is doing with the one it got.
    @ViewBuilder private var claude: some View {
        if let plan = talk.offer {
            card(L("Plan for Claude", "Rencana untuk Claude")) {
                ScrollView { Text(plan.text).font(.callout).frame(maxWidth: .infinity, alignment: .leading) }.frame(maxHeight: 140)
                Button {
                    Task {
                        await talk.startWork()
                        if talk.workProblem.isEmpty { say(L("Claude is on it.", "Oke, Claude mulai mengerjakan.")) }
                    }
                } label: {
                    Label(L("Do it", "Kerjakan"), systemImage: "hammer.fill").frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .disabled(talk.starting || talk.work?.active == true)
            }
        }
        if talk.sent != nil, let work = talk.work {
            card(title(work)) {
                if !work.waitingFor.isEmpty {
                    Text(L("Allow or refuse it on the Mac: ", "Izinkan atau tolak di Mac: ") + work.waitingFor.joined(separator: ", "))
                }
                if work.state == "running", let step = work.steps.last { Text(verbatim: step).font(.footnote.monospaced()).lineLimit(2) }
                if let error = work.error { Text(error).foregroundStyle(.red) }
                DisclosureGroup(L("Details", "Rincian")) {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(work.steps.enumerated()), id: \.offset) { Text(verbatim: $1).lineLimit(1) }
                        Text(L("Uncommitted files: \(work.filesTotal)", "File belum di-commit: \(work.filesTotal)")).padding(.top, 4)
                        ForEach(work.files.prefix(8), id: \.self) { Text(verbatim: $0).lineLimit(1) }
                    }
                    .font(.caption.monospaced()).frame(maxWidth: .infinity, alignment: .leading)
                }
                if work.active {
                    Button(L("Stop Claude", "Hentikan Claude"), systemImage: "stop.fill", role: .destructive) { Task { await talk.stopWork() } }
                }
            }
        }
        if !talk.workProblem.isEmpty { Text(talk.workProblem).font(.footnote).foregroundStyle(.red).padding(.horizontal) }
    }

    private func title(_ work: PhoneWork) -> String {
        switch work.state {
        case "running": return L("Claude is working", "Claude sedang mengerjakan")
        case "waiting": return L("Claude waits for your permission", "Claude menunggu izinmu")
        case "done": return L("Claude finished", "Claude selesai")
        case "stopped": return L("Claude was stopped", "Claude dihentikan")
        default: return L("Claude failed", "Claude gagal")
        }
    }

    private func card(_ title: String, @ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.headline)
            content()
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
        .padding(.horizontal)
    }

    /// The assistant tells how it ended, once nobody is speaking. A wait for permission is told at once.
    private func tell(_ work: PhoneWork) {
        let project = workspace
        Task {
            for _ in 0..<60 where reader.playing != nil || !voice.heard.isEmpty || voice.finalizing { try? await Task.sleep(for: .milliseconds(500)) }
            // Another project was opened, or the work was replaced meanwhile.
            guard project == workspace, talk.work?.state == work.state else { return }
            switch work.state {
            case "waiting": say(L("Claude is waiting for your permission on the Mac.", "Claude menunggu izinmu di Mac."))
            case "stopped": say(L("Claude has stopped.", "Claude sudah berhenti."))
            case "done": send(L("Claude finished. Tell me briefly what it did.", "Claude sudah selesai. Ceritakan singkat hasilnya."), automatic: true)
            default: send(L("Claude failed. Tell me briefly what happened.", "Claude gagal. Ceritakan singkat apa yang terjadi."), automatic: true)
            }
        }
    }

    private var memories: [String: Memory] { (try? JSONDecoder().decode([String: Memory].self, from: memory)) ?? [:] }

    private var status: some View {
        VStack(spacing: 4) {
            Text(caption).foregroundStyle(.secondary).lineLimit(3).multilineTextAlignment(.center)
            ForEach([problem, voice.problem, reader.problem].filter { !$0.isEmpty }, id: \.self) {
                Text($0).font(.footnote).foregroundStyle(.red)
            }
        }
        .padding(.horizontal)
    }

    /// Which microphone hears the owner: a headset that lies on the table hears nothing.
    @ViewBuilder private var source: some View {
        if let input {
            let bluetooth = input.portType == .bluetoothHFP || input.portType == .bluetoothLE
            Label(L("Microphone: ", "Mikrofon: ") + input.portName, systemImage: bluetooth ? "headphones" : "iphone")
                .font(.footnote).foregroundStyle(.secondary)
            if bluetooth || !headset {
                Button(headset ? L("Use the iPhone microphone", "Pakai mikrofon iPhone") : L("Use the Bluetooth headset", "Pakai headset Bluetooth")) {
                    headset.toggle()
                    voice.stop()
                    Task { await start() }
                }
                .font(.footnote)
            }
        }
    }

    private func look() {
        input = voice.state == .listening ? AVAudioSession.sharedInstance().currentRoute.inputs.first : nil
    }

    private var caption: String {
        if connecting { return L("Calling the Mac…", "Menghubungi Mac…") }
        switch voice.state {
        case .preparing: return L("Preparing the microphone…", "Menyiapkan mikrofon…")
        case .needsModel: return L("Indonesian dictation is not on this iPhone yet.", "Dikte Indonesia belum ada di iPhone ini.")
        case .off: break
        case .listening:
            if voice.interruptible { return L("Speaking…", "Berbicara…") }
            if !voice.heard.isEmpty { return voice.heard }
            if voice.finalizing { return L("Writing down what you said…", "Menulis ucapanmu…") }
        }
        if let state = talk.exchanges.last?.state, [.sending, .waiting].contains(state) {
            if let step = talk.exchanges.last?.step, step.tool.hasPrefix("repo_") { return describe(step) }
            return L("Thinking…", "Sebentar…")
        }
        return voice.state == .listening ? L("Listening…", "Mendengarkan…") : L("Tap to talk", "Ketuk untuk ngobrol")
    }

    private var microphone: some View {
        HStack(spacing: 24) {
            switch voice.state {
            case .off:
                round(L("Start talking", "Mulai ngobrol"), "mic.fill", .accentColor) { Task { await start() } }
                    .disabled(workspace.isEmpty || connecting)
            case .preparing:
                ProgressView().frame(height: 72)
            case .needsModel:
                Button(L("Download from Apple", "Unduh dari Apple")) { Task { await voice.download() } }.buttonStyle(.borderedProminent)
                Button(L("Cancel", "Batal")) { voice.stop() }
            case .listening:
                round(L("Stop talking", "Selesai ngobrol"), "stop.fill", .red) { voice.stop() }
                if voice.interruptible {
                    round(L("Interrupt", "Potong"), "hand.raised.fill", .orange) { reader.stop() }
                }
            }
        }
    }

    private func round(_ title: String, _ image: String, _ color: Color, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: image).font(.title).foregroundStyle(.white).frame(width: 72, height: 72).background(color, in: Circle())
        }
        .accessibilityLabel(title)
    }

    private var message: some View {
        HStack {
            TextField(L("Message", "Pesan"), text: $talk.draft, axis: .vertical).lineLimit(1...5).textFieldStyle(.roundedBorder)
            Button(L("Send", "Kirim")) {
                let text = talk.draft.trimmingCharacters(in: .whitespacesAndNewlines)
                talk.draft = ""
                send(text)
            }
            .disabled(workspace.isEmpty || talk.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .padding(.horizontal)
    }

    private func start() async {
        guard !connecting else { return }
        (connecting, problem) = (true, "")
        defer { connecting = false }
        do {
            // Also loads the models on the Mac, before the first sentence needs them.
            ready.v = try decode(PhoneCall.self, from: try await client.call("phone.call"))
        } catch {
            problem = error.localizedDescription
            return
        }
        // The Mac hands over finished words; the phone's own recogniser adds some late.
        voice.settle = ready.v?.hear == true ? .zero : .milliseconds(300)
        voice.mode = review ? .review : .handsFree
        voice.bargeIn = bargeIn
        // A conversation, not dictation: answer soon after a pause.
        voice.sendsUnfinished = true
        voice.tuning.silence = 0.8
        voice.tuning.grace = 1.8
        voice.onUtterance = { sentence, ready in
            if ready { return send(sentence) }
            talk.keep(sentence)
            // Whoever is not looking at the screen must know that nothing was sent.
            if voice.mode == .handsFree {
                say(L("I did not send that. It is in the message box.", "Belum saya kirim. Teksnya ada di kotak pesan."))
            }
        }
        await voice.start()
    }

    /// Closes the microphone and ends the reading.
    private func quiet() {
        voice.stop()
        reader.stop()
    }

    private func send(_ text: String, automatic: Bool = false) {
        let id = talk.send(text, in: workspace, automatic: automatic)
        var feed = SpeechFeed()
        var done = false
        var told: (step: AssistantStep, at: ContinuousClock.Instant)?
        // Read piece by piece while the Mac still writes it.
        reader.start(speaker, id.uuidString) {
            guard !done, let now = talk.exchange(id) else { return nil }
            var next = feed.take(spokenPieces(["segments": now.segments, "pauses": now.pauses]))
            switch now.state {
            case .answered: done = true
            case .failed:
                done = true
                next.append(SpokenPiece(text: L("That failed. The reason is on screen.", "Gagal. Alasannya ada di layar.")))
            case .sending, .waiting:
                // A step is only worth hearing in silence, and not every one of a quick series.
                if next.isEmpty, !reader.audible, let step = now.step, step.tool.hasPrefix("repo_"), step != told?.step,
                   told.map({ ContinuousClock.now - $0.at > .seconds(5) }) ?? true {
                    told = (step, .now)
                    next = [SpokenPiece(text: describe(AssistantStep(tool: step.tool, target: String(step.target.split(separator: "/").last ?? ""))))]
                }
                if next.isEmpty { try? await Task.sleep(for: .milliseconds(200)) }
            }
            return next
        }
    }

    private func say(_ text: String) {
        reader.start(speaker, "voice", reader.once { [SpokenPiece(text: text)] })
    }

    /// The voice the owner chose on the Mac, or the Indonesian voice of this iPhone when there is none
    /// or the Mac cannot be reached.
    private var speaker: SpeechBackend {
        let (client, local) = (client, ready.v?.say == true)
        return SpeechBackend(settings: {
            // The Mac applies its own speed; the pauses come with each piece.
            local ? VoiceSettings(config: ["enabled": true, "profile": ["tts_model_id": "mac", "apple_fallback": true]], revision: 0) : nil
        }, synthesize: { text, _ in
            do {
                return try decodeSpeech(try await client.call("phone.say", ["text": text]))
            } catch let error as RPCError where error.code == "UNAVAILABLE" {
                // Making sound changes nothing, so a lost answer is asked for once more.
                return try decodeSpeech(try await client.call("phone.say", ["text": text]))
            }
        }, cancel: { _ in })
    }
}
