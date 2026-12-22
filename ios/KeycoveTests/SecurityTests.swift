// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import CryptoKit
import XCTest
@testable import Keycove

final class SecurityTests: XCTestCase {
    private let second: UInt64 = 1_000_000_000

    func testTheGraceEndsWhateverTheDateSays() {
        let start = Date()
        let grace = Keys.Grace(boot: "a", from: 100 * second, date: start, seconds: 60, key: Data([1]))
        XCTAssertTrue(grace.valid(boot: "a", now: 130 * second, date: start.addingTimeInterval(30)))
        XCTAssertFalse(grace.valid(boot: "a", now: 161 * second, date: start.addingTimeInterval(61)))
        // The date set back: the phone has still been on for longer.
        XCTAssertFalse(grace.valid(boot: "a", now: 500 * second, date: start.addingTimeInterval(30)))
        // Restarted, with or without a boot id.
        XCTAssertFalse(grace.valid(boot: "b", now: 130 * second, date: start.addingTimeInterval(30)))
        XCTAssertFalse(grace.valid(boot: "a", now: 20 * second, date: start.addingTimeInterval(30)))
        XCTAssertFalse(grace.valid(boot: "a", now: 130 * second, date: start.addingTimeInterval(3600)))
    }

    func testTimeSinceTheStartOnlyGrows() {
        let first = Elapsed.nanoseconds
        XCTAssertGreaterThan(first, 0)
        XCTAssertGreaterThanOrEqual(Elapsed.nanoseconds, first)
    }

    func testOnlyTheWatchOpensItsCodes() throws {
        let watch = Curve25519.KeyAgreement.PrivateKey()
        let codes = Data(#"{"codes":[]}"#.utf8)
        let sealed = try WatchSeal.seal(codes, to: watch.publicKey.rawRepresentation)
        XCTAssertNil(sealed.range(of: codes))
        XCTAssertEqual(try WatchSeal.open(sealed, with: watch), codes)
        XCTAssertThrowsError(try WatchSeal.open(sealed, with: Curve25519.KeyAgreement.PrivateKey()))
        var changed = sealed
        changed[changed.count - 1] ^= 1
        XCTAssertThrowsError(try WatchSeal.open(changed, with: watch))
        XCTAssertThrowsError(try WatchSeal.open(Data(), with: watch))
    }
}
