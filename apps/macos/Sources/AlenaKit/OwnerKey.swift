import CryptoKit
import Foundation
import LocalAuthentication

/// The owner key lives in the Secure Enclave and every signature needs Touch ID or the
/// login password, so neither an agent nor another process can approve on its own.
public struct OwnerKey {
    private let file: URL
    public init(directory: URL) { file = directory.appendingPathComponent("owner_key.se") }

    public var exists: Bool { FileManager.default.fileExists(atPath: file.path) }
    public static var isSupported: Bool { SecureEnclave.isAvailable }

    /// Public half of the existing key. Reading it does not prompt.
    public func publicKey() throws -> String {
        try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: Data(contentsOf: file)).publicKey.x963Representation.hex
    }

    /// Returns the public key to enroll.
    public func create() throws -> String {
        var error: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage, .userPresence], &error)
        else { throw RPCError(code: "KEY", message: "Cannot protect the key on this Mac") }
        let key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: access)
        try key.dataRepresentation.write(to: file, options: [.atomic])
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        return key.publicKey.x963Representation.hex
    }

    public func sign(_ message: String, reason: String) throws -> String {
        let context = LAContext()
        context.localizedReason = reason
        let key = try SecureEnclave.P256.Signing.PrivateKey(
            dataRepresentation: Data(contentsOf: file), authenticationContext: context)
        return try key.signature(for: Data(message.utf8)).derRepresentation.hex
    }

    public static func message(id: String, fingerprint: String, version: Int, decision: String, option: String, confirmation: String) -> String {
        "alena-approve-v1\n\(id)\n\(fingerprint)\n\(version)\n\(decision)\n\(option)\n\(confirmation)"
    }
}

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}
