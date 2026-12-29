import AVFoundation
import AlenaKit
import SwiftUI

/// Hands-free talk with the assistant on the Mac. The voice session is the Mac app's own
/// (`apps/macos/Sources/Alena/Voice.swift`): speech becomes text on this phone, and audio is never
/// sent anywhere.
struct TalkView: View {
    @EnvironmentObject var mac: Mac
    @StateObject private var talk: PhoneTalk
    @StateObject private var voice = VoiceSession()
    @ObservedObject private var reader = ReadAloud.shared
    @AppStorage("talk.review") private var review = false
    @AppStorage("talk.barge_in") private var bargeIn = false
    @State private var workspace = ""

    init(client: PhoneClient) {
        _talk = StateObject(wrappedValue: PhoneTalk { try await client.call($0, $1) })
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                conversation
                status
                microphone
                message
            }
            .padding(.bottom, 8)
            .navigationTitle(L("Talk", "Ngobrol"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { options }
            .onChange(of: mac.workspaces, initial: true) {
                if workspace.isEmpty { workspace = mac.workspaces.first?.id ?? "" }
            }
            .onChange(of: workspace) { old, _ in
                guard !old.isEmpty else { return }
                quiet()
                talk.restart()
            }
            // The screen stays on while listening: locking the phone closes the microphone.
            .onChange(of: voice.state) { UIApplication.shared.isIdleTimerDisabled = voice.state == .listening }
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
            Toggle(L("Talk over answers", "Boleh menyela jawaban"), isOn: $bargeIn)
        } label: {
            Label(L("Options", "Pilihan"), systemImage: "slider.horizontal.3")
        }
    }

    private var conversation: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                ForEach(talk.exchanges) { one in
                    Text(one.said)
                        .padding(10)
                        .background(.tint.opacity(0.15), in: RoundedRectangle(cornerRadius: 12))
                        .frame(maxWidth: .infinity, alignment: .trailing)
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

    private var status: some View {
        VStack(spacing: 4) {
            Text(caption).foregroundStyle(.secondary).lineLimit(3).multilineTextAlignment(.center)
            ForEach([voice.problem, reader.problem].filter { !$0.isEmpty }, id: \.self) {
                Text($0).font(.footnote).foregroundStyle(.red)
            }
        }
        .padding(.horizontal)
    }

    private var caption: String {
        switch voice.state {
        case .preparing: return L("Preparing the microphone…", "Menyiapkan mikrofon…")
        case .needsModel: return L("Indonesian dictation is not on this iPhone yet.", "Dikte Indonesia belum ada di iPhone ini.")
        case .off: break
        case .listening:
            if voice.interruptible { return L("Speaking…", "Berbicara…") }
            if !voice.heard.isEmpty { return voice.heard }
        }
        if let state = talk.exchanges.last?.state, [.sending, .waiting].contains(state) {
            return L("Waiting for the Mac…", "Menunggu Mac…")
        }
        return voice.state == .listening ? L("Listening…", "Mendengarkan…") : L("Tap to talk", "Ketuk untuk ngobrol")
    }

    private var microphone: some View {
        HStack(spacing: 24) {
            switch voice.state {
            case .off:
                round(L("Start talking", "Mulai ngobrol"), "mic.fill", .accentColor) { Task { await start() } }
                    .disabled(workspace.isEmpty)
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
        voice.mode = review ? .review : .handsFree
        voice.bargeIn = bargeIn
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

    private func send(_ text: String) {
        let id = talk.send(text, in: workspace)
        var feed = SpeechFeed()
        var done = false
        // Read piece by piece while the Mac still writes it.
        reader.start(Self.apple, id.uuidString) {
            guard !done, let now = talk.exchange(id) else { return nil }
            var next = feed.take(spokenPieces(["segments": now.segments, "pauses": now.pauses]))
            switch now.state {
            case .answered: done = true
            case .failed:
                done = true
                next.append(SpokenPiece(text: L("That failed. The reason is on screen.", "Gagal. Alasannya ada di layar.")))
            case .sending, .waiting:
                if next.isEmpty { try? await Task.sleep(for: .milliseconds(300)) }
            }
            return next
        }
    }

    private func say(_ text: String) {
        reader.start(Self.apple, "voice", reader.once { [SpokenPiece(text: text)] })
    }

    /// The Indonesian voice of this iPhone. The Mac's local voice is not reachable from a phone.
    private static let apple = SpeechBackend(settings: { nil }, synthesize: { _, _ in throw CocoaError(.featureUnsupported) }, cancel: { _ in })
}
