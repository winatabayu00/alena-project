import CryptoKit
import Foundation
import Network

/// What the QR code on the Mac carries.
public struct PairingOffer: Codable, Equatable, Sendable {
    public let alena: Int
    public let host: String
    public let port: Int
    public let code: String

    public init(host: String, port: Int, code: String) {
        (alena, self.host, self.port, self.code) = (1, host, port, code)
    }

    /// Only a Tailscale address is accepted, so a stray QR code cannot send the phone elsewhere.
    public static func read(_ text: String) -> PairingOffer? {
        guard let offer = try? JSONDecoder().decode(PairingOffer.self, from: Data(text.utf8)), offer.alena == 1,
              isTailnet(offer.host), (1...65535).contains(offer.port), !offer.code.isEmpty else { return nil }
        return offer
    }

    static func isTailnet(_ host: String) -> Bool {
        let parts = host.split(separator: ".", omittingEmptySubsequences: false).compactMap { UInt8($0) }
        return parts.count == 4 && parts[0] == 100 && (64..<128).contains(parts[1])
    }
}

/// A P-256 key that signs for this phone.
public protocol PhoneKey: Sendable {
    var publicHex: String { get }
    func signatureHex(_ message: String) throws -> String
}

public struct SoftwarePhoneKey: PhoneKey {
    private let key: P256.Signing.PrivateKey
    public init() { key = P256.Signing.PrivateKey() }
    public var publicHex: String { key.publicKey.x963Representation.hex }
    public func signatureHex(_ message: String) throws -> String {
        try key.signature(for: Data(message.utf8)).derRepresentation.hex
    }
}

/// Speaks to the Mac: one signed request per connection over Tailscale.
public struct PhoneClient: Sendable {
    public let host: String
    public let port: Int
    public let device: String
    public let key: any PhoneKey

    public init(host: String, port: Int, device: String, key: any PhoneKey) {
        (self.host, self.port, self.device, self.key) = (host, port, device, key)
    }

    public static func message(device: String, ts: Int, nonce: String, method: String, params: String) -> String {
        "alena-phone-v1\n\(device)\n\(ts)\n\(nonce)\n\(method)\n\(params)"
    }

    public static func pairingMessage(code: String, publicKey: String) -> String {
        "alena-pair-v1\n\(code)\n\(publicKey)"
    }

    /// Returns the device id the Mac gave to this key.
    public static func pair(_ offer: PairingOffer, name: String, key: any PhoneKey) async throws -> String {
        let frame: [String: Any] = [
            "pair": offer.code, "public_key": key.publicHex, "name": name,
            "signature": try key.signatureHex(pairingMessage(code: offer.code, publicKey: key.publicHex)),
        ]
        let data = try await exchange(host: offer.host, port: offer.port, frame: frame)
        struct Paired: Decodable { let device: String }
        return try decode(Paired.self, from: data).device
    }

    public func call(_ method: String, _ params: [String: Any] = [:]) async throws -> Data {
        let text = String(decoding: try JSONSerialization.data(withJSONObject: params), as: UTF8.self)
        let ts = Int(Date().timeIntervalSince1970)
        let nonce = UUID().uuidString
        let frame: [String: Any] = [
            "device": device, "ts": ts, "nonce": nonce, "method": method, "params": text,
            "signature": try key.signatureHex(Self.message(device: device, ts: ts, nonce: nonce, method: method, params: text)),
        ]
        return try await Self.exchange(host: host, port: port, frame: frame)
    }

    /// The reply's `result`, or its error as `RPCError`.
    static func result(of line: Data) throws -> Data {
        guard let reply = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else {
            throw RPCError(code: "UNAVAILABLE", message: "The Mac did not answer")
        }
        if let error = reply["error"] as? [String: Any] {
            throw RPCError(code: error["code"] as? String ?? "ERROR", message: error["message"] as? String ?? "")
        }
        return try JSONSerialization.data(withJSONObject: reply["result"] ?? [String: Any](), options: [.fragmentsAllowed])
    }

    private static func exchange(host: String, port: Int, frame: [String: Any]) async throws -> Data {
        guard let port = NWEndpoint.Port(rawValue: UInt16(clamping: port)) else { throw RPCError(code: "UNAVAILABLE", message: "Bad port") }
        let line = try JSONSerialization.data(withJSONObject: frame) + Data([0x0A])
        let connection = NWConnection(host: NWEndpoint.Host(host), port: port, using: .tcp)
        let queue = DispatchQueue(label: "app.alena.phone")
        let once = Once(connection)
        // A lost response is reported, never resent.
        queue.asyncAfter(deadline: .now() + 30) { once.finish(.failure(RPCError(code: "UNAVAILABLE", message: "The Mac did not answer. Is Tailscale on?"))) }
        let answer: Data = try await withCheckedThrowingContinuation { continuation in
            once.continuation = continuation
            connection.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    connection.send(content: line, completion: .contentProcessed { error in
                        if let error { once.finish(.failure(RPCError(code: "UNAVAILABLE", message: error.localizedDescription))) }
                    })
                    receive(connection, Data(), once)
                case .failed(let error), .waiting(let error):
                    once.finish(.failure(RPCError(code: "UNAVAILABLE", message: "Cannot reach the Mac: \(error.localizedDescription)")))
                default: break
                }
            }
            connection.start(queue: queue)
        }
        return try result(of: answer)
    }

    private static func receive(_ connection: NWConnection, _ so: Data, _ once: Once) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { chunk, _, done, error in
            var all = so
            all.append(chunk ?? Data())
            if let end = all.firstIndex(of: 0x0A) {
                once.finish(.success(all[..<end]))
            } else if done || error != nil || all.count > 4_000_000 {
                once.finish(.failure(RPCError(code: "UNAVAILABLE", message: "The Mac closed the connection")))
            } else {
                receive(connection, all, once)
            }
        }
    }

    /// Resumes the continuation exactly once; only touched on the connection's queue.
    private final class Once: @unchecked Sendable {
        var continuation: CheckedContinuation<Data, Error>?
        private let connection: NWConnection
        init(_ connection: NWConnection) { self.connection = connection }
        func finish(_ result: Result<Data, Error>) {
            continuation?.resume(with: result)
            continuation = nil
            connection.stateUpdateHandler = nil
            connection.cancel()
        }
    }
}
