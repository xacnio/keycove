// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import XCTest
@testable import Keycove

@MainActor
final class RouterTests: XCTestCase {
    func testCompactStacksEverything() {
        let r = Router()
        r.open(.settings)
        r.push(.settingsPage("security"))
        XCTAssertEqual(r.path, [.settings, .settingsPage("security")])
        XCTAssertEqual(r.current, .settingsPage("security"))
        r.pop()
        XCTAssertEqual(r.current, .settings)
        r.popToRoot()
        XCTAssertNil(r.current)
    }

    func testRegularOpenReplacesTheDetailRoot() {
        let r = Router()
        r.setRegular(true)
        r.open(.detail("a"))
        r.push(.edit("a"))
        XCTAssertEqual(r.root, .detail("a"))
        XCTAssertEqual(r.path, [.edit("a")])
        XCTAssertEqual(r.current, .edit("a"))
        r.open(.detail("b"))
        XCTAssertEqual(r.root, .detail("b"))
        XCTAssertTrue(r.path.isEmpty)
    }

    func testRegularPopClearsTheRootLast() {
        let r = Router()
        r.setRegular(true)
        r.open(.trash)
        r.push(.detail("a"))
        r.pop()
        XCTAssertEqual(r.current, .trash)
        r.pop()
        XCTAssertNil(r.current)
        XCTAssertNil(r.root)
    }

    func testReplaceTop() {
        let r = Router()
        r.setRegular(true)
        r.open(.detail("a"))
        r.replaceTop(with: .detail("b"))
        XCTAssertEqual(r.root, .detail("b"))
        r.push(.edit("b"))
        r.replaceTop(with: .edit("c"))
        XCTAssertEqual(r.path, [.edit("c")])
    }

    func testSwitchingSizeClassKeepsTheScreens() {
        let r = Router()
        r.open(.settings)
        r.push(.settingsPage("sync"))
        r.setRegular(true)
        XCTAssertEqual(r.root, .settings)
        XCTAssertEqual(r.path, [.settingsPage("sync")])
        XCTAssertEqual(r.current, .settingsPage("sync"))
        r.setRegular(false)
        XCTAssertNil(r.root)
        XCTAssertEqual(r.path, [.settings, .settingsPage("sync")])
    }
}
