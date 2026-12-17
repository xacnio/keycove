import XCTest
import SwiftUI
import UIKit
import KeycoveCore
@testable import Keycove

@MainActor
final class ItemKitTests: XCTestCase {
    private func rgb(_ color: Color) -> UInt32 {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        UIColor(color).getRed(&r, green: &g, blue: &b, alpha: &a)
        return (UInt32((r * 255).rounded()) << 16) | (UInt32((g * 255).rounded()) << 8) | UInt32((b * 255).rounded())
    }

    // MARK: Tile colours

    func testTileHueFollowsTheKotlinHashCode() {
        // Expected by hand: h = 31·h + utf16 unit over the lowercase title (32-bit, wrapping), then
        // (h & 0x7fffffff) % 9 into the nine hues. "a" = 97 → 97 % 9 = 7 (red).
        let cases: [(title: String, expected: UInt32)] = [
            ("a", 0xEF4444),                                                   // 97 → 7
            ("github", 0x14B8A6),                                              // -1245635613 → 2
            ("GitHub", 0x14B8A6),                                              // lowercased first
            ("google", 0x8B5CF6),                                              // -1240244679 → 8
            ("Netflix", 0xF59E0B),                                             // 1842975634 → 4
            ("Bank of Ada", 0xF59E0B),                                         // 264533305 → 4
            ("The quick brown fox jumps over the lazy dog", 0x2E9BFF),         // -2082818701 → 1
            ("", 0x7262FF),                                                    // 0 → 0
        ]
        for (title, expected) in cases {
            XCTAssertEqual(rgb(tileHue(kind: "login", title: title)), expected, title)
        }
    }

    func testTileHueByKind() {
        XCTAssertEqual(rgb(tileHue(kind: "card", title: "x")), 0x2E9BFF)
        XCTAssertEqual(rgb(tileHue(kind: "identity", title: "x")), 0x14B8A6)
        XCTAssertEqual(rgb(tileHue(kind: "note", title: "x")), 0xF59E0B)
        XCTAssertEqual(rgb(tileHue(kind: "authenticator", title: "x")), 0x22C55E)
        XCTAssertEqual(rgb(tileHue(kind: "wifi", title: "x")), 0x06B6D4)
    }

    func testEveryKindHasItsSymbols() {
        for info in KeycoveCore.kinds() {
            XCTAssertFalse(kindSymbol(info.kind).isEmpty, info.kind)
            // Only the generic "Tag" glyph may end up on the generic symbol.
            if info.glyph != "Tag" {
                XCTAssertNotEqual(glyphSymbol(info.glyph), "tag", info.glyph)
            }
        }
        XCTAssertEqual(kindSymbol("login"), "key.horizontal.fill")
        XCTAssertEqual(kindSymbol("nope"), "tag.fill")
    }

    // MARK: Card expiry

    func testParseExpiry() throws {
        var expiry = try XCTUnwrap(parseExpiry("07/29"))
        XCTAssertEqual(expiry.year, 2029)
        XCTAssertEqual(expiry.month, 7)
        expiry = try XCTUnwrap(parseExpiry("7/2031"))
        XCTAssertEqual(expiry.year, 2031)
        XCTAssertEqual(expiry.month, 7)
        expiry = try XCTUnwrap(parseExpiry(" 12-30 "))
        XCTAssertEqual(expiry.year, 2030)
        XCTAssertEqual(expiry.month, 12)
        expiry = try XCTUnwrap(parseExpiry("01 05"))
        XCTAssertEqual(expiry.year, 2005)

        for bad in ["", "0729", "13/29", "00/29", "07/29/30", "ab/cd", "07/"] {
            XCTAssertNil(parseExpiry(bad), bad)
        }
    }

    func testIsExpired() {
        XCTAssertTrue(isExpired("01/2000"))
        XCTAssertTrue(isExpired("12/20"))
        XCTAssertFalse(isExpired("12/2099"))
        XCTAssertFalse(isExpired("garbage"))

        // This month is still good; last month is not.
        let calendar = Calendar.current
        let now = calendar.dateComponents([.year, .month], from: Date())
        XCTAssertFalse(isExpired(String(format: "%02d/%d", now.month!, now.year!)))
        let last = calendar.dateComponents([.year, .month], from: calendar.date(byAdding: .month, value: -1, to: Date())!)
        XCTAssertTrue(isExpired(String(format: "%02d/%d", last.month!, last.year!)))
    }

    // MARK: Addresses and names

    func testWithScheme() {
        XCTAssertEqual(withScheme("example.com"), "https://example.com")
        XCTAssertEqual(withScheme("http://example.com"), "http://example.com")
        XCTAssertEqual(withScheme("ftp://files.example.com"), "ftp://files.example.com")
    }

    func testHostOf() {
        XCTAssertEqual(hostOf("example.com/path"), "example.com")
        XCTAssertEqual(hostOf("https://a.b.c:8080/x?y=1"), "a.b.c")
        XCTAssertEqual(hostOf("  www.example.org  "), "www.example.org")
        XCTAssertEqual(hostOf("http://user:pw@host.test/"), "host.test")
        XCTAssertEqual(hostOf(""), "")
    }

    func testNetworkName() {
        XCTAssertEqual(networkName("amex"), "American Express")
        XCTAssertEqual(networkName("unionpay"), "UnionPay")
        XCTAssertEqual(networkName("jcb"), "JCB")
        XCTAssertEqual(networkName("diners"), "Diners Club")
        XCTAssertEqual(networkName("mir"), "MIR")
        XCTAssertEqual(networkName("visa"), "Visa")
        XCTAssertEqual(networkName("mastercard"), "Mastercard")
        XCTAssertEqual(networkName(""), "")
    }

    func testRelativeTimeIsNeverEmpty() {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        XCTAssertFalse(relativeTime(now).isEmpty)
        XCTAssertFalse(relativeTime(now - 3_600_000).isEmpty)
    }
}
