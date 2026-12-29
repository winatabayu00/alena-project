import AlenaKit
import SwiftUI

struct AutomationSection: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var rules = Box<[AutomationRule]>([])
    @StateObject private var name = Box("")
    @StateObject private var workspace = Box("")
    @StateObject private var trigger = Box("review.submitted")
    @StateObject private var kind = Box("create_task")
    @StateObject private var text = Box("")
    @StateObject private var target = Box("")
    @StateObject private var preview = Box("")

    private let triggers = ["task.created", "review.submitted", "report.submitted", "approval.requested"]

    var body: some View {
        Section(L("Automation", "Otomatisasi")) {
            ForEach(rules.v) { rule in
                HStack {
                    VStack(alignment: .leading) {
                        Text(verbatim: "\(rule.name) — \(codeText(rule.triggerEvent))")
                        Text(verbatim: rule.enabled != 0 ? L("On", "Aktif") : (rule.lastError ?? L("Off", "Mati"))).font(.caption)
                    }
                    Spacer()
                    Toggle(L("On", "Aktif"), isOn: Binding(get: { rule.enabled != 0 }, set: { on in enable(rule, on) }))
                        .toggleStyle(.switch).labelsHidden()
                        .accessibilityLabel(L("Rule \(rule.name) enabled", "Aturan \(rule.name) aktif"))
                        .accessibilityIdentifier("rule-enabled")
                    Button(L("Dry run", "Uji coba")) {
                        Task {
                            let result = await store.raw("automation.preview", ["id": rule.id])
                            preview.v = L("\(rule.name) would have run \(result?["would_fire"] as? Int ?? 0) times in the last 30 days.", "\(rule.name) akan berjalan \(result?["would_fire"] as? Int ?? 0) kali dalam 30 hari terakhir.")
                        }
                    }
                    Button(role: .destructive) { Task { await store.send("automation.delete", ["id": rule.id]) } } label: { Image(systemName: "trash") }
                        .accessibilityLabel(L("Delete rule", "Hapus aturan"))
                }
            }
            if !preview.v.isEmpty { Text(verbatim: preview.v).font(.caption) }
            TextField(L("Rule name", "Nama aturan"), text: $name.v)
                .accessibilityLabel(L("Rule name", "Nama aturan"))
            Picker(L("Workspace", "Workspace"), selection: $workspace.v) {
                ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
            }
            Picker(L("When", "Ketika"), selection: $trigger.v) { ForEach(triggers, id: \.self) { Text(verbatim: codeText($0)).tag($0) } }
            Picker(L("Do", "Lakukan"), selection: $kind.v) {
                Text(L("Create a task", "Buat tugas")).tag("create_task")
                Text(L("Create a note", "Buat catatan")).tag("create_note")
                Text(L("Propose a dispatch (you confirm)", "Usulkan pengiriman (Anda konfirmasi)")).tag("propose_dispatch")
            }
            if kind.v == "propose_dispatch" {
                Picker(L("Agent", "Agent"), selection: $target.v) {
                    Text("—").tag("")
                    ForEach(store.agents) { Text(verbatim: $0.displayName).tag($0.id) }
                }
            }
            TextField(kind.v == "propose_dispatch" ? L("Prompt", "Prompt") : L("Title", "Judul"), text: $text.v)
                .accessibilityLabel(kind.v == "propose_dispatch" ? L("Prompt", "Prompt") : L("Title", "Judul"))
            // Saved switched off; the owner turns it on after a dry run.
            Button(L("Save rule (off)", "Simpan aturan (mati)")) { save(enabled: false) }.disabled(!complete)
            Button(L("Save rule and turn on", "Simpan aturan dan aktifkan")) { save(enabled: true) }.disabled(!complete)
        }
        .task(id: store.revision) {
            if workspace.v.isEmpty { workspace.v = store.inbox?.id ?? "" }
            rules.v = await store.fetch(Page<AutomationRule>.self, "automation.list")?.items ?? []
        }
    }

    private func enable(_ rule: AutomationRule, _ on: Bool) {
        Task {
            // Send the stored rule back unchanged apart from the switch.
            guard let list = await store.raw("automation.list")?["items"] as? [[String: Any]],
                  let stored = list.first(where: { $0["id"] as? String == rule.id }),
                  let action = stored["action"] else { return }
            await store.send("automation.save", ["id": rule.id, "name": rule.name, "workspace_id": rule.workspaceId, "trigger_event": rule.triggerEvent, "action": action, "enabled": on])
        }
    }

    private var complete: Bool { !name.v.isEmpty && !text.v.isEmpty && (kind.v != "propose_dispatch" || !target.v.isEmpty) }

    private func save(enabled: Bool) {
        var action: [String: Any] = ["type": kind.v]
        switch kind.v {
        case "create_task": action["title"] = text.v
        case "create_note": action["title"] = text.v; action["body"] = ""
        default: action["prompt"] = text.v; action["target_session_id"] = target.v
        }
        Task {
            if await store.send("automation.save", ["name": name.v, "workspace_id": workspace.v, "trigger_event": trigger.v, "action": action, "enabled": enabled]) {
                name.v = ""
                text.v = ""
            }
        }
    }
}

