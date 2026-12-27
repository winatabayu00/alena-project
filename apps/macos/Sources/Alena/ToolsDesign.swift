import AlenaKit
import AppKit
import ImageIO
import SwiftUI

/// Items of one kind for the current project, and the ones for all projects.
@MainActor
private func loadItems(_ store: AppStore, _ kind: String, _ project: String) async -> [ToolItem] {
    var params: [String: Any] = ["kind": kind]
    if !project.isEmpty { params["workspace_id"] = project }
    return await store.fetch(Page<ToolItem>.self, "tools_data.list", params)?.items ?? []
}

/// Creates an item in the current project, or changes `item` without moving it.
@MainActor
private func save(_ store: AppStore, _ kind: String, _ project: String, _ item: ToolItem?, _ data: [String: Any]) async -> Bool {
    var params: [String: Any] = ["kind": kind, "data": data]
    if let item {
        params["id"] = item.id
        params["expected_version"] = item.version
        if let workspace = item.workspaceId { params["workspace_id"] = workspace }
    } else if !project.isEmpty {
        params["workspace_id"] = project
    }
    return await store.send("tools_data.save", params)
}

private struct DeleteButton: View {
    @EnvironmentObject var store: AppStore
    let id: String
    let label: String

    var body: some View {
        Button(role: .destructive) { Task { await store.send("tools_data.delete", ["id": id]) } } label: { Image(systemName: "trash") }
            .buttonStyle(.plain).accessibilityLabel(label)
    }
}

/// Accepts "12", "12.5" and "12,5".
func decimal(_ text: String) -> Double? {
    Double(text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: "."))
}

struct TargetsTool: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var items = Box<[ToolItem]>([])
    @StateObject private var name = Box("")
    @StateObject private var goal = Box("")
    @StateObject private var unit = Box("")

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    if items.v.isEmpty { Text(L("No targets yet.", "Belum ada target.")).foregroundStyle(Theme.muted) }
                    ForEach(items.v) { TargetRow(item: $0).id("\($0.id)-\($0.version)") }
                }
            }
            HStack {
                TextField(L("Name", "Nama"), text: $name.v)
                TextField(L("Target", "Target"), text: $goal.v).frame(width: 90)
                TextField(L("Unit", "Satuan"), text: $unit.v).frame(width: 70)
                Button(L("Add", "Tambah")) {
                    let data: [String: Any] = ["name": name.v, "goal": decimal(goal.v) ?? 0, "actual": 0, "unit": unit.v]
                    Task {
                        if await save(store, "kpi", widgets.project, nil, data) { (name.v, goal.v, unit.v) = ("", "", "") }
                    }
                }
                .disabled(name.v.isEmpty || (decimal(goal.v) ?? 0) <= 0 || !store.writable)
            }
        }
        .task(id: "\(store.revision) \(widgets.project)") { items.v = await loadItems(store, "kpi", widgets.project) }
    }
}

private struct TargetRow: View {
    @EnvironmentObject var store: AppStore
    let item: ToolItem
    @StateObject private var actual = Box("")

    var body: some View {
        let goal = item.data.goal ?? 1, done = item.data.actual ?? 0
        VStack(alignment: .leading, spacing: 3) {
            HStack {
                Text(verbatim: item.data.name ?? "")
                Spacer()
                TextField(L("Achieved", "Capaian"), text: $actual.v).frame(width: 90)
                    .onSubmit {
                        guard let value = decimal(actual.v) else { return }
                        let data: [String: Any] = ["name": item.data.name ?? "", "goal": goal, "actual": value, "unit": item.data.unit ?? ""]
                        Task { _ = await save(store, "kpi", "", item, data) }
                    }
                Text(verbatim: "/ \(goal.formatted()) \(item.data.unit ?? "")").foregroundStyle(Theme.muted)
                DeleteButton(id: item.id, label: L("Delete target", "Hapus target"))
            }
            ProgressView(value: min(done / goal, 1)).accessibilityLabel(item.data.name ?? "")
                .accessibilityValue("\(Int(done / goal * 100))%")
        }
        .onAppear { actual.v = done.formatted(.number.grouping(.never)) }
    }
}

/// "#A0B1C2" to a colour; nil for anything else.
func paletteColor(_ hex: String) -> Color? {
    guard hex.count == 7, hex.hasPrefix("#"), let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
    return Theme.hex(value)
}

func hexText(_ color: Color) -> String? {
    guard let c = NSColor(color).usingColorSpace(.sRGB) else { return nil }
    let byte = { (v: CGFloat) in Int((min(max(v, 0), 1) * 255).rounded()) }
    return String(format: "#%02X%02X%02X", byte(c.redComponent), byte(c.greenComponent), byte(c.blueComponent))
}

