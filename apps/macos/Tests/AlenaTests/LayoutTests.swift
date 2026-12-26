import XCTest

@testable import Alena

/// Blueprint 1.1: the six-menu bar and the status pill keep their room above the widgets.
final class LayoutTests: XCTestCase {
    func testTheNavigationBarSitsAboveEveryWidget() {
        // Wide, narrow (two rows of menus) and short screens.
        for area in [NSRect(x: 0, y: 0, width: 1440, height: 875), NSRect(x: 0, y: 0, width: 800, height: 900), NSRect(x: -1280, y: 30, width: 1280, height: 690)] {
            let bar = navigationFrame(in: area)
            XCTAssertTrue(area.contains(bar), "\(bar) in \(area)")
            for pill in [true, false] {
                for (kind, frame) in defaultLayout(in: area, pill: pill) {
                    XCTAssertLessThanOrEqual(frame.maxY, bar.minY - (pill ? 44 : 0), "\(kind) stays below the bar (pill \(pill)) in \(area)")
                    XCTAssertGreaterThanOrEqual(frame.minY, area.minY, "\(kind) stays on screen in \(area)")
                }
            }
        }
    }

    func testNarrowScreensWrapTheMenusOntoTwoRows() {
        XCTAssertEqual(navigationFrame(in: NSRect(x: 0, y: 0, width: 1440, height: 875)).height, 72)
        XCTAssertEqual(navigationFrame(in: NSRect(x: 0, y: 0, width: 800, height: 900)).height, 156)
    }
}
