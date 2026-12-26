import AlenaKit
import AppKit
import SwiftUI

/// A project is a workspace with a folder. Picking one focuses the widget on its tasks and agents.
struct ProjectMenu: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController

    private var projects: [Workspace] { store.workspaces.filter { $0.localPath?.isEmpty == false } }

    var body: some View {
        Menu {
            Picker("Project", selection: $widgets.project) {
                Text(L("All projects", "Semua project")).tag("")
                ForEach(projects) { Text(verbatim: $0.name).tag($0.id) }
            }
            .pickerStyle(.inline).labelsHidden()
            Button(L("Add project…", "Tambah project…"), action: add).disabled(!store.writable)
        } label: {
            Label(projects.first { $0.id == widgets.project }?.name ?? L("All projects", "Semua project"), systemImage: "folder")
        }
        .fixedSize()
        .accessibilityIdentifier("project-menu")
        // A remembered project that no longer exists would filter every list to nothing.
        .onChange(of: store.workspaces.map(\.id), initial: true) { _, ids in
            if !ids.isEmpty, !ids.contains(widgets.project) { widgets.project = "" }
        }
    }

    /// Choosing a folder is the whole setup: a workspace for it, and Claude started there.
    private func add() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = L("Add project", "Tambah project")
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let folder = panel.url else { return }
        Task {
            if let existing = store.workspaces.first(where: { $0.localPath == folder.path }) {
                widgets.project = existing.id
                return
            }
            let out = await store.raw(
                "workspaces.create",
                ["name": folder.lastPathComponent, "mode": "project", "local_path": folder.path, "timezone": TimeZone.current.identifier])
            await store.refresh()
            guard let id = out?["id"] as? String else { return }
            widgets.project = id
            await store.startAgent(in: id)
        }
    }
}

extension AppStore {
    /// The owner asked for an agent in this project's folder. Alena does not start Herdr itself.
    @MainActor
    func startAgent(in workspace: String) async {
        var runtime = await herdrConnection()
        if runtime == nil {
            let found = await fetch(Page<Endpoint>.self, "runtimes.discover")?.items.first { $0.kind == "herdr" }
            if let found {
                await send("runtimes.connect", ["kind": found.kind, "name": found.name, "endpoint": found.endpoint])
                // The adapter comes up on the daemon's next tick.
                for _ in 0..<10 where runtime == nil {
                    try? await Task.sleep(for: .milliseconds(500))
                    runtime = await herdrConnection()
                }
            }
        }
        guard let runtime else {
            errorMessage = L("Run `herdr` in a terminal first, then start the agent.", "Jalankan `herdr` di terminal dulu, lalu mulai agent.")
            return
        }
        await send("runtimes.open_project", ["workspace_id": workspace, "connection_id": runtime.id])
    }

    @MainActor
    private func herdrConnection() async -> Runtime? {
        await fetch(Page<Runtime>.self, "runtimes.list")?.items.first { $0.kind == "herdr" && $0.status == "online" }
    }
}
