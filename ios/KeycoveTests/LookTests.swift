import XCTest
import SwiftUI
import UIKit
import KeycoveCore
@testable import Keycove

@MainActor
final class LookTests: XCTestCase {
    private func rgb(_ color: Color) -> UInt32 {
        let c = components(color)
        return (UInt32((c.r * 255).rounded()) << 16) | (UInt32((c.g * 255).rounded()) << 8) | UInt32((c.b * 255).rounded())
    }

    private func components(_ color: Color) -> (r: Double, g: Double, b: Double) {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        UIColor(color).getRed(&r, green: &g, blue: &b, alpha: &a)
        return (Double(r), Double(g), Double(b))
    }

    // MARK: HSL

    func testHSLOfThePrimaries() {
        let red = HSL(rgb: 0xFF0000)
        XCTAssertEqual(red.h, 0, accuracy: 0.001)
        XCTAssertEqual(red.s, 1, accuracy: 0.001)
        XCTAssertEqual(red.l, 0.5, accuracy: 0.001)
        XCTAssertEqual(HSL(rgb: 0x00FF00).h, 120, accuracy: 0.001)
        XCTAssertEqual(HSL(rgb: 0x0000FF).h, 240, accuracy: 0.001)

        let white = HSL(rgb: 0xFFFFFF)
        XCTAssertEqual(white.s, 0, accuracy: 0.001)
        XCTAssertEqual(white.l, 1, accuracy: 0.001)
        let grey = HSL(rgb: 0x808080)
        XCTAssertEqual(grey.s, 0, accuracy: 0.001)
        XCTAssertEqual(grey.l, 128.0 / 255, accuracy: 0.001)
    }

    func testHSLRoundTripsThroughAColor() {
        for rgb: UInt32 in [0x7262FF, 0x3B82F6, 0x06B6D4, 0x22C55E, 0xF59E0B, 0xF97316, 0xEC4899, 0xEF4444, 0x000000, 0xFFFFFF] {
            let back = components(HSL(rgb: rgb).color)
            XCTAssertEqual(back.r, Double((rgb >> 16) & 0xFF) / 255, accuracy: 0.005, String(rgb, radix: 16))
            XCTAssertEqual(back.g, Double((rgb >> 8) & 0xFF) / 255, accuracy: 0.005, String(rgb, radix: 16))
            XCTAssertEqual(back.b, Double(rgb & 0xFF) / 255, accuracy: 0.005, String(rgb, radix: 16))
        }
    }

    // MARK: Accent colours

    func testEveryAccentMakesItsColours() {
        XCTAssertEqual(Look.accents.count, 8)
        for accent in Look.accents {
            let colors = LookColors(accentId: accent.id)
            let c = components(colors.accent)
            XCTAssertEqual(c.r, Double((accent.rgb >> 16) & 0xFF) / 255, accuracy: 0.005, accent.id)
            // Accent text is light enough to read on the dark screens.
            XCTAssertGreaterThanOrEqual(HSL(rgb: rgb(colors.accentText)).l, 0.79, accent.id)
            // The base of the clouds and the containers are dark.
            XCTAssertLessThanOrEqual(HSL(rgb: rgb(colors.glow)).l, 0.14, accent.id)
            XCTAssertLessThanOrEqual(HSL(rgb: rgb(colors.container)).l, 0.22, accent.id)
        }
    }

    func testShiftedWithNoChangeIsTheAccent() {
        let colors = LookColors(accentId: "indigo")
        let plain = components(colors.shifted(hue: 0, saturation: 0) { $0 })
        let accent = components(colors.accent)
        XCTAssertEqual(plain.r, accent.r, accuracy: 0.005)
        XCTAssertEqual(plain.g, accent.g, accuracy: 0.005)
        XCTAssertEqual(plain.b, accent.b, accuracy: 0.005)
        // A whole turn of the hue is no change either.
        let turned = components(colors.shifted(hue: 1, saturation: 0) { $0 })
        XCTAssertEqual(turned.r, accent.r, accuracy: 0.005)
        XCTAssertEqual(turned.b, accent.b, accuracy: 0.005)
    }

