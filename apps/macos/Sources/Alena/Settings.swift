import AlenaKit
import SwiftUI
import UniformTypeIdentifiers

/// Settings in the order an owner needs them, one group on screen at a time.
enum SettingsTab: String, CaseIterable, Identifiable {
    case general, workspaces, widget, assistant, voice, agents, phone, data

    var id: String { rawValue }
    var title: String {
        switch self {
        case .general: L("General", "Umum")
        case .workspaces: L("Workspaces", "Workspace")
        case .widget: "Widget"
        case .assistant: L("Assistant", "Asisten")
        case .voice: L("Voice", "Suara")
        case .agents: L("Agents", "Agent")
        case .phone: "iPhone"
        case .data: L("Data", "Data")
        }
    }
    var icon: String {
        switch self {
        case .general: "gearshape"
        case .workspaces: "folder"
        case .widget: "macwindow.on.rectangle"
        case .assistant: "bubble.left.and.text.bubble.right"
        case .voice: "waveform"
        case .agents: "cpu"
        case .phone: "iphone"
        case .data: "externaldrive"
        }
    }
}

/// "09:30" as a time today; nil for anything that is not a time.
func clock(_ text: String?) -> Date? {
    let parts = (text ?? "").split(separator: ":").compactMap { Int($0) }
    guard parts.count == 2, (0..<24).contains(parts[0]), (0..<60).contains(parts[1]) else { return nil }
    return Calendar.current.date(bySettingHour: parts[0], minute: parts[1], second: 0, of: Date())
}

func clockText(_ date: Date) -> String {
    let parts = Calendar.current.dateComponents([.hour, .minute], from: date)
    return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
}

/// "alena-auto-20261228T011826435.db" as "28 Dec 2026, 08:18 · automatic".
func backupLabel(_ path: String) -> (date: Date, text: String)? {
    let parts = URL(fileURLWithPath: path).deletingPathExtension().lastPathComponent.split(separator: "-")
    let parser = DateFormatter()
    parser.locale = Locale(identifier: "en_US_POSIX")
    parser.timeZone = TimeZone(identifier: "UTC")
    parser.dateFormat = "yyyyMMdd'T'HHmmss"
    guard parts.count >= 3, let date = parser.date(from: String(parts.last!.prefix(15))) else { return nil }
    let kind = parts[1] == "auto" ? L("automatic", "otomatis") : L("manual", "manual")
    return (date, "\(when(ISO8601DateFormatter().string(from: date))) · \(kind)")
}

