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

    private func mainWindow(_ app: XCUIApplication) -> XCUIElement {
        app.windows.matching(NSPredicate(format: "identifier BEGINSWITH 'main'")).firstMatch
    }

    private func onboard(_ app: XCUIApplication) {
        app.launch()
        let start = app.buttons["Start"]
        XCTAssertTrue(start.waitForExistence(timeout: 20), "onboarding")
        start.click()
    }

    func testTheWidgetCheckboxCompletesATask() throws {
        let app = try app()
        app.launchEnvironment["ALENA_FLOAT_WIDGETS"] = "1"
        onboard(app)
        // The floating test widget covers the main window, so everything happens inside it.
        let widget = app.descendants(matching: .any).matching(identifier: "widget-assistant").firstMatch
        XCTAssertTrue(widget.waitForExistence(timeout: 10))
        // The app remembers the last menu.
        let plan = app.buttons["nav-plan"]
        XCTAssertTrue(plan.waitForExistence(timeout: 10))
        plan.click()
        let field = widget.textFields["Add a task…"].firstMatch
        field.click()
        field.typeText("Tick in widget\n")
        let complete = widget.buttons["Complete Tick in widget"].firstMatch
        XCTAssertTrue(complete.waitForExistence(timeout: 10), "the widget shows the task")
        // XCUITest calls a List row under the hidden views "not hittable"; a real click there works.
        complete.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).click()
        XCTAssertTrue(widget.buttons["Reopen Tick in widget"].firstMatch.waitForExistence(timeout: 10))
        app.terminate()
    }

    func testSettingsScreensAddedAfterReview() throws {
        let app = try app()
        onboard(app)
        let main = mainWindow(app)
        main.staticTexts["Settings"].firstMatch.click()

        // Rename needs a workspace of its own.
        main.buttons["settings-workspaces"].click()
        let name = main.textFields["New workspace name"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.click()
        name.typeText("Before")
        main.buttons["Create"].click()
        let rename = main.textFields.matching(NSPredicate(format: "value == 'Before'")).firstMatch
        XCTAssertTrue(rename.waitForExistence(timeout: 10))
        rename.doubleClick()
        app.typeKey("a", modifierFlags: .command)
        app.typeText("After\n")
        XCTAssertTrue(main.outlines.staticTexts["After"].waitForExistence(timeout: 10), "sidebar shows the new name")

        main.buttons["settings-agents"].click()
        let token = main.buttons["Create a token for this workspace"]
        scroll(main, to: token)
        token.click()
        let command = main.staticTexts.matching(NSPredicate(format: "value BEGINSWITH 'claude mcp add alena'")).firstMatch
        XCTAssertTrue(command.waitForExistence(timeout: 10), "ready-to-copy command")
        main.buttons["Revoke"].firstMatch.click()
        XCTAssertTrue(main.buttons["Revoke"].firstMatch.waitForNonExistence(timeout: 10))

        let rule = main.textFields["Rule name"]
        scroll(main, to: rule)
        rule.click()
        rule.typeText("Follow up")
        let title = main.textFields["Title"]
        scroll(main, to: title)
        title.click()
        title.typeText("Check it")
        let save = main.buttons["Save rule (off)"]
        scroll(main, to: save)
        save.click()
        let enabled = main.descendants(matching: .any).matching(identifier: "rule-enabled").firstMatch
        if !enabled.waitForExistence(timeout: 10) { print("TREE\n" + main.debugDescription) }
        XCTAssertTrue(enabled.exists)
        scroll(main, to: enabled)
        enabled.click()
        expectation(for: NSPredicate(format: "value == 1"), evaluatedWith: enabled)
        waitForExpectations(timeout: 10)
        app.terminate()
    }

    func testTheSixMenusSwitchViewsAndKeepTheDraft() throws {
        let app = try app()
        app.launchEnvironment["ALENA_FLOAT_WIDGETS"] = "1"
        onboard(app)
        // The floating test widget covers the main window, so everything happens inside it.
        let widget = app.descendants(matching: .any).matching(identifier: "widget-assistant").firstMatch
        XCTAssertTrue(widget.waitForExistence(timeout: 10))
        // The app remembers the last menu.
        let plan = app.buttons["nav-plan"]
        XCTAssertTrue(plan.waitForExistence(timeout: 10))
        plan.click()
        let agent = widget.checkBoxes["Agent"].firstMatch
        agent.click()
        XCTAssertEqual(agent.value as? Int, 1, "the task goes to an agent")
        let field = widget.textFields["Add a task…"].firstMatch
        field.click()
        field.typeText("Hand me over\n")
        XCTAssertTrue(widget.buttons["Complete Hand me over"].waitForExistence(timeout: 10))

        for route in ["plan", "delegate", "monitor", "approve", "review", "report"] {
            XCTAssertTrue(app.buttons["nav-\(route)"].waitForExistence(timeout: 10), "\(route) is always there")
        }
        // The app remembers the last menu, so start from a known one.
        app.buttons["nav-plan"].click()
        XCTAssertTrue(app.buttons["nav-plan"].isSelected)
        XCTAssertTrue(app.descendants(matching: .any).matching(identifier: "project-menu").firstMatch.exists, "a project can be added from the widget")
        XCTAssertTrue(app.buttons["chat-connect"].firstMatch.exists, "with no agent, the widget offers to connect")
        app.buttons["nav-review"].click()
        XCTAssertTrue(app.staticTexts["No report is waiting for review."].waitForExistence(timeout: 10))
        app.buttons["nav-delegate"].click()
        XCTAssertTrue(app.buttons["nav-delegate"].isSelected)
        let candidate = app.buttons["delegate-candidate"].firstMatch
        XCTAssertTrue(candidate.waitForExistence(timeout: 10))
        candidate.click()
        let prompt = app.textFields.matching(NSPredicate(format: "value CONTAINS 'Hand me over'")).firstMatch
        XCTAssertTrue(prompt.waitForExistence(timeout: 10))
        prompt.click()
        app.typeKey(.rightArrow, modifierFlags: .command)
        app.typeText(" carefully")
        app.buttons["nav-monitor"].click()
        XCTAssertTrue(app.staticTexts["No agent is working right now."].waitForExistence(timeout: 10))
        app.buttons["nav-delegate"].click()
        XCTAssertTrue(app.textFields.matching(NSPredicate(format: "value CONTAINS 'carefully'")).firstMatch.waitForExistence(timeout: 10), "the draft survives")
        app.terminate()
    }

    func testBrainstormMakesOnlyTheTickedTasks() throws {
        let app = try app()
        let tests = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        app.launchEnvironment["ALENA_FLOAT_WIDGETS"] = "1"
        app.launchEnvironment["ALENA_CLAUDE_PATH"] = tests.appendingPathComponent("fake-claude.sh").path
        // No Herdr to find under this HOME, so adding a project starts no real agent.
        app.launchEnvironment["HOME"] = home
        onboard(app)
        let widget = app.descendants(matching: .any).matching(identifier: "widget-assistant").firstMatch
        XCTAssertTrue(widget.waitForExistence(timeout: 10))
        app.descendants(matching: .any).matching(identifier: "project-menu").firstMatch.click()
        app.menuItems["Add project…"].click()
        let choose = app.buttons["Add project"].firstMatch
        XCTAssertTrue(choose.waitForExistence(timeout: 10))
        app.typeKey("g", modifierFlags: [.command, .shift])
        sleep(1)
        app.typeText(tests.path + "\n")
        sleep(1)
        choose.click()

        let open = app.buttons["brainstorm-open"]
        XCTAssertTrue(open.waitForExistence(timeout: 10), "offered once a project is picked")
        open.click()
        let message = app.textFields["brainstorm-message"]
        XCTAssertTrue(message.waitForExistence(timeout: 10))
        app.buttons["brainstorm-allow"].click()
        XCTAssertTrue(app.buttons["brainstorm-allow"].waitForNonExistence(timeout: 10))
        message.click()
        message.typeText("An idea\n")
        XCTAssertTrue(app.staticTexts["Who will use it?"].waitForExistence(timeout: 20), "the reply")
        app.buttons["brainstorm-make"].click()
        let unwanted = app.checkBoxes["Tell the sales team"]
        XCTAssertTrue(unwanted.waitForExistence(timeout: 20), "proposals to review")
        XCTAssertTrue(app.staticTexts["Stores partners."].exists, "what will be saved is shown")
        // Like the widget's task checkbox, XCUITest calls it "not hittable" over the hidden views.
        unwanted.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).click()
        XCTAssertEqual(unwanted.value as? Int, 0, "a real click unticks it")
        app.buttons["Create 1 task"].click()
        XCTAssertTrue(app.staticTexts["1 task created."].waitForExistence(timeout: 10))
        app.buttons["nav-plan"].click()
        XCTAssertTrue(message.waitForNonExistence(timeout: 10), "a menu click leaves the brainstorm screen")
        XCTAssertTrue(widget.buttons["Complete Add the table"].waitForExistence(timeout: 10))
        XCTAssertFalse(widget.buttons["Complete Tell the sales team"].exists)
        app.terminate()
    }

    func testTalkInTheWidgetHeaderOpensTheAssistantListening() throws {
        let app = try app()
        onboard(app)
        let main = mainWindow(app)
        main.staticTexts["Settings"].firstMatch.click()
        main.buttons["settings-assistant"].click()
        // The picker has no label of its own; its value names it.
        let mode = main.popUpButtons.matching(NSPredicate(format: "value == 'Off'")).firstMatch
        XCTAssertTrue(mode.waitForExistence(timeout: 10))
        scroll(main, to: mode)
        mode.click()
        app.menuItems["Internal (Claude API or ChatGPT)"].click()
        sleep(2)
        app.terminate()

        app.launchEnvironment["ALENA_FLOAT_WIDGETS"] = "1"
        app.launch()
        let talk = app.buttons["voice-open"]
        XCTAssertTrue(talk.waitForExistence(timeout: 20), "offered with the internal assistant")
        talk.click()
        XCTAssertTrue(app.textFields["Ask Alena…"].waitForExistence(timeout: 10), "the assistant opened")
        // The microphone starts by itself, so the plain Talk button is gone from the sheet.
        let started = app.buttons["Stop talking"].waitForExistence(timeout: 10)
            || app.staticTexts["Preparing the microphone…"].exists
            || app.buttons["Download Indonesian dictation from Apple"].exists
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "talk"
        shot.lifetime = .keepAlways
        add(shot)
        XCTAssertTrue(started, "listening, preparing or asking for the dictation model")
        app.terminate()
    }

    func testChatAsksBeforeATool() throws {
        let app = try app()
        let tests = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        app.launchEnvironment["ALENA_FLOAT_WIDGETS"] = "1"
        app.launchEnvironment["ALENA_CLAUDE_PATH"] = tests.appendingPathComponent("fake-claude.sh").path
        app.launchEnvironment["HOME"] = home
        onboard(app)
        app.descendants(matching: .any).matching(identifier: "project-menu").firstMatch.click()
        app.menuItems["Add project…"].click()
        let choose = app.buttons["Add project"].firstMatch
        XCTAssertTrue(choose.waitForExistence(timeout: 10))
        app.typeKey("g", modifierFlags: [.command, .shift])
        sleep(1)
        app.typeText(tests.path + "\n")
        sleep(1)
        choose.click()

        let open = app.buttons["chat-open"]
        XCTAssertTrue(open.waitForExistence(timeout: 10), "offered once a project is picked")
        open.click()
        let trust = app.buttons["chat-trust"]
        XCTAssertTrue(trust.waitForExistence(timeout: 10), "nothing runs before the folder is trusted")
        trust.click()
        let new = app.buttons["chat-new"]
        XCTAssertTrue(new.waitForExistence(timeout: 10))
        new.click()
        let message = app.textFields["chat-message"]
        XCTAssertTrue(message.waitForExistence(timeout: 10))
        message.click()
        message.typeText("Make a file\n")
        let allow = app.buttons["chat-allow"]
        XCTAssertTrue(allow.waitForExistence(timeout: 20), "the permission card")
        XCTAssertTrue(app.staticTexts["touch hello.txt"].exists, "the exact command is shown")
        app.buttons["chat-deny"].click()
        XCTAssertTrue(app.staticTexts["Denied."].waitForExistence(timeout: 20), "Claude got the answer")
        XCTAssertTrue(app.staticTexts["Denied: Bash"].exists)
        app.terminate()
    }

    private func scroll(_ window: XCUIElement, to element: XCUIElement) {
        let form = window.scrollViews.element(boundBy: window.scrollViews.count - 1)
        // Well inside the visible part: a field at the very edge does not take focus.
        for _ in 0..<40 where !element.isHittable || element.frame.maxY > form.frame.maxY - 80 {
            let before = element.frame.maxY
            form.scroll(byDeltaX: 0, deltaY: -120)
            if element.isHittable && element.frame.maxY == before { break }
        }
        XCTAssertTrue(element.isHittable, "\(element) is reachable")
    }
}
