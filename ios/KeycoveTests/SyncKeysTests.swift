// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import XCTest
import KeycoveCore
@testable import Keycove

/// Legacy sync prefs migrate into the shared engine's state once.
final class SyncKeysTests: XCTestCase {
    private final class NoLook: LookHost, @unchecked Sendable {
        func current() -> SyncLook? { nil }
        func picture(name: String) -> Data? { nil }
        func savePicture(name: String, bytes: Data) -> Bool { false }
        func adopt(look: SyncLook, pictureReady: Bool) {}
        func markChanged(changedAt: Int64) {}
    }

    private func defaults() -> UserDefaults {
        let name = "keycove-tests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name)!
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        return defaults
    }

    func testAConnectedDeviceKeepsGoing() throws {
        let d = defaults()
        d.set("icloud", forKey: "sync_provider")
        d.set(#"{"file-1":"2026-01-01T00:00:00.000Z"}"#, forKey: "drive_seen")
        d.set(Data(repeating: 0xab, count: 32).base64EncodedString(), forKey: "drive_uploaded")
        d.set(1_797_564_116_599, forKey: "drive_last_sync")
        d.set("2026-01-02T00:00:00.000Z", forKey: "look_seen")
        d.set(#"{"accent":"rose","changed_at":5,"picture_sha256":null,"wallpaper":"plain"}"#, forKey: "look_remote")
        d.set(9, forKey: "look_remote_changed_at")
        d.set("", forKey: "drive_email")

        SyncKeys.migrate(d)

        XCTAssertEqual(d.string(forKey: "sync_with"), "icloud")
        XCTAssertNil(d.string(forKey: "sync_account"))
        for key in SyncKeys.legacyKeys { XCTAssertNil(d.object(forKey: key), key) }
        let state = try XCTUnwrap(d.data(forKey: "sync_state"))
        XCTAssertEqual(SyncEngine(state: state, look: NoLook()).lastSync(), 1_797_564_116_599)

        // Second run: nothing left to take.
        SyncKeys.migrate(d)
        XCTAssertEqual(d.data(forKey: "sync_state"), state)
    }

    func testGoogleFromBeforeTheChoice() {
        let d = defaults()
        d.set(true, forKey: "drive_connected")
        d.set("me@example.com", forKey: "drive_email")
        SyncKeys.migrate(d)
        XCTAssertEqual(d.string(forKey: "sync_with"), "google")
        XCTAssertEqual(d.string(forKey: "sync_account"), "me@example.com")
        XCTAssertNotNil(d.data(forKey: "sync_state"))
    }

    func testADisconnectedDeviceJustDropsTheOldKeys() {
        let d = defaults()
        d.set(false, forKey: "drive_connected")
        d.set("x", forKey: "look_seen")
        SyncKeys.migrate(d)
        XCTAssertNil(d.string(forKey: "sync_with"))
        XCTAssertNil(d.data(forKey: "sync_state"))
        XCTAssertNil(d.object(forKey: "look_seen"))
    }
}