struct PalettesTool: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var items = Box<[ToolItem]>([])
    @StateObject private var name = Box("")
    @StateObject private var picked = Box(Color.teal)
    @StateObject private var copied = Box("")

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                ColorPicker(L("Colour", "Warna"), selection: $picked.v, supportsOpacity: false)
                Text(verbatim: hexText(picked.v) ?? "").font(.body.monospaced())
                Text(verbatim: copied.v).font(.caption).foregroundStyle(Theme.muted)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if items.v.isEmpty { Text(L("No palettes yet.", "Belum ada palet.")).foregroundStyle(Theme.muted) }
                    ForEach(items.v) { row($0) }
                }
            }
            HStack {
                TextField(L("New palette name", "Nama palet baru"), text: $name.v)
                Button(L("Add", "Tambah")) {
                    Task {
                        if await save(store, "palette", widgets.project, nil, ["name": name.v, "colors": [String]()]) { name.v = "" }
                    }
                }
                .disabled(name.v.isEmpty || !store.writable)
            }
        }
        .task(id: "\(store.revision) \(widgets.project)") { items.v = await loadItems(store, "palette", widgets.project) }
    }

    private func row(_ item: ToolItem) -> some View {
        let colors = item.data.colors ?? []
        let change = { (next: [String]) in
            Task { _ = await save(store, "palette", "", item, ["name": item.data.name ?? "", "colors": next]) }
        }
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(verbatim: item.data.name ?? "")
                Spacer()
                Button(L("Add colour", "Tambah warna"), systemImage: "plus") {
                    if let hex = hexText(picked.v) { _ = change(colors + [hex]) }
                }
                .disabled(colors.count >= 24 || !store.writable)
                DeleteButton(id: item.id, label: L("Delete palette", "Hapus palet"))
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 72), spacing: 6)], alignment: .leading, spacing: 6) {
                ForEach(Array(colors.enumerated()), id: \.offset) { n, hex in
                    VStack(spacing: 2) {
                        RoundedRectangle(cornerRadius: 6).fill(paletteColor(hex) ?? .clear).frame(height: 36)
                        Text(verbatim: hex).font(.caption2.monospaced())
                    }
                    .contentShape(Rectangle())
                    .onTapGesture { copy(hex) }
                    .contextMenu {
                        Button(L("Copy", "Salin")) { copy(hex) }
                        Button(L("Remove", "Hapus"), role: .destructive) { _ = change(colors.enumerated().filter { $0.offset != n }.map(\.element)) }
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(hex)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { copy(hex) }
                }
            }
        }
    }

    private func copy(_ hex: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(hex, forType: .string)
        copied.v = L("Copied \(hex)", "\(hex) disalin")
    }
}

/// Image files directly inside the folder, by name.
func imageFiles(in folder: String, limit: Int = 120) -> [URL] {
    let types: Set<String> = ["png", "jpg", "jpeg", "gif", "heic", "webp", "tif", "tiff", "bmp"]
    let all = (try? FileManager.default.contentsOfDirectory(at: URL(fileURLWithPath: folder), includingPropertiesForKeys: nil, options: .skipsHiddenFiles)) ?? []
    return Array(all.filter { types.contains($0.pathExtension.lowercased()) }.sorted { $0.lastPathComponent < $1.lastPathComponent }.prefix(limit))
}

private func thumbnail(_ url: URL) -> CGImage? {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
    let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 320, kCGImageSourceCreateThumbnailWithTransform: true]
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
}

/// Pictures of a folder the owner picked. They stay on this Mac: not copied, not sent anywhere.
struct MoodboardTool: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var files = Box<[URL]>([])
    @StateObject private var images = Box<[URL: CGImage]>([:])

    private var chosen: [String: Any] { store.settings["moodboard"] as? [String: Any] ?? [:] }
    private var folder: String { chosen[widgets.project.isEmpty ? "all" : widgets.project] as? String ?? "" }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(verbatim: folder.isEmpty ? L("No folder chosen.", "Belum ada folder.") : folder).font(.caption).foregroundStyle(Theme.muted).lineLimit(1)
                Spacer()
                Button(L("Choose folder…", "Pilih folder…"), action: choose).disabled(!store.writable)
            }
            ScrollView {
                if !folder.isEmpty && files.v.isEmpty { Text(L("No pictures in this folder.", "Tidak ada gambar di folder ini.")).foregroundStyle(Theme.muted) }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 120), spacing: 8)], spacing: 8) {
                    ForEach(files.v, id: \.self) { url in
                        Button { NSWorkspace.shared.open(url) } label: {
                            Group {
                                if let image = images.v[url] {
                                    Image(decorative: image, scale: 1).resizable().scaledToFill()
                                } else {
                                    Theme.elevated
                                }
                            }
                            .frame(height: 100).frame(maxWidth: .infinity).clipShape(RoundedRectangle(cornerRadius: 8))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(url.lastPathComponent)
                        .task {
                            guard images.v[url] == nil else { return }
                            let image = await Task.detached { thumbnail(url) }.value
                            images.v[url] = image
                        }
                    }
                }
            }
        }
        .task(id: folder) {
            images.v = [:]
            files.v = folder.isEmpty ? [] : imageFiles(in: folder)
        }
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let url = panel.url else { return }
        var all = chosen
        all[widgets.project.isEmpty ? "all" : widgets.project] = url.path
        Task { await store.send("settings.update", ["key": "moodboard", "value": all]) }
    }
}
