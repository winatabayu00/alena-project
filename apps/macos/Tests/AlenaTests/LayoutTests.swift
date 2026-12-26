import XCTest

@testable import Alena
@testable import AlenaKit

/// One widget: on screen, below the status pill, wide enough for the six menus.
final class LayoutTests: XCTestCase {
    func testTheWidgetFitsTheScreen() {
        for area in [NSRect(x: 0, y: 0, width: 1440, height: 875), NSRect(x: -1280, y: 30, width: 1280, height: 690)] {
            for pill in [true, false] {
                let frame = defaultFrame(in: area, pill: pill)
                XCTAssertTrue(area.contains(frame), "\(frame) in \(area)")
                XCTAssertLessThanOrEqual(frame.maxY, area.maxY - (pill ? 48 : 0))
                XCTAssertGreaterThanOrEqual(frame.width, WidgetKind.assistant.minSize.width)
                XCTAssertGreaterThanOrEqual(frame.height, WidgetKind.assistant.minSize.height)
            }
        }
    }
}

final class TerminalTests: XCTestCase {
    func testTheAttachScriptNamesTheSessionAndRefusesShellText() {
        XCTAssertEqual(herdrAttachScript(session: "default"), "#!/bin/zsh -l\nexec herdr\n")
        XCTAssertEqual(herdrAttachScript(session: "alena-smoke"), "#!/bin/zsh -l\nexec herdr --session alena-smoke\n")
        XCTAssertNil(herdrAttachScript(session: "x; rm -rf ~"))
        XCTAssertNil(herdrAttachScript(session: ""))
    }
}

final class InstanceTests: XCTestCase {
    func testOnlyOneAppPerDataFolder() {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        XCTAssertTrue(DaemonControl.claimInstance(in: folder))
        XCTAssertFalse(DaemonControl.claimInstance(in: folder))
    }
}
