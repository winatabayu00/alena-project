import AlenaKit
import CryptoKit
import SwiftUI

/// The key never leaves the Secure Enclave; the stored blob only works on this phone.
struct EnclaveKey: PhoneKey {
    private static var file: URL { URL.applicationSupportDirectory.appending(path: "phone_key.se") }
    private let key: SecureEnclave.P256.Signing.PrivateKey

    var publicHex: String { hex(key.publicKey.x963Representation) }
    func signatureHex(_ message: String) throws -> String { hex(try key.signature(for: Data(message.utf8)).derRepresentation) }
    private func hex(_ data: Data) -> String { data.map { String(format: "%02x", $0) }.joined() }

    static func stored() -> EnclaveKey? {
        guard let blob = try? Data(contentsOf: file), let key = try? SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: blob) else { return nil }
        return EnclaveKey(key: key)
    }

    static func create() throws -> EnclaveKey {
        let key = try SecureEnclave.P256.Signing.PrivateKey()
        try FileManager.default.createDirectory(at: .applicationSupportDirectory, withIntermediateDirectories: true)
        try key.dataRepresentation.write(to: file, options: [.atomic, .completeFileProtection])
        return EnclaveKey(key: key)
    }
}

@MainActor
final class Mac: ObservableObject {
    @Published private(set) var client: PhoneClient?
    @Published var error: String?
    @Published private(set) var workspaces: [Workspace] = []

    init() {
        let saved = UserDefaults.standard
        if let host = saved.string(forKey: "host"), let device = saved.string(forKey: "device"), let key = EnclaveKey.stored() {
            client = PhoneClient(host: host, port: saved.integer(forKey: "port"), device: device, key: key)
        }
    }

    func pair(_ text: String) async {
        guard let offer = PairingOffer.read(text) else { error = "That is not an Alena pairing code."; return }
        do {
            let key = try EnclaveKey.create()
            let device = try await PhoneClient.pair(offer, name: UIDevice.current.name, key: key)
            let saved = UserDefaults.standard
            saved.set(offer.host, forKey: "host")
            saved.set(offer.port, forKey: "port")
            saved.set(device, forKey: "device")
            client = PhoneClient(host: offer.host, port: offer.port, device: device, key: key)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    func forget() {
        for name in ["host", "port", "device"] { UserDefaults.standard.removeObject(forKey: name) }
        client = nil
    }

    func get<T: Decodable>(_ type: T.Type, _ method: String, _ params: [String: Any] = [:]) async -> T? {
        guard let client else { return nil }
        do {
            let value = try decode(T.self, from: try await client.call(method, params))
            error = nil
            return value
        } catch {
            self.error = error.localizedDescription
            return nil
        }
    }

    /// True only after the Mac acknowledged it.
    @discardableResult
    func send(_ method: String, _ params: [String: Any]) async -> Bool {
        struct Anything: Decodable {}
        return await get(Anything.self, method, params) != nil
    }

    func loadWorkspaces() async {
        if let page = await get(Page<Workspace>.self, "workspaces.list") { workspaces = page.items }
    }
}

@main
struct AlenaPhoneApp: App {
    @StateObject private var mac = Mac()

    var body: some Scene {
        WindowGroup {
            if let client = mac.client {
                TabView {
                    TasksView().tabItem { Label("Tasks", systemImage: "checklist") }
                    CalendarView().tabItem { Label("Calendar", systemImage: "calendar") }
                    ReportView().tabItem { Label("Report", systemImage: "chart.bar") }
                    TalkView(client: client).tabItem { Label("Talk", systemImage: "waveform") }
                }
                .environmentObject(mac)
                .safeAreaInset(edge: .top) {
                    if let error = mac.error { Text(error).font(.footnote).padding(8).frame(maxWidth: .infinity).background(.yellow.opacity(0.3)) }
                }
                .task { await mac.loadWorkspaces() }
            } else {
                PairingView().environmentObject(mac)
            }
        }
    }
}
