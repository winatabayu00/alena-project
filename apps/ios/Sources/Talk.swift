import AVFoundation
import AlenaKit
import Speech
import SwiftUI

/// Speech to text on the phone only: audio is never sent anywhere.
@MainActor
final class Ear: ObservableObject {
    @Published var heard = ""
    @Published private(set) var listening = false
    @Published var problem: String?

    private let engine = AVAudioEngine()
    private let recognizer = SFSpeechRecognizer(locale: Locale(identifier: Locale.preferredLanguages.first?.hasPrefix("id") == true ? "id-ID" : "en-US"))
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?

    func start() async {
        let allowed = await withCheckedContinuation { c in SFSpeechRecognizer.requestAuthorization { c.resume(returning: $0 == .authorized) } }
        guard allowed, await AVAudioApplication.requestRecordPermission() else {
            problem = "Allow speech recognition and the microphone in Settings."
            return
        }
        guard let recognizer, recognizer.isAvailable, recognizer.supportsOnDeviceRecognition else {
            problem = "This iPhone cannot recognise this language offline. Type instead."
            return
        }
        do {
            try AVAudioSession.sharedInstance().setCategory(.playAndRecord, mode: .voiceChat, options: .defaultToSpeaker)
            try AVAudioSession.sharedInstance().setActive(true)
            let request = SFSpeechAudioBufferRecognitionRequest()
            request.requiresOnDeviceRecognition = true
            self.request = request
            let input = engine.inputNode
            input.installTap(onBus: 0, bufferSize: 1024, format: input.outputFormat(forBus: 0)) { buffer, _ in request.append(buffer) }
            engine.prepare()
            try engine.start()
            listening = true
            heard = ""
            task = recognizer.recognitionTask(with: request) { [weak self] result, _ in
                let text = result?.bestTranscription.formattedString
                Task { @MainActor in if let text, self?.listening == true { self?.heard = text } }
            }
        } catch {
            problem = error.localizedDescription
            stop()
        }
    }

    func stop() {
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
        request?.endAudio()
        task?.cancel()
        (request, task, listening) = (nil, nil, false)
    }
}

struct TalkView: View {
    @EnvironmentObject var mac: Mac
    @StateObject private var ear = Ear()
    @State private var workspace = ""
    @State private var conversation: String?
    @State private var lines: [String] = []
    @State private var waiting = false
    @State private var voice = AVSpeechSynthesizer()

    var body: some View {
        NavigationStack {
            VStack {
                Picker("Project", selection: $workspace) {
                    ForEach(mac.workspaces) { Text($0.name).tag($0.id) }
                }
                List(Array(lines.enumerated()), id: \.offset) { Text($0.element) }
                if let problem = ear.problem { Text(problem).font(.footnote).foregroundStyle(.red) }
                HStack {
                    TextField("Message", text: $ear.heard, axis: .vertical).textFieldStyle(.roundedBorder)
                    Button {
                        voice.stopSpeaking(at: .immediate)
                        if ear.listening { ear.stop() } else { Task { await ear.start() } }
                    } label: {
                        Image(systemName: ear.listening ? "stop.circle.fill" : "mic.circle").font(.largeTitle)
                    }
                    .accessibilityLabel(ear.listening ? "Stop listening" : "Talk")
                    Button("Send") { Task { await send() } }
                        .disabled(waiting || workspace.isEmpty || ear.heard.isEmpty)
                }
                .padding()
            }
            .navigationTitle(waiting ? "Waiting for the Mac…" : "Assistant")
            .onChange(of: mac.workspaces, initial: true) {
                if workspace.isEmpty { workspace = mac.workspaces.first?.id ?? "" }
            }
            .onChange(of: workspace) { conversation = nil }
        }
    }

    private func send() async {
        if ear.listening { ear.stop() }
        let text = ear.heard
        var params: [String: Any] = ["workspace_id": workspace, "message": text]
        if let conversation { params["conversation_id"] = conversation }
        struct Sent: Decodable {
            let id: String
            let conversationId: String
        }
        waiting = true
        defer { waiting = false }
        guard let sent = await mac.get(Sent.self, "assistant.message", params) else { return }
        conversation = sent.conversationId
        lines.append("You: \(text)")
        ear.heard = ""
        // Reading is repeated; the message is sent once.
        for _ in 0..<90 {
            try? await Task.sleep(for: .seconds(2))
            guard let answer = await mac.get(PhoneReply.self, "phone.reply", ["message_id": sent.id]) else { return }
            if let reply = answer.reply {
                lines.append("Alena: \(reply)")
                voice.speak(AVSpeechUtterance(string: reply))
                return
            }
            if answer.status == "failed" || answer.status == "unknown" { break }
        }
        mac.error = "No answer yet. Check the assistant on the Mac."
    }
}
