import AlenaKit
import SwiftUI

func mcpLines(_ text: String) -> [String] {
    text.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
}

func mcpEnv(_ text: String) -> [String: String] {
    Dictionary(mcpLines(text).compactMap { line in
        let parts = line.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
        return parts.count == 2 ? (parts[0], parts[1]) : nil
    }, uniquingKeysWith: { _, last in last })
}

/// What was previewed, kept so that Apply runs exactly that.
private struct Pending {
    let params: [String: Any]
    let preview: McpPreview
}

struct McpTool: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var list = Box<McpList?>(nil)
    @StateObject private var pending = Box<Pending?>(nil)
    @StateObject private var client = Box("claude")
    @StateObject private var name = Box("")
    @StateObject private var command = Box("")
    @StateObject private var args = Box("")
    @StateObject private var env = Box("")
    @StateObject private var busy = Box(false)

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(list.v?.problems ?? [], id: \.self) { Text(verbatim: $0).foregroundStyle(Theme.errorText) }
                if list.v?.items.isEmpty == true { Text(L("No MCP servers.", "Belum ada server MCP.")).foregroundStyle(Theme.muted) }
                ForEach(list.v?.items ?? []) { row($0) }
                if let pending = pending.v { confirmation(pending) } else { form }
            }
        }
        .task(id: store.revision) { await load() }
    }

    private func row(_ server: McpServer) -> some View {
        HStack(alignment: .top) {
            Pill(text: server.client)
            VStack(alignment: .leading) {
                Text(verbatim: server.name).font(.headline)
                Text(verbatim: server.url ?? ([server.command ?? ""] + server.args).joined(separator: " "))
                    .font(.caption.monospaced()).foregroundStyle(Theme.muted).textSelection(.enabled)
                if !(server.envKeys + server.headerKeys).isEmpty {
                    Text(verbatim: (server.envKeys + server.headerKeys).joined(separator: ", ")).font(.caption2).foregroundStyle(Theme.muted)
                }
            }
            Spacer()
            Button(role: .destructive) { preview(["client": server.client, "action": "remove", "name": server.name]) } label: { Image(systemName: "trash") }
                .buttonStyle(.plain).accessibilityLabel(L("Remove \(server.name)", "Hapus \(server.name)")).disabled(!store.writable)
        }
    }

    private var form: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(L("Add a server", "Tambah server")).font(.headline)
            HStack {
                Picker("", selection: $client.v) {
                    Text(verbatim: "Claude").tag("claude")
                    Text(verbatim: "Codex").tag("codex")
                }
                .pickerStyle(.segmented).labelsHidden().fixedSize()
                TextField(L("Name", "Nama"), text: $name.v)
            }
            TextField(L("Command, or https:// address", "Perintah, atau alamat https://"), text: $command.v)
            if !isURL {
                Text(L("Arguments, one per line", "Argumen, satu per baris")).font(.caption)
                TextEditor(text: $args.v).font(.body.monospaced()).frame(height: 48).accessibilityLabel(L("Arguments", "Argumen"))
                Text(L("Environment, KEY=value per line", "Environment, KEY=nilai per baris")).font(.caption)
                TextEditor(text: $env.v).font(.body.monospaced()).frame(height: 48).accessibilityLabel(L("Environment", "Environment"))
            }
            Button(L("Preview", "Pratinjau")) {
                var params: [String: Any] = ["client": client.v, "action": "add", "name": name.v]
                if isURL {
                    params["url"] = command.v
                } else {
                    params["command"] = command.v
                    params["args"] = mcpLines(args.v)
                    params["env"] = mcpEnv(env.v)
                }
                preview(params)
            }
            .disabled(name.v.isEmpty || command.v.isEmpty || !store.writable)
        }
    }

    private var isURL: Bool { command.v.hasPrefix("https://") || command.v.hasPrefix("http://") }

    private func confirmation(_ change: Pending) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(L("This will run:", "Ini yang akan dijalankan:")).font(.headline)
            Text(verbatim: change.preview.command).font(.body.monospaced()).textSelection(.enabled).inset()
            Text(L("It changes \(change.preview.file). A copy is kept first.", "Ini mengubah \(change.preview.file). Salinannya disimpan dulu.")).font(.caption)
            HStack {
                Button(L("Cancel", "Batal")) { pending.v = nil }
                Button(L("Apply", "Terapkan")) { apply(change) }.disabled(busy.v || !store.writable)
            }
        }
    }

    private func load() async {
        if let found = await store.fetch(McpList.self, "mcp.list") { list.v = found }
    }

    private func preview(_ params: [String: Any]) {
        Task {
            if let found = await store.fetch(McpPreview.self, "mcp.preview", params) { pending.v = Pending(params: params, preview: found) }
        }
    }

    private func apply(_ change: Pending) {
        busy.v = true
        Task {
            if await store.send("mcp.apply", change.params) {
                (name.v, command.v, args.v, env.v) = ("", "", "", "")
            }
            pending.v = nil
            busy.v = false
            await load()
        }
    }
}
