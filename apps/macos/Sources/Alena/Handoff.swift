import AlenaKit
import SwiftUI

/// The plan the assistant wrote for Claude: the last ```plan block of a reply.
func planBlock(_ reply: String) -> String? {
    var plan: String?
    var open: [String]?
    for line in reply.components(separatedBy: "\n") {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        if let lines = open {
            if trimmed.hasPrefix("```") {
                plan = lines.joined(separator: "\n")
                open = nil
            } else {
                open = lines + [line]
            }
        } else if trimmed == "```plan" {
            open = []
        }
    }
    return plan?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false ? plan : nil
}

/// Shows the plan for editing. Only the button sends it; the assistant and voice cannot.
struct PlanCard: View {
    @EnvironmentObject var store: AppStore
    let messageId: String
    let workspace: String
    let plan: String
    /// Something worth saying aloud about the Claude chat that got the plan.
    let report: (String) -> Void

    @StateObject private var text = Box("")
    @StateObject private var status = Box("")
    @StateObject private var chat = Box("")
    @StateObject private var sending = Box(false)
    /// Messages whose plan already went, so reopening the screen does not offer it twice.
    @AppStorage("sentPlans") private var sent = ""

    private var alreadySent: Bool { sent.split(separator: " ").contains(Substring(messageId)) }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(L("Plan for Claude", "Plan untuk Claude")).font(.headline)
            TextEditor(text: $text.v).font(.callout.monospaced()).frame(height: 120).disabled(alreadySent)
                .accessibilityIdentifier("plan-text")
            HStack {
                Button(L("Send to Claude", "Kirim ke Claude")) { send() }
                    .disabled(sending.v || alreadySent || !store.writable || text.v.isEmpty)
                    .accessibilityIdentifier("plan-send")
                Text(verbatim: status.v.isEmpty && alreadySent ? L("Sent. Open Chat to follow it.", "Terkirim. Buka Chat untuk mengikutinya.") : status.v)
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .onAppear { text.v = plan }
        .task(id: chat.v) { await follow() }
    }

    private func send() {
        sending.v = true
        status.v = ""
        Task {
            defer { sending.v = false }
            // Trusting a folder stays a deliberate step on the chat screen.
            guard let list = await store.peek("chat.list", ["workspace_id": workspace]) else {
                status.v = L("This scope has no project folder.", "Cakupan ini tidak punya folder project.")
                return
            }
            guard list["trusted"] as? Bool == true else {
                status.v = L("First open Chat for this project and trust the folder.", "Buka Chat project ini dulu dan percayai foldernya.")
                return
            }
            guard let id = (await store.raw("chat.start", ["workspace_id": workspace]))?["id"] as? String,
                  await store.raw("chat.send", ["chat_id": id, "message": text.v]) != nil
            else {
                status.v = store.errorMessage ?? L("Not sent.", "Belum terkirim.")
                return
            }
            sent = (sent.split(separator: " ").suffix(50) + [Substring(messageId)]).joined(separator: " ")
            status.v = L("Sent. Claude is working.", "Terkirim. Claude sedang mengerjakan.")
            chat.v = id
        }
    }

    /// While this card is on screen: say when Claude needs permission, and how it ended.
    private func follow() async {
        guard !chat.v.isEmpty else { return }
        var asked = ""
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled, let out = await store.peek("chat.get", ["chat_id": chat.v]) else { continue }
            let state = ChatState(out)
            if let ask = state.asks.first, ask.id != asked {
                asked = ask.id
                status.v = L("Claude is waiting for your permission in Chat.", "Claude menunggu izin Anda di Chat.")
                report(status.v)
            } else if !state.running {
                let answer = state.items.last { $0.kind == "assistant" }?.body ?? ""
                status.v = L("Claude finished.", "Claude selesai.")
                report(status.v + " " + String(speakable(answer).prefix(300)))
                return
            }
        }
    }
}
