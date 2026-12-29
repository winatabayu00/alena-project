import Foundation

public struct RPCError: Error, LocalizedError, Sendable {
    public let code: String
    public let message: String
    public var errorDescription: String? { message }
    public init(code: String, message: String) {
        self.code = code
        self.message = message
    }
}

#if os(macOS)
/// One authenticated connection to the daemon's private socket. Calls are serialized
/// on a private queue so blocking I/O never touches the main thread.
public final class RPCConnection: @unchecked Sendable {
    private let queue = DispatchQueue(label: "app.alena.rpc")
    private var fd: Int32 = -1
    private var buffer = Data()
    private var nextID = 0
    public let directory: URL

    private let dedicated: Bool
    public init(directory: URL) { (self.directory, dedicated) = (directory, false) }
    private init(dedicated directory: URL) { (self.directory, dedicated) = (directory, true) }
    deinit { if fd >= 0 { Darwin.close(fd) } }

    private static let readVerbs: Set<String> = [
        "list", "get", "daily", "health", "discover", "preview", "status", "search", "links",
        "capabilities", "speak", "synthesize",
    ]

    public static func isMutation(_ method: String) -> Bool {
        !readVerbs.contains(method.split(separator: ".").last.map(String.init) ?? "")
    }

    /// These can take seconds, so each gets its own connection and nothing queues behind it.
    static func isSlow(_ method: String) -> Bool {
        ["backup.", "sync.", "data.", "brainstorm.", "voice.models.", "voice.synthesize", "voice.warm", "mcp."].contains { method.hasPrefix($0) } || ["git.status", "update.check", "assistant.check", "system.diagnostics", "chat.changes", "runtimes.open_project"].contains(method)
    }

    /// Mutations get a fresh idempotency key. A lost response is reported, never resent.
    public func call(_ method: String, _ params: [String: Any] = [:]) async throws -> Data {
        if !dedicated, Self.isSlow(method) {
            let own = RPCConnection(dedicated: directory)
            defer { own.close() }
            return try await own.call(method, params)
        }
        var params = params
        if Self.isMutation(method), params["idempotency_key"] == nil, !method.hasPrefix("session.") {
            params["idempotency_key"] = UUID().uuidString
        }
        let body = try JSONSerialization.data(withJSONObject: params)
        return try await withCheckedThrowingContinuation { continuation in
            queue.async {
                continuation.resume(with: Result { try self.roundTrip(method, body) })
            }
        }
    }

    public func close() {
        queue.async { self.drop() }
    }

    private func drop() {
        if fd >= 0 { Darwin.close(fd) }
        fd = -1
        buffer.removeAll()
    }

    private func connect() throws {
        let path = directory.appendingPathComponent("alenad.sock").path
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: address.sun_path) else {
            throw RPCError(code: "UNAVAILABLE", message: "Socket path is too long")
        }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
        let socket = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        var on: Int32 = 1
        setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        let result = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(socket, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard result == 0 else {
            Darwin.close(socket)
            throw RPCError(code: "UNAVAILABLE", message: "Alena daemon is not running")
        }
        fd = socket
        let token = try String(contentsOf: directory.appendingPathComponent("owner_ui.token"), encoding: .utf8)
        let hello = try JSONSerialization.data(withJSONObject: [
            "protocol_version": "1.0", "client_kind": "owner_ui",
            "token": token.trimmingCharacters(in: .whitespacesAndNewlines),
        ])
        _ = try exchange("session.hello", hello)
    }

    private func roundTrip(_ method: String, _ params: Data) throws -> Data {
        if fd < 0 { try connect() }
        return try exchange(method, params)
    }

    private func exchange(_ method: String, _ params: Data) throws -> Data {
        nextID += 1
        var frame = Data(#"{"jsonrpc":"2.0","id":"\#(nextID)","method":"\#(method)","params":"#.utf8)
        frame.append(params)
        frame.append(Data("}\n".utf8))
        do {
            try write(frame)
            let line = try readLine()
            guard let object = try JSONSerialization.jsonObject(with: line) as? [String: Any] else {
                throw RPCError(code: "UNKNOWN", message: "Unreadable response")
            }
            if let error = object["error"] as? [String: Any] {
                let data = error["data"] as? [String: Any]
                throw RPCError(code: data?["error_code"] as? String ?? "ERROR", message: error["message"] as? String ?? "Error")
            }
            return try JSONSerialization.data(withJSONObject: object["result"] ?? [:], options: [.fragmentsAllowed])
        } catch let error as RPCError where error.code != "IO" {
            throw error
        } catch {
            drop()
            throw RPCError(code: "UNKNOWN", message: "Connection lost. Refresh before trying again.")
        }
    }

    private func write(_ data: Data) throws {
        try data.withUnsafeBytes { raw in
            var sent = 0
            while sent < raw.count {
                let n = Darwin.write(fd, raw.baseAddress! + sent, raw.count - sent)
                if n <= 0 { throw RPCError(code: "IO", message: "write failed") }
                sent += n
            }
        }
    }

    public func readLine() throws -> Data {
        while true {
            if let end = buffer.firstIndex(of: 0x0A) {
                let line = buffer.subdata(in: buffer.startIndex..<end)
                buffer.removeSubrange(buffer.startIndex...end)
                return line
            }
            guard buffer.count < 9 * 1024 * 1024 else { throw RPCError(code: "IO", message: "response too large") }
            var chunk = [UInt8](repeating: 0, count: 65536)
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n <= 0 { throw RPCError(code: "IO", message: "connection closed") }
            buffer.append(chunk, count: n)
        }
    }

    /// Subscribe and invoke `changed` for every event until the connection ends.
    public func watch(after: Int, changed: @escaping @Sendable () -> Void) async throws {
        _ = try await call("events.subscribe", ["after_seq": after, "idempotency_key": UUID().uuidString])
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
            queue.async {
                do {
                    while true {
                        let line = try self.readLine()
                        if let object = try JSONSerialization.jsonObject(with: line) as? [String: Any],
                           object["method"] as? String == "event" {
                            changed()
                        }
                    }
                } catch {
                    self.drop()
                    done.resume(throwing: error)
                }
            }
        }
    }
}

#endif

public func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return try decoder.decode(T.self, from: data)
}
