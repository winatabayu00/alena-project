import Foundation

public enum DaemonControl {
    public static func dataDirectory(demo: Bool) -> URL {
        if let home = ProcessInfo.processInfo.environment["ALENA_HOME"], !demo {
            return URL(fileURLWithPath: home, isDirectory: true)
        }
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return support.appendingPathComponent(demo ? "Alena-Demo" : "Alena", isDirectory: true)
    }

    /// `alenad` next to the app executable, or `ALENA_DAEMON_PATH` in development.
    public static var executable: URL? {
        let override = ProcessInfo.processInfo.environment["ALENA_DAEMON_PATH"].map { URL(fileURLWithPath: $0) }
        let bundled = Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("alenad")
        return [override, bundled].compactMap { $0 }.first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }

    /// Start the per-user daemon. A second instance exits by itself on the lock.
    public static func start(directory: URL) throws {
        guard let executable else { throw RPCError(code: "UNAVAILABLE", message: "alenad was not found") }
        let process = Process()
        process.executableURL = executable
        var environment = ProcessInfo.processInfo.environment
        environment["ALENA_HOME"] = directory.path
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
    }
}
