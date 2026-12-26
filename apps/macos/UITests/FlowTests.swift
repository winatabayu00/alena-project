import XCTest

/// Drives the real app against a throwaway daemon: onboarding, add, check, relaunch (QA01–QA02, QA35).
final class FlowTests: XCTestCase {
    private var home = ""

    private func app() throws -> XCUIApplication {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../..").standardizedFileURL
        let daemon = root.appendingPathComponent("target/debug/alenad").path
        try XCTSkipUnless(FileManager.default.isExecutableFile(atPath: daemon), "run `cargo build` first")
        let app = XCUIApplication()
        app.launchEnvironment = ["ALENA_HOME": home, "ALENA_DAEMON_PATH": daemon]
        app.launchArguments = ["-locale", "en", "-ApplePersistenceIgnoreState", "YES"]
        return app
    }

    override func setUp() {
        continueAfterFailure = false
        home = "/tmp/al-ui-\(UUID().uuidString.prefix(8))"
    }

    func testAddAndCheckATaskThatSurvivesRelaunch() throws {
        let app = try app()
        app.launch()
        let start = app.buttons["Start"]
        XCTAssertTrue(start.waitForExistence(timeout: 20), "onboarding")
        start.click()

        // Desktop widgets repeat these controls, so look only in the management window.
        let main = app.windows.matching(NSPredicate(format: "identifier BEGINSWITH 'main'")).firstMatch
        let field = main.textFields["Add a task…"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.click()
        field.typeText("Write UI test\n")
        let complete = main.buttons["Complete Write UI test"].firstMatch
        XCTAssertTrue(complete.waitForExistence(timeout: 10), "shown after the daemon confirmed")
        complete.click()
        XCTAssertTrue(main.buttons["Reopen Write UI test"].firstMatch.waitForExistence(timeout: 10))

        app.terminate()
        app.launch()
        XCTAssertTrue(main.buttons["Reopen Write UI test"].firstMatch.waitForExistence(timeout: 20), "persisted")
        XCTAssertFalse(app.buttons["Start"].exists, "onboarding does not repeat")
        app.terminate()
    }
}
