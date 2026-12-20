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

    func testTileColourIsTheCoresScheme() {
        // The one scheme every app draws (`tint::tile_color`), pinned by the core's own test.
        XCTAssertEqual(KeycoveCore.tileColor(kind: "login", title: "GitHub"), 0x512FDA)
        // The tile draws exactly that colour.
        XCTAssertEqual(rgb(Color(rgb: KeycoveCore.tileColor(kind: "login", title: "GitHub"))), 0x512FDA)
    }

    func testTileColourByKind() {
        XCTAssertEqual(KeycoveCore.tileColor(kind: "card", title: "x"), 0x2E9BFF)
        XCTAssertEqual(KeycoveCore.tileColor(kind: "identity", title: "x"), 0x14B8A6)
        XCTAssertEqual(KeycoveCore.tileColor(kind: "note", title: "x"), 0xF59E0B)
        XCTAssertEqual(KeycoveCore.tileColor(kind: "authenticator", title: "x"), 0x22C55E)
        XCTAssertEqual(KeycoveCore.tileColor(kind: "wifi", title: "x"), 0x06B6D4)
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

    // MARK: Card expiry (the library's, as every platform reads it)

    func testCardExpiryFormats() {
        XCTAssertEqual(KeycoveCore.cardExpiryState(expiry: "12/2099"), "valid")
        for text in ["01/2000", "12/20", "07-05", "07.2005", "01 05", " 7/2001 "] {
            XCTAssertEqual(KeycoveCore.cardExpiryState(expiry: text), "expired", text)
        }
        for bad in ["", "0729", "13/29", "00/29", "ab/cd", "07/", "garbage"] {
            XCTAssertNil(KeycoveCore.cardExpiryState(expiry: bad), bad)
        }
    }

    func testCardExpiryAroundThisMonth() {
        // The library counts months in UTC: this month is still good (and soon over), last month is not.
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let now = calendar.dateComponents([.year, .month], from: Date())
        XCTAssertEqual(KeycoveCore.cardExpiryState(expiry: String(format: "%02d/%d", now.month!, now.year!)), "soon")
        let last = calendar.dateComponents([.year, .month], from: calendar.date(byAdding: .month, value: -1, to: Date())!)
        XCTAssertEqual(KeycoveCore.cardExpiryState(expiry: String(format: "%02d/%d", last.month!, last.year!)), "expired")
    }

    // MARK: Addresses and names

    func testHostOf() {
        XCTAssertEqual(KeycoveCore.hostOf(url: "example.com/path"), "example.com")
        XCTAssertEqual(KeycoveCore.hostOf(url: "https://a.b.c:8080/x?y=1"), "a.b.c")
        XCTAssertEqual(KeycoveCore.hostOf(url: "  www.Example.org  "), "example.org")
        XCTAssertEqual(KeycoveCore.hostOf(url: "http://user:pw@host.test/"), "host.test")
        XCTAssertEqual(KeycoveCore.hostOf(url: ""), "")
    }

    func testCardNetworkNamesAndKeys() {
        XCTAssertEqual(KeycoveCore.cardNetworkName(network: "amex"), "American Express")
        XCTAssertEqual(KeycoveCore.cardNetworkName(network: "unionpay"), "UnionPay")
        XCTAssertEqual(KeycoveCore.cardNetworkName(network: "jcb"), "JCB")
        XCTAssertEqual(KeycoveCore.cardNetworkName(network: "diners"), "Diners Club")
        XCTAssertEqual(KeycoveCore.cardNetworkName(network: "MIR"), "Mir")
        XCTAssertEqual(KeycoveCore.cardNetworkName(network: "visa"), "Visa")
        // The marks are drawn by key, whatever spelling the card was saved with.
        XCTAssertEqual(KeycoveCore.cardNetworkKey(network: "Mastercard"), "mastercard")
        XCTAssertEqual(KeycoveCore.cardNetworkKey(network: "American Express"), "amex")
        XCTAssertNil(KeycoveCore.cardNetworkKey(network: "Nonesuch"))
    }

    func testRelativeTimeIsNeverEmpty() {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        XCTAssertFalse(relativeTime(now).isEmpty)
        XCTAssertFalse(relativeTime(now - 3_600_000).isEmpty)
    }
}