struct PortableSection: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var passphrase = Box("")
    @StateObject private var message = Box("")
    @StateObject private var candidate = Box<String?>(nil)

    var body: some View {
        Section(L("Encrypted backup and folder sync", "Backup terenkripsi dan sinkron folder")) {
            SecureField(L("Passphrase (12+ characters, not stored)", "Frasa sandi (12+ karakter, tidak disimpan)"), text: $passphrase.v)
                .accessibilityLabel(L("Passphrase (12+ characters, not stored)", "Frasa sandi (12+ karakter, tidak disimpan)"))
            Text(L("Without the passphrase the file cannot be recovered. Sync replaces the whole database; it does not merge.", "Tanpa frasa sandi file tidak bisa dipulihkan. Sinkron mengganti seluruh database, tidak menggabungkan.")).font(.caption)
            HStack {
                Button(L("Export encrypted…", "Ekspor terenkripsi…")) { exportSealed() }
                Button(L("Import encrypted…", "Impor terenkripsi…")) { if let path = choose(directory: false) { pull("backup.import_encrypted", ["path": path]) } }
                Button(L("Push to folder…", "Kirim ke folder…")) { if let path = choose(directory: true) { pull("sync.push", ["folder": path]) } }
                Button(L("Pull from folder…", "Ambil dari folder…")) { if let path = choose(directory: true) { pull("sync.pull", ["folder": path]) } }
            }.disabled(passphrase.v.count < 12)
            if let path = candidate.v {
                Button(L("Replace the current data with the imported copy", "Ganti data sekarang dengan salinan yang diimpor"), role: .destructive) {
                    Task {
                        if await store.send("backup.restore_confirm", ["path": path, "confirm": true]) { candidate.v = nil }
                    }
                }
            }
            if !message.v.isEmpty { Text(verbatim: message.v).font(.caption).textSelection(.enabled) }
        }
    }

    private func exportSealed() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "alena-backup.enc"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        // The daemon never overwrites, so write beside the old file and swap when complete.
        let temporary = url.deletingLastPathComponent().appendingPathComponent(".alena-\(UUID().uuidString).tmp")
        let secret = passphrase.v
        Task {
            guard await store.raw("backup.export_encrypted", ["path": temporary.path, "passphrase": secret]) != nil else { return }
            do {
                _ = try FileManager.default.replaceItemAt(url, withItemAt: temporary)
                message.v = L("Done.", "Selesai.")
            } catch {
                store.errorMessage = error.localizedDescription
            }
        }
    }

    private func choose(directory: Bool) -> String? {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = directory
        panel.canChooseFiles = !directory
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    private func pull(_ method: String, _ extra: [String: Any]) {
        var params = extra
        params["passphrase"] = passphrase.v
        Task {
            guard let result = await store.raw(method, params) else { return }
            if method == "backup.import_encrypted" { candidate.v = result["path"] as? String }
            if method == "sync.pull" { candidate.v = result["candidate"] as? String }
            message.v = L("Done.", "Selesai.")
        }
    }
}

struct UpdateSection: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var updateURL = Box("")
    @StateObject private var updateKey = Box("")
    @StateObject private var message = Box("")

    private func stored(_ field: String) -> String { (store.settings["update"] as? [String: Any])?[field] as? String ?? "" }

    var body: some View {
        Section(L("Updates", "Pembaruan")) {
            TextField(L("Update manifest URL (https)", "URL manifest pembaruan (https)"), text: $updateURL.v)
                .accessibilityLabel(L("Update manifest URL (https)", "URL manifest pembaruan (https)"))
            TextField(L("Update public key (hex)", "Public key pembaruan (hex)"), text: $updateKey.v)
                .accessibilityLabel(L("Update public key (hex)", "Public key pembaruan (hex)"))
            HStack {
                Button(L("Save", "Simpan")) {
                    Task { await store.send("settings.update", ["key": "update", "value": ["url": updateURL.v, "public_key": updateKey.v]]) }
                }.disabled(updateURL.v == stored("url") && updateKey.v == stored("public_key"))
                Button(L("Check for updates", "Periksa pembaruan")) {
                    Task {
                        guard let result = await store.raw("update.check") else { return }
                        message.v = result["newer"] as? Bool == true
                            ? L("Version \(result["latest"] ?? "?") is available at \(result["url"] ?? "?"). Nothing was downloaded.", "Versi \(result["latest"] ?? "?") tersedia di \(result["url"] ?? "?"). Tidak ada yang diunduh.")
                            : L("You are up to date.", "Sudah versi terbaru.")
                    }
                }.disabled(stored("url").isEmpty)
            }
            if !message.v.isEmpty { Text(verbatim: message.v).font(.caption).textSelection(.enabled) }
        }
        .onAppear { (updateURL.v, updateKey.v) = (stored("url"), stored("public_key")) }
    }
}