    func testUnknownAccentFallsBackToTheFirst() {
        XCTAssertEqual(LookColors(accentId: "nope").accent, LookColors(accentId: "indigo").accent)
    }

    func testEveryBackdropHasClouds() {
        let colors = LookColors.default
        for id in Look.backdrops where id != "plain" {
            XCTAssertFalse(Look.clouds(id, colors: colors).isEmpty, id)
        }
        XCTAssertTrue(Look.clouds("plain", colors: colors).isEmpty)
    }

    // MARK: Wallpaper ids

    func testWallpaperIdsAreParsedSafely() {
        XCTAssertEqual(Look.wallpaper(of: "aurora"), .clouds("aurora"))
        XCTAssertEqual(Look.wallpaper(of: "violet"), .clouds("violet"))
        XCTAssertEqual(Look.wallpaper(of: "photo:nebula"), .photo("nebula"))
        XCTAssertEqual(Look.wallpaper(of: "custom:background-1700000000000.jpg"), .custom("background-1700000000000.jpg"))

        // Unknown ids and anything that could leave the pictures folder fall back to the default clouds.
        for id in ["", "whatever", "photo:nope", "photo:", "custom:", "custom:.", "custom:..", "custom:../x",
                   "custom:a/b", "custom:a\\b", "custom:c:d"] {
            XCTAssertEqual(Look.wallpaper(of: id), .clouds("violet"), id)
        }
    }

    // MARK: Look files

    func testRemoteLookRoundTrips() throws {
        let remote = Look.Remote(accent: "cyan", wallpaper: "photo:dusk", changedAt: 1_700_000_000_123,
                                 pictureSha: "abc123", blur: 30, dim: 60)
        let back = try XCTUnwrap(Look.parse(Look.toRemoteJson(remote)))
        XCTAssertEqual(back.accent, "cyan")
        XCTAssertEqual(back.wallpaper, "photo:dusk")
        XCTAssertEqual(back.changedAt, 1_700_000_000_123)
        XCTAssertEqual(back.pictureSha, "abc123")
        XCTAssertEqual(back.blur, 30)
        XCTAssertEqual(back.dim, 60)
    }

    func testOlderLookFilesHaveNoBlurOrDim() throws {
        let json = #"{"accent":"red","wallpaper":"plain","changed_at":5,"picture_sha256":null}"#
        let remote = try XCTUnwrap(Look.parse(Data(json.utf8)))
        XCTAssertEqual(remote.accent, "red")
        XCTAssertEqual(remote.changedAt, 5)
        XCTAssertNil(remote.pictureSha)
        XCTAssertNil(remote.blur)
        XCTAssertNil(remote.dim)
    }

    func testLookFilesAreRangeCheckedAndRejectedWhenBroken() throws {
        let json = #"{"accent":"red","wallpaper":"plain","changed_at":5,"picture_blur":250,"picture_dim":-3}"#
        let remote = try XCTUnwrap(Look.parse(Data(json.utf8)))
        XCTAssertEqual(remote.blur, 100)
        XCTAssertNil(remote.dim)

        XCTAssertNil(Look.parse(Data("nope".utf8)))
        XCTAssertNil(Look.parse(Data(#"{"accent":"red"}"#.utf8)))
    }

    func testSha256() {
        XCTAssertEqual(Look.sha256(Data("abc".utf8)), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    }

    // MARK: App icons

    func testAppIconsMatchTheCatalog() {
        let ids = AppIcons.all.map(\.id)
        XCTAssertEqual(ids.count, 15)
        XCTAssertEqual(Set(ids).count, 15)
        XCTAssertEqual(AppIcons.all.first?.id, AppIcons.defaultId)
        // The primary icon has no alternate name; every other one is `AppIcon-<id>`.
        XCTAssertNil(AppIcons.all[0].alternateName)
        XCTAssertEqual(AppIcons.all.dropFirst().compactMap(\.alternateName), ids.dropFirst().map { "AppIcon-\($0)" })
        for icon in AppIcons.all {
            XCTAssertNotNil(UIImage(named: icon.preview), icon.preview)
        }
    }
}