struct SettingsScreen: View {
    @AppStorage("settingsTab") private var tab = SettingsTab.general
    @AppStorage("theme") private var theme = "dark"
    @AppStorage("wallpaper") private var wallpaper = ""
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var workspaceName = Box("")
    @StateObject private var workspaceMode = Box("project")
    @StateObject private var apiKey = Box("")
    @StateObject private var model = Box("")
    @StateObject private var credential = Box("")
    @StateObject private var account = Box("")
    @StateObject private var provider = Box("")
    @StateObject private var backups = Box<[String]>([])
    @StateObject private var restore = Box<(String, String)?>(nil)
    @StateObject private var links = Box<[RuntimeLink]>([])
    @StateObject private var runtimes = Box<[Runtime]>([])
    @StateObject private var linkWorkspace = Box("")
    @StateObject private var external = Box("")
    @StateObject private var connection = Box("")
    @StateObject private var memory = Box<[MemoryFact]>([])
    @StateObject private var fact = Box("")
    @StateObject private var repo = Box("")
    /// What each text field was last filled from, so a refresh never wipes what is being typed.
    @StateObject private var filled = Box<[String: String]>([:])
    @StateObject private var archiving = Box<Workspace?>(nil)
    @StateObject private var tokenWorkspace = Box("")
    @StateObject private var profile = Box("")
    @StateObject private var repoLoaded = Box("")
    @StateObject private var grants = Box<[[String: String]]>([])
    @StateObject private var mcpCommand = Box("")
    @StateObject private var tokenDays = Box(1)

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 4) { ForEach(SettingsTab.allCases) { tabButton($0) } }.padding(8)
            Form {
                switch tab {
                case .general: general
                case .workspaces: workspaces
                case .widget: desktop
                case .assistant: assistant; remembered
                case .voice: VoiceSection()
                case .agents: runtime; safety; access; AutomationSection()
                case .phone: PhoneSettings()
                case .data: data; PortableSection(); UpdateSection()
                }
            }
            .formStyle(.grouped)
            // Without a border an empty field looks like a label.
            .textFieldStyle(.roundedBorder)
            // The banner says changes are disabled while disconnected, so they are.
            .disabled(!store.writable)
            .id(tab)
        }
        .task(id: store.revision) { await load() }
        .confirmationDialog(L("Replace the current database with this backup?", "Ganti database sekarang dengan backup ini?"),
                            isPresented: Binding(get: { restore.v != nil }, set: { if !$0 { restore.v = nil } })) {
            Button(L("Restore", "Pulihkan"), role: .destructive) {
                if let (path, _) = restore.v { write("backup.restore_confirm", ["path": path, "confirm": true]) }
            }
        } message: { Text(verbatim: restore.v?.1 ?? "") }
    }

    private func tabButton(_ item: SettingsTab) -> some View {
        Button { tab = item } label: {
            VStack(spacing: 3) {
                Image(systemName: item.icon).font(.title3)
                Text(verbatim: item.title).font(.caption).lineLimit(1).minimumScaleFactor(0.8)
            }
            .foregroundStyle(tab == item ? Theme.mint : Theme.muted)
            .frame(maxWidth: .infinity).frame(height: 46)
            .background(Theme.elevated.opacity(tab == item ? 0.9 : 0), in: RoundedRectangle(cornerRadius: 8))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("settings-\(item.rawValue)")
        .accessibilityAddTraits(tab == item ? .isSelected : [])
    }

    /// Fill `box` when the stored value changed, not on every refresh.
    private func fill(_ box: Box<String>, _ key: String, _ stored: String) {
        guard filled.v[key] != stored else { return }
        filled.v[key] = stored
        box.v = stored
    }

    private func flag(_ key: String, _ title: String, _ fallback: Bool = false, then: ((Bool) async -> Bool)? = nil) -> some View {
        Toggle(title, isOn: Binding(get: { store.flag(key, default: fallback) }, set: { on in
            Task {
                if let then, !(await then(on)) { return }
                await store.send("settings.update", ["key": key, "value": on])
            }
        }))
    }

    private func set(_ key: String, _ value: Any) { write("settings.update", ["key": key, "value": value]) }
    private func write(_ method: String, _ params: [String: Any]) { Task { await store.send(method, params) } }

    private func chooseWallpaper() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        NSApp.activate(ignoringOtherApps: true)
        if panel.runModal() == .OK, let url = panel.url { wallpaper = url.path }
    }

    private var general: some View {
        Section(L("General", "Umum")) {
            Picker(L("Language", "Bahasa"), selection: Binding(get: { store.string("locale") ?? "" }, set: { code in
                UserDefaults.standard.set(code.isEmpty ? nil : code, forKey: "locale")
                set("locale", code.isEmpty ? NSNull() : code as Any)
            })) {
                Text(L("System", "Sistem")).tag("")
                Text("English").tag("en")
                Text("Bahasa Indonesia").tag("id")
            }
            Picker(L("Profile", "Profil"), selection: Binding(get: { store.string("profile") ?? "developer" }, set: { set("profile", $0) })) {
                ForEach(Profile.allCases) { Text(verbatim: $0.title).tag($0.rawValue) }
            }
            Picker(L("Theme", "Tema"), selection: Binding(get: { theme.isEmpty ? "dark" : theme }, set: { name in
                theme = name
                set("theme", name)
            })) {
                ForEach(ThemeName.allCases) { Text(verbatim: $0.title).tag($0.rawValue) }
            }
            HStack {
                Text(L("Wallpaper", "Wallpaper"))
                Spacer()
                Text(verbatim: wallpaper.isEmpty ? L("None", "Tidak ada") : (wallpaper as NSString).lastPathComponent).foregroundStyle(.secondary)
                Button(L("Choose picture…", "Pilih gambar…"), action: chooseWallpaper)
                if !wallpaper.isEmpty { Button(L("Remove", "Hapus")) { wallpaper = "" } }
            }
            Picker(L("Timezone", "Zona waktu"), selection: Binding(get: { store.string("timezone") ?? TimeZone.current.identifier }, set: { set("timezone", $0) })) {
                ForEach(TimeZone.knownTimeZoneIdentifiers, id: \.self) { Text($0).tag($0) }
            }
            Toggle(L("Open Alena at login", "Buka Alena saat login"), isOn: Binding(get: { LoginItem.enabled }, set: { on in
                do { try LoginItem.set(on) } catch { store.errorMessage = error.localizedDescription }
                store.objectWillChange.send()
            })).disabled(!Notifier.shared.available)
            flag("notifications", L("Notifications", "Notifikasi")) { on in on ? await Notifier.shared.requestPermission() : true }
            let quiet = store.settings["quiet_hours"] as? [String: String]
            let start = clock(quiet?["start"]), end = clock(quiet?["end"])
            Toggle(L("Quiet hours (no notifications)", "Jam senyap (tanpa notifikasi)"), isOn: Binding(get: { start != nil && end != nil }, set: { on in
                set("quiet_hours", on ? ["start": "22:00", "end": "07:00"] as Any : NSNull())
            }))
            if let start, let end {
                HStack {
                    DatePicker(L("From", "Dari"), selection: Binding(get: { start }, set: { set("quiet_hours", ["start": clockText($0), "end": clockText(end)]) }), displayedComponents: .hourAndMinute)
                    DatePicker(L("until", "sampai"), selection: Binding(get: { end }, set: { set("quiet_hours", ["start": clockText(start), "end": clockText($0)]) }), displayedComponents: .hourAndMinute)
                }
            }
            flag("calendar", L("Add time blocks to Calendar", "Tambahkan blok waktu ke Calendar")) { on in on ? await CalendarBridge.requestAccess() : true }
        }
    }

    @ViewBuilder private var workspaces: some View {
        Section(L("Workspaces", "Workspace")) {
            ForEach(store.workspaces.filter { $0.mode != "inbox" }) { w in
                HStack {
                    RenameField(workspace: w)
                    Text(verbatim: codeText(w.mode)).foregroundStyle(.secondary)
                    Spacer()
                    Button(L("Archive…", "Arsipkan…")) { archiving.v = w }
                }
                if let folder = w.localPath, !folder.isEmpty { Text(verbatim: folder).font(.caption).foregroundStyle(.secondary).textSelection(.enabled) }
            }
            HStack {
                TextField(L("New workspace name", "Nama workspace baru"), text: $workspaceName.v)
                    .accessibilityLabel(L("New workspace name", "Nama workspace baru"))
                Picker("", selection: $workspaceMode.v) {
                    ForEach(["project", "personal"], id: \.self) { Text(verbatim: codeText($0)).tag($0) }
                }.labelsHidden().frame(width: 120)
                Button(L("Create", "Buat")) {
                    Task {
                        if await store.send("workspaces.create", ["name": workspaceName.v, "mode": workspaceMode.v, "timezone": store.string("timezone") ?? TimeZone.current.identifier]) { workspaceName.v = "" }
                    }
                }.disabled(workspaceName.v.isEmpty)
            }
        }
        .confirmationDialog(L("Archive this workspace? Its tasks are kept but leave every list, and Alena cannot bring it back yet.", "Arsipkan workspace ini? Tugasnya tetap tersimpan tetapi hilang dari semua daftar, dan Alena belum bisa mengembalikannya."),
                            isPresented: Binding(get: { archiving.v != nil }, set: { if !$0 { archiving.v = nil } })) {
            Button(L("Archive", "Arsipkan"), role: .destructive) {
                if let w = archiving.v { write("workspaces.archive", ["workspace_id": w.id, "expected_version": w.version]) }
            }
        } message: { Text(verbatim: archiving.v?.name ?? "") }
        Section(L("Git status under the task list", "Status Git di bawah daftar tugas")) {
            workspacePicker($linkWorkspace.v)
            HStack {
                Text(verbatim: repo.v.isEmpty ? L("No folder chosen.", "Belum ada folder.") : repo.v).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                Spacer()
                Button(L("Choose folder…", "Pilih folder…"), action: chooseRepository)
                if !repo.v.isEmpty { Button(L("Remove", "Hapus")) { saveRepository(nil) } }
            }
            Toggle(L("List GitHub pull requests with `gh` (contacts GitHub)", "Tampilkan pull request GitHub lewat `gh` (menghubungi GitHub)"), isOn: Binding(
                get: { (store.settings["git"] as? [String: Any])?["github_prs"] as? Bool ?? false },
                set: { on in
                    var value = store.settings["git"] as? [String: Any] ?? [:]
                    value["github_prs"] = on
                    set("git", value)
                }))
        }
    }

    private func workspacePicker(_ choice: Binding<String>) -> some View {
        Picker(L("Workspace", "Workspace"), selection: choice) {
            ForEach(store.workspaces) { Text(verbatim: $0.name).tag($0.id) }
        }.onChange(of: choice.wrappedValue) { Task { await load() } }
    }

    private func chooseRepository() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        if panel.runModal() == .OK, let url = panel.url { saveRepository(url.path) }
    }

    private func saveRepository(_ folder: String?) {
        var value = store.settings["git"] as? [String: Any] ?? [:]
        value[linkWorkspace.v] = folder
        repo.v = folder ?? ""
        set("git", value)
    }

    @ViewBuilder private var desktop: some View {
        Section("Widget") {
            Toggle(L("Show the Alena widget on the desktop", "Tampilkan widget Alena di desktop"), isOn: Binding(get: { widgets.isShown(.assistant) }, set: { widgets.setShown(.assistant, $0) }))
            ForEach(widgets.instances.filter { $0.visible != 0 && WidgetKind(rawValue: $0.widgetType) != nil }) { w in
                Toggle(L("Keep it above other windows", "Selalu di atas jendela lain"), isOn: Binding(get: { w.mode == "floating" }, set: { widgets.update(w, mode: $0 ? "floating" : "desktop") }))
                Toggle(L("Lock position and size", "Kunci posisi dan ukuran"), isOn: Binding(get: { w.locked != 0 }, set: { widgets.update(w, locked: $0) }))
            }
            flag("widgets_all_spaces", L("Show it on all Spaces", "Tampilkan di semua Space"), true)
            Button(L("Reset position", "Atur ulang posisi")) { widgets.resetLayout() }
        }
        Section(L("Status island", "Status island")) {
            flag("island", L("Show today's progress at the top of the screen", "Tampilkan progres hari ini di atas layar"))
            flag("island_fullscreen", L("Also over full-screen apps", "Juga di atas aplikasi layar penuh")).disabled(!store.flag("island"))
        }
        Section {
            HStack {
                TextField(L("Layout name", "Nama tata letak"), text: $profile.v)
                    .accessibilityLabel(L("Layout name", "Nama tata letak"))
                Button(L("Use", "Pakai")) { set("layout_profile", profile.v.trimmingCharacters(in: .whitespaces)) }
                    .disabled(profile.v.trimmingCharacters(in: .whitespaces).isEmpty || profile.v == widgets.profile)
            }
        } header: { Text(L("Saved layouts", "Tata letak tersimpan")) } footer: {
            Text(L("Each name keeps its own widget position, for example \"desk\" and \"travel\".", "Tiap nama menyimpan posisi widget sendiri, misalnya \"meja\" dan \"perjalanan\"."))
        }
    }

    @StateObject private var otherKind = Box("standalone")
    @StateObject private var otherPath = Box("")

    private var runtime: some View {
        Section(L("Agent sessions per workspace", "Sesi agent per workspace")) {
            Text(L("A linked Herdr workspace lets you send this workspace's tasks to the agents in it. \"Add project…\" in the widget does this for you.", "Workspace Herdr yang tertaut membuat tugas workspace ini bisa dikirim ke agent di dalamnya. \"Tambah project…\" di widget melakukannya otomatis.")).font(.caption).foregroundStyle(.secondary)
            workspacePicker($linkWorkspace.v)
            ForEach(links.v) { link in
                HStack {
                    Text(verbatim: "Herdr \(link.externalWorkspaceId)")
                    Spacer()
                    Button(L("Unlink", "Lepas")) { write("workspaces.unlink_runtime", ["link_id": link.id]) }
                }
            }
            let free = store.agents.filter { $0.workspaceId == nil && $0.connectionId != nil && $0.capabilities?.externalWorkspaceId != nil }
            if !free.isEmpty {
                Menu(L("Link a running agent…", "Tautkan agent yang berjalan…")) {
                    ForEach(free) { agent in
                        Button("\(agent.displayName) — \(agent.connectionName) \(agent.capabilities?.externalWorkspaceId ?? "")") {
                            write("workspaces.link_runtime", ["workspace_id": linkWorkspace.v, "connection_id": agent.connectionId ?? "", "external_workspace_id": agent.capabilities?.externalWorkspaceId ?? ""])
                        }
                    }
                }
            }
            DisclosureGroup(L("Advanced: link by id, or another runtime", "Lanjutan: tautkan dengan ID, atau runtime lain")) {
                Picker(L("Connection", "Koneksi"), selection: $connection.v) {
                    Text("—").tag("")
                    ForEach(runtimes.v) { Text(verbatim: $0.name).tag($0.id) }
                }
                HStack {
                    TextField(L("Herdr workspace id (e.g. w1)", "ID workspace Herdr (mis. w1)"), text: $external.v)
                        .accessibilityLabel(L("Herdr workspace id (e.g. w1)", "ID workspace Herdr (mis. w1)"))
                    Button(L("Link", "Tautkan")) {
                        write("workspaces.link_runtime", ["workspace_id": linkWorkspace.v, "connection_id": connection.v, "external_workspace_id": external.v])
                    }.disabled(connection.v.isEmpty || external.v.isEmpty)
                }
                Picker(L("Other runtime", "Runtime lain"), selection: $otherKind.v) {
                    Text(L("File inbox", "Kotak file")).tag("standalone")
                    Text(L("tmux (view only)", "tmux (lihat saja)")).tag("tmux")
                }
                HStack {
                    TextField(L("Folder or socket path", "Path folder atau socket"), text: $otherPath.v)
                        .accessibilityLabel(L("Folder or socket path", "Path folder atau socket"))
                    Button(L("Connect", "Hubungkan")) {
                        write("runtimes.connect", ["kind": otherKind.v, "name": otherKind.v, "endpoint": otherPath.v])
                    }.disabled(!otherPath.v.hasPrefix("/"))
                }
            }
        }
    }

    /// The same as `DEFAULT_MODEL` in crates/assistant/src/chatgpt.rs.
    private let chatGPTModel = "gpt-6-luna"
    private var usesChatGPT: Bool {
        ((store.settings["assistant_provider"] as? [String: Any])?["model"] as? String)?.hasPrefix("gpt-") == true
    }

    private func loadAccount() async {
        let status = await store.raw("secrets.status")
        credential.v = status?["credential_source"] as? String ?? "?"
        account.v = status?["account"] as? String ?? ""
    }

    private func signIn() {
        Task {
            guard let link = await store.raw("secrets.login")?["url"] as? String, let url = URL(string: link),
                  url.scheme == "https" else { return }
            NSWorkspace.shared.open(url)
            // The daemon waits five minutes for the browser; show the result when it lands.
            account.v = ""
            for _ in 0..<100 where account.v.isEmpty {
                try? await Task.sleep(for: .seconds(3))
                await loadAccount()
            }
            guard !account.v.isEmpty else { return }
            if !usesChatGPT {
                model.v = chatGPTModel
                set("assistant_provider", ["model": model.v] as Any)
            }
            set("assistant_mode", "internal")
        }
    }

    private var assistant: some View {
        Section(L("Assistant", "Asisten")) {
            Picker(L("Mode", "Mode"), selection: Binding(get: { store.string("assistant_mode") ?? "off" }, set: { set("assistant_mode", $0) })) {
                Text(L("Off", "Mati")).tag("off")
                Text(L("External PM (a coding agent session)", "PM eksternal (sesi coding agent)")).tag("external_pm")
                Text(L("Internal (Claude API or ChatGPT)", "Internal (API Claude atau ChatGPT)")).tag("internal")
            }
            if store.string("assistant_mode") == "external_pm" {
                if !store.agents.contains(where: \.fresh) { Text(L("No live agent session. Connect one on the Agents screen first.", "Belum ada sesi agent aktif. Hubungkan dulu di layar Agent.")).font(.caption) }
                Picker(L("PM session", "Sesi PM"), selection: Binding(
                    get: { (store.settings["pm_target"] as? [String: Any])?["agent_session_id"] as? String ?? "" },
                    set: { id in
                        if let agent = store.agents.first(where: { $0.id == id }) {
                            set("pm_target", ["agent_session_id": agent.id, "fingerprint": agent.targetFingerprint])
                        }
                    })) {
                    Text("—").tag("")
                    ForEach(store.agents.filter(\.fresh)) { Text(verbatim: "\($0.displayName) — \($0.connectionName)").tag($0.id) }
                }
            }
            if store.string("assistant_mode") == "internal" {
                Picker(L("Model from", "Model dari"), selection: Binding(
                    get: { usesChatGPT },
                    set: { gpt in
                        model.v = gpt ? chatGPTModel : ""
                        set("assistant_provider", gpt ? ["model": model.v] as Any : NSNull())
                    })) {
                    Text("Claude (API key)").tag(false)
                    Text(L("ChatGPT (your subscription)", "ChatGPT (langganan kamu)")).tag(true)
                }
                if !usesChatGPT {
                    HStack {
                        SecureField(L("Anthropic API key (stored in Keychain)", "API key Anthropic (disimpan di Keychain)"), text: $apiKey.v)
                            .accessibilityLabel(L("Anthropic API key (stored in Keychain)", "API key Anthropic (disimpan di Keychain)"))
                        Button(L("Store", "Simpan")) {
                            let key = apiKey.v
                            apiKey.v = ""
                            write("secrets.set", ["provider_key": key])
                        }.disabled(apiKey.v.isEmpty)
                        Button(L("Remove", "Hapus")) { write("secrets.delete", [:]) }.disabled(credential.v != "keychain")
                    }
                    Text(credential.v == "keychain" ? L("A key is stored. Usage is billed by Anthropic.", "API key tersimpan. Pemakaian ditagih Anthropic.")
                         : credential.v == "environment" ? L("Using ANTHROPIC_API_KEY from the environment. Usage is billed by Anthropic.", "Memakai ANTHROPIC_API_KEY dari environment. Pemakaian ditagih Anthropic.")
                         : L("No key stored. An Anthropic command-line sign-in is used if there is one.", "Belum ada API key. Login Anthropic di command line dipakai kalau ada.")).font(.caption)
                } else {
                    chatGPTAccount
                    Text(L("Unofficial: it signs in the way the Codex CLI does, so OpenAI may change it or restrict the account. Messages go to OpenAI.", "Tidak resmi: login meniru Codex CLI, jadi OpenAI bisa mengubahnya atau membatasi akun. Pesan dikirim ke OpenAI.")).font(.caption).foregroundStyle(.orange)
                }
                HStack {
                    TextField(L("Model name", "Nama model"), text: $model.v, prompt: Text(verbatim: usesChatGPT ? chatGPTModel : "claude-opus-5-6"))
                        .accessibilityLabel(L("Model name", "Nama model"))
                    Button(L("Save", "Simpan")) { set("assistant_provider", model.v.isEmpty ? NSNull() : ["model": model.v] as Any) }
                            .disabled(model.v == filled.v["model"])
                }
                HStack {
                    Button(L("Check connection", "Cek koneksi")) {
                        Task {
                            provider.v = L("Checking…", "Memeriksa…")
                            let out = await store.raw("assistant.check")
                            let model = out?["model"] as? String ?? "?"
                            let vendor = out?["provider"] as? String ?? "?"
                            provider.v = out?["ok"] as? Bool == true
                                ? L("\(vendor): connected, using \(model).", "\(vendor): terhubung, memakai \(model).")
                                : "\(vendor): \(out?["detail"] as? String ?? L("no answer", "tidak ada jawaban"))"
                        }
                    }
                    Text(verbatim: provider.v).font(.caption)
                }
                flag("assistant_allow_writes", L("May create and edit local tasks when you ask", "Boleh membuat dan mengubah tugas lokal saat diminta"))
            } else if !account.v.isEmpty {
                // Still signed in while the assistant is off: signing out stays possible.
                chatGPTAccount
            }
        }
    }

    private var chatGPTAccount: some View {
        HStack {
            Button(L("Sign in with ChatGPT", "Login dengan ChatGPT")) { signIn() }
            Button(L("Sign out", "Keluar")) { Task { await store.send("secrets.logout"); await loadAccount() } }
                .disabled(account.v.isEmpty)
            Text(account.v.isEmpty
                 ? L("Not signed in.", "Belum login.")
                 : L("Signed in as \(account.v).", "Login sebagai \(account.v).")).font(.caption)
        }
    }

    private var access: some View {
        Section(L("Access for agents and MCP clients", "Akses untuk agent dan klien MCP")) {
            if grants.v.isEmpty { Text(L("Nothing has access.", "Belum ada yang punya akses.")).foregroundStyle(.secondary) }
            ForEach(grants.v, id: \.self) { grant in
                HStack {
                    Text(verbatim: grant["text"] ?? "").font(.caption)
                    Spacer()
                    if grant["state"] != "revoked" {
                        Button(L("Renew", "Perpanjang")) { write("grants.renew", ["grant_id": grant["id"] ?? "", "ttl_hours": tokenDays.v * 24]) }
                        Button(L("Revoke", "Cabut")) { write("grants.revoke", ["grant_id": grant["id"] ?? ""]) }
                    }
                }
            }
            if grants.v.contains(where: { $0["state"] != "active" }) {
                Button(L("Remove revoked and expired access", "Hapus akses yang dicabut dan kedaluwarsa")) { write("grants.remove_inactive", [:]) }
            }
            Picker(L("Access for agents Alena starts", "Akses agent yang dimulai Alena"), selection: Binding(
                get: { (store.settings["agent_grant_days"] as? Int) ?? 30 },
                set: { set("agent_grant_days", $0) }
            )) {
                Text(L("1 day", "1 hari")).tag(1)
                Text(L("7 days", "7 hari")).tag(7)
                Text(L("30 days", "30 hari")).tag(30)
            }
            Picker(L("New or renewed access lasts", "Akses baru atau diperpanjang berlaku"), selection: $tokenDays.v) {
                Text(L("1 day", "1 hari")).tag(1)
                Text(L("7 days", "7 hari")).tag(7)
                Text(L("30 days", "30 hari")).tag(30)
            }
            workspacePicker($tokenWorkspace.v)
            Button(L("Create a token for this workspace", "Buat token untuk workspace ini")) {
                Task {
                    let grant = await store.raw("grants.create", ["kind": "external_pm", "label": "PM client", "workspace_ids": [tokenWorkspace.v], "ttl_hours": tokenDays.v * 24])
                    mcpCommand.v = grant?["mcp_command"] as? String ?? ""
                    await load()
                }
            }.disabled(tokenWorkspace.v.isEmpty)
            if !mcpCommand.v.isEmpty {
                Text(L("To connect Claude Code, run this in your terminal. The token stays in a private file.", "Untuk menghubungkan Claude Code, jalankan ini di terminal Anda. Token disimpan di file privat.")).font(.caption)
                Text(verbatim: mcpCommand.v).font(.caption.monospaced()).textSelection(.enabled)
                Button(L("Copy command", "Salin perintah")) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(mcpCommand.v, forType: .string)
                }
                Button(L("Hide", "Sembunyikan")) { mcpCommand.v = "" }
            }
        }
    }

    @ViewBuilder private var remembered: some View {
        Section("Brainstorm") {
            flag("brainstorm_consent", L("Brainstorm may send messages and project files to Anthropic", "Brainstorm boleh mengirim pesan dan file project ke Anthropic"))
        }
        Section(L("What the assistant remembers", "Yang diingat asisten")) {
            ForEach(memory.v) { m in
                HStack {
                    Text(verbatim: m.content)
                    Spacer()
                    Button(role: .destructive) { write("memory.delete", ["id": m.id]) } label: { Image(systemName: "trash") }
                        .accessibilityLabel(L("Forget", "Lupakan"))
                }
            }
            TextField(L("Add a preference or fact", "Tambah preferensi atau fakta"), text: $fact.v).onSubmit {
                Task { if await store.send("memory.save", ["content": fact.v]) { fact.v = "" } }
            }
            .accessibilityLabel(L("Add a preference or fact", "Tambah preferensi atau fakta"))
        }
    }

    private var safety: some View {
        Section(L("Approvals", "Persetujuan")) {
            flag("direct_approval", L("Approve agent requests from Alena (needs Touch ID or password each time)", "Setujui permintaan agent dari Alena (perlu Touch ID atau password tiap kali)")) { on in
                guard on else { return true }
                let key = OwnerKey(directory: store.directory)
                guard OwnerKey.isSupported else {
                    store.errorMessage = L("This Mac has no Secure Enclave. Direct approval stays off.", "Mac ini tidak punya Secure Enclave. Persetujuan langsung tetap mati.")
                    return false
                }
                do {
                    let publicKey = key.exists ? try key.publicKey() : try key.create()
                    return await store.send("security.enroll_owner_key", ["public_key": publicKey])
                } catch {
                    store.errorMessage = error.localizedDescription
                    return false
                }
            }
        }
    }

    @StateObject private var erasing = Box(false)

    private var data: some View {
        Section(L("Data", "Data")) {
            Text(verbatim: store.directory.path).font(.caption).textSelection(.enabled)
            Button(L("Back up now", "Backup sekarang")) { write("backup.create", [:]) }
            // Newest first, whether made by hand or by the daily backup.
            ForEach(backups.v.sorted { (backupLabel($0)?.date ?? .distantPast) > (backupLabel($1)?.date ?? .distantPast) }.prefix(10), id: \.self) { path in
                HStack {
                    Text(verbatim: backupLabel(path)?.text ?? URL(fileURLWithPath: path).lastPathComponent).help(path)
                    Spacer()
                    Button(L("Restore…", "Pulihkan…")) {
                        Task {
                            guard let preview = await store.raw("backup.restore_preview", ["path": path]) else { return }
                            guard preview["compatible"] as? Bool == true else {
                                store.errorMessage = L("This backup is damaged or from a newer Alena.", "Backup ini rusak atau dari Alena yang lebih baru.")
                                return
                            }
                            let (spaces, tasks) = (preview["workspaces"] as? Int ?? 0, preview["tasks"] as? Int ?? 0)
                            restore.v = (path, L("\(backupLabel(path)?.text ?? ""): \(spaces) workspaces, \(tasks) tasks. The current database is kept beside it.", "\(backupLabel(path)?.text ?? ""): \(spaces) workspace, \(tasks) tugas. Database sekarang disimpan di sebelahnya."))
                        }
                    }
                }
            }
            Button(L("Export my data…", "Ekspor data saya…")) { exportData() }
            Button(L("Delete all data…", "Hapus semua data…"), role: .destructive) { erasing.v = true }
                .confirmationDialog(L("Delete every task, report and backup? This cannot be undone.", "Hapus semua tugas, laporan dan backup? Tidak bisa dibatalkan."), isPresented: $erasing.v) {
                    Button(L("Delete everything", "Hapus semuanya"), role: .destructive) { write("data.delete", ["confirm": "DELETE"]) }
                }
            Button(L("Export diagnostics (no task content)…", "Ekspor diagnostik (tanpa isi tugas)…")) {
                Task {
                    if let all = await store.raw("system.diagnostics"), let text = try? JSONSerialization.data(withJSONObject: all, options: [.prettyPrinted, .sortedKeys]) {
                        export(text, "alena-diagnostics.json")
                    }
                }
            }
        }
    }

    private func exportData() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "alena-export.json"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        // Written beside the old file and swapped in, so a failure keeps the old one.
        let temporary = url.deletingLastPathComponent().appendingPathComponent(".alena-\(UUID().uuidString).tmp")
        Task {
            guard await store.raw("data.export", ["path": temporary.path]) != nil else { return }
            do { _ = try FileManager.default.replaceItemAt(url, withItemAt: temporary) } catch { store.errorMessage = error.localizedDescription }
        }
    }

    private func load() async {
        fill(model, "model", (store.settings["assistant_provider"] as? [String: Any])?["model"] as? String ?? "")
        if linkWorkspace.v.isEmpty { linkWorkspace.v = store.inbox?.id ?? "" }
        if tokenWorkspace.v.isEmpty { tokenWorkspace.v = linkWorkspace.v }
        // Reload the folder field only when the workspace changes, so typing is not wiped.
        if repoLoaded.v != linkWorkspace.v {
            repoLoaded.v = linkWorkspace.v
            repo.v = (store.settings["git"] as? [String: Any])?[linkWorkspace.v] as? String ?? ""
        }
        fill(profile, "layout", widgets.profile)
        let listed = await store.raw("grants.list")?["items"] as? [[String: Any]] ?? []
        let names = Dictionary(store.workspaces.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
        let now = ISO8601DateFormatter().string(from: Date())
        grants.v = listed.map { row in
            let expires = row["expires_at"] as? String ?? ""
            let state = !(row["revoked_at"] is NSNull) ? "revoked" : expires < now ? "expired" : "active"
            let scope = (row["workspaces"] as? [String] ?? []).map { names[$0] ?? $0 }.joined(separator: ", ")
            let label = state == "revoked" ? L("revoked", "dicabut") : state == "expired" ? L("expired", "kedaluwarsa") : L("until \(when(expires))", "sampai \(when(expires))")
            return ["id": row["id"] as? String ?? "", "state": state, "text": "\(row["label"] as? String ?? "") · \(codeText(row["kind"] as? String ?? "")) · \(scope) · \(label)"]
        }
        backups.v = await store.raw("backup.list")?["items"] as? [String] ?? []
        runtimes.v = await store.fetch(Page<Runtime>.self, "runtimes.list")?.items ?? []
        links.v = await store.fetch(Page<RuntimeLink>.self, "workspaces.links", ["workspace_id": linkWorkspace.v])?.items ?? []
        memory.v = await store.fetch(Page<MemoryFact>.self, "memory.list")?.items ?? []
        // In every mode: a signed-in account must be shown, and must be possible to sign out.
        await loadAccount()
    }
}

/// Rename in place; the daemon decides whether the name is accepted.
struct RenameField: View {
    @EnvironmentObject var store: AppStore
    let workspace: Workspace
    @StateObject private var name = Box("")

    var body: some View {
        TextField(L("Name", "Nama"), text: $name.v)
            .accessibilityLabel(L("Name", "Nama"))
            .labelsHidden()
            .onAppear { name.v = workspace.name }
            .onSubmit {
                Task {
                    if !(await store.send("workspaces.update", ["workspace_id": workspace.id, "expected_version": workspace.version, "patch": ["name": name.v]])) {
                        name.v = workspace.name
                    }
                }
            }
    }
}
