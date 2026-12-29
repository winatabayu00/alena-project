#if os(macOS)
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

    /// One app per data folder, whichever copy of the bundle it is. The lock lives as long as the process.
    public static func claimInstance(in directory: URL) -> Bool {
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let fd = open(directory.appendingPathComponent("ui.lock").path, O_CREAT | O_RDWR | O_CLOEXEC, 0o600)
        if fd < 0 { return true }  // the daemon reports an unusable folder itself
        if flock(fd, LOCK_EX | LOCK_NB) == 0 { return true }
        close(fd)
        return false
    }

    /// The given search path, with the usual folders for installed tools after it.
    static func toolPath(_ path: String?) -> String {
        var folders = (path ?? "/usr/bin:/bin:/usr/sbin:/sbin").split(separator: ":").map(String.init)
        for extra in ["/opt/homebrew/bin", "/usr/local/bin", NSHomeDirectory() + "/.local/bin"] where !folders.contains(extra) {
            folders.append(extra)
        }
        return folders.joined(separator: ":")
    }

    /// Start the per-user daemon. A second instance exits by itself on the lock.
    public static func start(directory: URL) throws {
        guard let executable else { throw RPCError(code: "UNAVAILABLE", message: "alenad was not found") }
        let process = Process()
        process.executableURL = executable
        var environment = ProcessInfo.processInfo.environment
        environment["ALENA_HOME"] = directory.path
        // Opened from Finder, the app has only the system folders: `gh` and `tmux` live in these.
        environment["PATH"] = toolPath(environment["PATH"])
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
    }
}
#endif
