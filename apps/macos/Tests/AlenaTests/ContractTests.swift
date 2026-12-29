import XCTest

@testable import Alena
@testable import AlenaKit

/// Decodes what a real `alenad` returns, so a renamed field fails here and not in the UI.
final class ContractTests: XCTestCase {
    private var home: URL!
    private var daemon: Process!
    private var rpc: RPCConnection!

    override func setUp() async throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../..").standardizedFileURL
        let binary = root.appendingPathComponent("target/debug/alenad")
        try XCTSkipUnless(FileManager.default.isExecutableFile(atPath: binary.path), "run `cargo build` first")
        // Short path: a Unix socket name is limited to about 100 bytes.
        home = URL(fileURLWithPath: "/tmp/al-swift-\(UUID().uuidString.prefix(8))", isDirectory: true)
        daemon = Process()
        daemon.executableURL = binary
        // The MCP hub must not read the owner's Claude or Codex configuration from a test.
        daemon.environment = ["ALENA_HOME": home.path, "HOME": NSHomeDirectory(), "CLAUDE_CONFIG_DIR": home.path, "CODEX_HOME": home.path]
        daemon.standardError = FileHandle.nullDevice
        try daemon.run()
        for _ in 0..<100 where !FileManager.default.fileExists(atPath: home.appendingPathComponent("alenad.sock").path) {
            try await Task.sleep(for: .milliseconds(50))
        }
        rpc = RPCConnection(directory: home)
    }

    override func tearDown() async throws {
        rpc?.close()
        daemon?.terminate()
        // `waitUntilExit` can hang on an async thread: its run loop is never woken.
        while daemon?.isRunning == true { try await Task.sleep(for: .milliseconds(20)) }
        if let home { try? FileManager.default.removeItem(at: home) }
    }

    private func get<T: Decodable>(_ type: T.Type, _ method: String, _ params: [String: Any] = [:]) async throws -> T {
        try decode(T.self, from: try await rpc.call(method, params))
    }

    private struct Ack: Decodable { let id: String }

    /// A slow request (key derivation here) must not hold back the rest of the app.
    func testASlowCallDoesNotDelayAQuickOne() async throws {
        _ = try await rpc.call("snapshot.get")
        let order = Order()
        let sealed = home.appendingPathComponent("slow.enc").path
        let client = rpc!
        async let slow: Void = {
            _ = try await client.call("backup.export_encrypted", ["path": sealed, "passphrase": "correct horse battery"])
            await order.add("slow")
        }()
        try await Task.sleep(for: .milliseconds(20))
        _ = try await client.call("snapshot.get")
        await order.add("quick")
        try await slow
        let finished = await order.items
        XCTAssertEqual(finished, ["quick", "slow"])
    }

    /// The command the Settings screen prints must really start an MCP server with those rights.
    func testThePrintedMcpCommandListsTools() async throws {
        let workspace = try await get(Ack.self, "workspaces.create", ["name": "Mcp", "mode": "project", "timezone": "Asia/Jakarta"]).id
        let grant = try await rpc.call("grants.create", ["kind": "external_pm", "label": "t", "workspace_ids": [workspace]])
        let command = try XCTUnwrap((JSONSerialization.jsonObject(with: grant) as? [String: Any])?["mcp_command"] as? String)
        // Everything after `--` is what Claude Code would execute.
        let server = try XCTUnwrap(command.components(separatedBy: " -- ").last)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = ["-c", "exec \(server)"]
        process.environment = ["ALENA_HOME": home.path, "HOME": NSHomeDirectory()]
        let input = Pipe(), output = Pipe()
        (process.standardInput, process.standardOutput) = (input, output)
        try process.run()
        input.fileHandleForWriting.write(Data((#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"# + "\n").utf8))
        input.fileHandleForWriting.closeFile()
        let reply = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        process.waitUntilExit()
        XCTAssertTrue(reply.contains("tasks_create"), reply)
        XCTAssertFalse(reply.contains("runs_report"), "a PM token is not an agent's run token")
    }

    func testEveryScreenDecodesRealResponses() async throws {
        let workspace = try await get(Ack.self, "workspaces.create", ["name": "Swift", "mode": "project", "timezone": "Asia/Jakarta"]).id
        let task = try await get(Ack.self, "tasks.create", ["workspace_id": workspace, "title": "Decode me", "plan_date": "2026-01-01"]).id
        _ = try await rpc.call("subtasks.create", ["task_id": task, "title": "step"])
        _ = try await rpc.call("notes.save", ["workspace_id": workspace, "title": "n", "body": "b"])
        _ = try await rpc.call("templates.save", ["name": "t", "title": "T", "subtasks": ["a"]])
        _ = try await rpc.call("memory.save", ["content": "fact"])
        _ = try await rpc.call("focus.start", [:])
        _ = try await rpc.call("schedule.save", ["workspace_id": workspace, "title": "b", "start_at": "2026-01-01T01:00:00Z", "end_at": "2026-01-01T02:00:00Z", "timezone": "Asia/Jakarta"])
        _ = try await rpc.call("widgets.upsert", ["widget_type": "today", "visible": true, "locked": false, "mode": "desktop", "frame": ["x": 1, "y": 2, "w": 300, "h": 200], "config": [:] as [String: Any]])
        _ = try await rpc.call("automation.save", ["name": "r", "workspace_id": workspace, "trigger_event": "task.created", "action": ["type": "create_note", "title": "x", "body": ""], "enabled": false])

        _ = try await rpc.call("tools_data.save", ["kind": "link", "data": ["title": "Docs", "target": "https://example.com"]])
        let links = try await get(Page<ToolItem>.self, "tools_data.list", ["kind": "link"])
        XCTAssertEqual(links.items.first?.data.target, "https://example.com")

        _ = try await rpc.call("tools_data.save", ["kind": "kpi", "data": ["name": "Sales", "goal": 10, "actual": 2.5, "unit": "pcs"]])
        let targets = try await get(Page<ToolItem>.self, "tools_data.list", ["kind": "kpi"])
        XCTAssertEqual(targets.items.first?.data.actual, 2.5)
        _ = try await rpc.call("tools_data.save", ["kind": "palette", "data": ["name": "P", "colors": ["#A0B1C2"]]])
        let palettes = try await get(Page<ToolItem>.self, "tools_data.list", ["kind": "palette"])
        XCTAssertEqual(palettes.items.first?.data.colors, ["#A0B1C2"])
        _ = try await rpc.call("settings.update", ["key": "moodboard", "value": ["all": "/tmp"]])

        _ = try await get(McpList.self, "mcp.list")

        let phone = try await get(PhoneStatus.self, "phone.status")
        XCTAssertFalse(phone.enabled, "phone access is off until the owner turns it on")

        let spaces = try await get(Page<Workspace>.self, "workspaces.list")
        XCTAssertEqual(spaces.items.count, 2)
        let today = try await get(TaskList.self, "tasks.list", ["view": "today"])
        XCTAssertEqual(today.items.first?.title, "Decode me")
        _ = try await get(TaskDetail.self, "tasks.get", ["task_id": task])
        _ = try await get(Page<Run>.self, "runs.list")
        _ = try await get(Page<Agent>.self, "agents.list")
        _ = try await get(Page<Runtime>.self, "runtimes.list")
        _ = try await get(Page<Endpoint>.self, "runtimes.discover")
        _ = try await get(Page<RuntimeLink>.self, "workspaces.links", ["workspace_id": workspace])
        _ = try await get(Page<ApprovalSummary>.self, "approvals.list")
        _ = try await get(Page<Conversation>.self, "conversations.list")
        _ = try await get(Page<Proposal>.self, "runs.proposals.list")
        _ = try await get(Page<Note>.self, "notes.list")
        _ = try await get(Page<TaskTemplate>.self, "templates.list")
        _ = try await get(Page<TimeBlock>.self, "schedule.list")
        struct Focus: Decodable { let session: FocusSession? }
        let focus = try await get(Focus.self, "focus.get")
        XCTAssertEqual(focus.session?.state, "running")
        _ = try await get(Page<MemoryFact>.self, "memory.list")
        _ = try await get(Page<WidgetInstance>.self, "widgets.list")
        _ = try await get(Page<Attachment>.self, "attachments.list")
        _ = try await get(Page<AutomationRule>.self, "automation.list")
    }

    func testEventsReachTheSubscriber() async throws {
        _ = try await rpc.call("snapshot.get")
        let events = RPCConnection(directory: home)
        let seen = expectation(description: "event")
        seen.assertForOverFulfill = false
        let watcher = Task { try await events.watch(after: 0) { seen.fulfill() } }
        try await Task.sleep(for: .milliseconds(200))
        _ = try await rpc.call("workspaces.create", ["name": "Live", "mode": "project"])
        await fulfillment(of: [seen], timeout: 5)
        watcher.cancel()
    }

    func testLostConnectionIsReportedNotResent() async throws {
        _ = try await rpc.call("snapshot.get")
        daemon.terminate()
        daemon.waitUntilExit()
        do {
            _ = try await rpc.call("workspaces.create", ["name": "Lost", "mode": "project"])
            XCTFail("the daemon is gone")
        } catch let error as RPCError {
            XCTAssertTrue(["UNKNOWN", "UNAVAILABLE"].contains(error.code), error.code)
        }
    }

    func testSignedMessageMatchesTheDaemonFormat() {
        XCTAssertEqual(
            OwnerKey.message(id: "i", fingerprint: "f", version: 2, decision: "approve", option: "o", confirmation: "c"),
            "alena-approve-v1\ni\nf\n2\napprove\no\nc")
    }

    func testQuietHoursMaySpanMidnight() {
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd HH:mm"
        func clock(_ hhmm: String) -> Date { formatter.date(from: "2026-01-01 \(hhmm)")! }
        let night = ["start": "22:00", "end": "07:00"]
        XCTAssertTrue(isQuiet(night, now: clock("23:30")))
        XCTAssertTrue(isQuiet(night, now: clock("06:59")))
        XCTAssertFalse(isQuiet(night, now: clock("12:00")))
        XCTAssertFalse(isQuiet(nil, now: clock("23:30")))
        // Typed by hand in an older version: without the leading zero, or not a time at all.
        XCTAssertTrue(isQuiet(["start": "22:00", "end": "7:00"], now: clock("06:59")))
        XCTAssertFalse(isQuiet(["start": "22:00", "end": "7:00"], now: clock("12:00")))
        XCTAssertFalse(isQuiet(["start": "", "end": "99:99"], now: clock("12:00")))
    }

    func testAMonthStartsOnMondayAndFillsWholeWeeks() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Asia/Jakarta")!
        calendar.firstWeekday = 2
        // March 2026 starts on a Sunday.
        let grid = monthGrid(calendar.date(from: DateComponents(year: 2026, month: 3, day: 15))!, calendar: calendar)
        XCTAssertEqual(grid.count, 42)
        XCTAssertEqual(grid.prefix { $0 == nil }.count, 6)
        XCTAssertEqual(grid.compactMap { $0 }.count, 31)
    }

    func testOnlyATailscaleAddressCanBePairedWith() throws {
        let offer = PairingOffer(host: "100.101.2.3", port: 47821, code: "c0de")
        XCTAssertEqual(PairingOffer.read(String(decoding: try JSONEncoder().encode(offer), as: UTF8.self)), offer)
        for bad in ["192.168.1.2", "100.128.0.1", "example.com", "100.64.1"] {
            let text = String(decoding: try JSONEncoder().encode(PairingOffer(host: bad, port: 47821, code: "c")), as: UTF8.self)
            XCTAssertNil(PairingOffer.read(text), bad)
        }
        // The same text the daemon checks the signature against.
        XCTAssertEqual(PhoneClient.message(device: "d", ts: 7, nonce: "n", method: "m", params: "{}"), "alena-phone-v1\nd\n7\nn\nm\n{}")
        XCTAssertNotNil(qrImage("alena"))
    }

    func testMcpInputIsSplitIntoParts() {
        XCTAssertEqual(mcpLines(" -y \n\n pkg name \n"), ["-y", "pkg name"])
        XCTAssertEqual(mcpEnv("A=1\nB=x=y\nbroken"), ["A": "1", "B": "x=y"])
    }

    func testEveryThemeKeepsTextReadable() {
        func channels(_ v: UInt32) -> [Double] { [v >> 16, v >> 8, v].map { Double($0 & 0xFF) / 255 } }
        func luminance(_ c: [Double]) -> Double {
            let l = c.map { $0 <= 0.04045 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
            return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
        }
        func ratio(_ a: [Double], _ b: [Double]) -> Double {
            let (x, y) = (luminance(a), luminance(b))
            return (max(x, y) + 0.05) / (min(x, y) + 0.05)
        }
        for name in ThemeName.allCases {
            let p = name.palette
            let pairs: [(UInt32, UInt32)] = [
                (p.text, p.panel), (p.text, p.elevated), (p.muted, p.panel), (p.muted, p.elevated), (p.mint, p.panel), (p.mint, p.elevated),
                (p.mintText, p.mint), (p.mint, p.successBackground), (p.idleText, p.idleBackground),
                (p.attentionText, p.attentionBackground), (p.errorText, p.errorBackground), (p.text, p.statusPill),
            ]
            for (n, pair) in pairs.enumerated() {
                XCTAssertGreaterThanOrEqual(ratio(channels(pair.0), channels(pair.1)), 4.5, "\(name) pair \(n)")
            }
            // Over the darkest and the brightest picture a wallpaper can be.
            for picture in [0.0, 1.0] {
                let under = channels(p.panel).map { $0 * Theme.wallpaperCover + picture * (1 - Theme.wallpaperCover) }
                for text in [p.text, p.muted] {
                    XCTAssertGreaterThanOrEqual(ratio(channels(text), under), 4.5, "\(name) over \(picture)")
                }
            }
        }
    }

    func testEveryProfileKeepsDecisionsInSight() {
        for profile in Profile.allCases {
            XCTAssertTrue(profile.routes.contains(.approve))
            XCTAssertFalse(profile.tools.isEmpty)
        }
    }

    func testToolInputsAreRead() throws {
        XCTAssertEqual(decimal(" 12,5 "), 12.5)
        XCTAssertNil(decimal("dua"))
        XCTAssertNil(paletteColor("merah"))
        XCTAssertEqual(hexText(try XCTUnwrap(paletteColor("#A0B1C2"))), "#A0B1C2")
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        for name in ["b.PNG", "a.jpg", "notes.txt", ".hidden.png"] {
            FileManager.default.createFile(atPath: folder.appendingPathComponent(name).path, contents: Data())
        }
        XCTAssertEqual(imageFiles(in: folder.path).map(\.lastPathComponent), ["a.jpg", "b.PNG"])
    }

    func testOnlyAPlanBlockBecomesAPlan() {
        XCTAssertEqual(planBlock("Siap.\n```plan\n1. ubah login\n```"), "1. ubah login")
        XCTAssertEqual(planBlock("```plan\nlama\n```\n```plan\nbaru\n```"), "baru")
        XCTAssertNil(planBlock("```swift\nlet a = 1\n```"))
        XCTAssertNil(planBlock("```plan\nbelum ditutup"))
    }

    func testVoiceReadsProseAndSkipsCodeAndTables() {
        let reply = "## Status\n\n**Sudah** selesai.\n\n```sh\nrm -rf x\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- lanjut"
        XCTAssertEqual(speakable(reply), "Status. Sudah selesai.. lanjut")
    }

    @MainActor
    func testNoticesNameWhatWaitsWithoutItsContent() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let run = try decoder.decode(Run.self, from: Data(#"{"id":"r","task_id":"t","state":"reported","version":1,"task_title":"SECRET","task_status":"awaiting_review","latest_report_id":"p1","created_at":"2026-12-27T00:00:00Z"}"#.utf8))
        let notices = attentionNotices(approvals: [], runs: [run], agents: [], chats: [WaitingChat(id: "c", workspaceId: "w", updatedAt: "t")])
        XCTAssertEqual(notices.map(\.id), ["review-p1", "chat-c-t"])
        XCTAssertEqual(notices.map(\.screen), [.review, .chat])
        XCTAssertEqual(notices.last?.project, "w")
        XCTAssertFalse(notices.first?.body.contains("SECRET") ?? true)
    }

    func testToolsAreFoundWhenOpenedFromFinder() {
        let home = NSHomeDirectory() + "/.local/bin"
        XCTAssertEqual(DaemonControl.toolPath("/usr/bin:/bin"), "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin:\(home)")
        XCTAssertEqual(DaemonControl.toolPath("/opt/homebrew/bin:/usr/bin"), "/opt/homebrew/bin:/usr/bin:/usr/local/bin:\(home)")
    }

    func testBackupsShowWhenAndHowTheyWereMade() {
        let made = backupLabel("/x/alena-auto-20261228T011826435.db")
        XCTAssertEqual(made?.date, ISO8601DateFormatter().date(from: "2026-12-28T01:18:26Z"))
        XCTAssertNil(backupLabel("/x/other.db"))
    }

    func testChatMarkdownBecomesBlocksAndLinksShowTheirAddress() {
        let source = "## Title\n- one\n  2. two\nplain **bold**\n\n```sh\n- not a list\n```\n| a | b |\n```\nunclosed"
        XCTAssertEqual(markdownBlocks(source), [
            .heading("Title"), .item(marker: "•", depth: 0, text: "one"), .item(marker: "2.", depth: 1, text: "two"),
            .text("plain **bold**"), .code("- not a list"), .table(header: false, rows: [["a", "b"]]), .code("unclosed"),
        ])
        let link = markdownInline("[safe](https://evil.example)")
        XCTAssertEqual(String(link.characters), "safe (https://evil.example)")
        XCTAssertTrue(link.runs.allSatisfy { $0.link == nil })
        XCTAssertEqual(markdownBlocks("| h | i |\n|---|:-:|\n| a \\| b |"), [.table(header: true, rows: [["h", "i"], ["a | b", ""]])])
        let entry = { (id: Int, kind: String, body: String) in ChatEntry(id: id, kind: kind, body: body) }
        XCTAssertEqual(chatGroups([entry(1, "tool", "a"), entry(2, "note", "allowed:Bash"), entry(3, "tool", "b"),
                                   entry(4, "note", "denied:Bash"), entry(5, "tool", "c")]).map(\.entries.count), [3, 1, 1])
    }
}

private actor Order {
    var items: [String] = []
    func add(_ item: String) { items.append(item) }
}
