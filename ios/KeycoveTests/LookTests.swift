// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

    func testColoursAreTheCoresPalette() {
        for light in [false, true] {
            let colors = LookColors(accentId: "indigo", light: light)
            let palette = KeycoveCore.lookPalette(accentId: "indigo", light: light)
            let pairs: [(Color, LookColor)] = [
                (colors.accent, palette.accent), (colors.accentEnd, palette.accentEnd), (colors.accentText, palette.accentText),
                (colors.glow, palette.glow), (colors.container, palette.container),
            ]
            for (color, expected) in pairs {
                let c = components(color)
                XCTAssertEqual(c.r, expected.red, accuracy: 0.001)
                XCTAssertEqual(c.g, expected.green, accuracy: 0.001)
                XCTAssertEqual(c.b, expected.blue, accuracy: 0.001)
            }
        }
        // Dark enough to read on the light theme.
        XCTAssertLessThanOrEqual(HSL(rgb: rgb(LookColors(accentId: "amber", light: true).accentText)).l, 0.43)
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

        // Unknown ids and path traversal fall back to the default clouds.
        for id in ["", "whatever", "photo:nope", "photo:", "custom:", "custom:.", "custom:..", "custom:../x",
                   "custom:a/b", "custom:a\\b", "custom:c:d"] {
            XCTAssertEqual(Look.wallpaper(of: id), .clouds("violet"), id)
        }
    }

    // MARK: Look files

    func testAdoptingTheVaultsLook() {
        let look = Look.shared
        let before = look.choice
        defer {
            look.adopt(SyncLook(accent: before.accent, wallpaper: before.wallpaper, changedAt: before.changedAt, pictureSha256: nil,
                                pictureBlur: UInt8(before.blur), pictureDim: UInt8(before.dim), hiddenKinds: nil), pictureReady: true)
        }
        look.adopt(SyncLook(accent: "cyan", wallpaper: "photo:dusk", changedAt: 42, pictureSha256: nil, pictureBlur: 30, pictureDim: nil, hiddenKinds: nil),
                   pictureReady: true)
        XCTAssertEqual(look.choice.accent, "cyan")
        XCTAssertEqual(look.choice.wallpaper, "photo:dusk")
        XCTAssertEqual(look.choice.changedAt, 42)
        XCTAssertEqual(look.choice.blur, 30)
        XCTAssertEqual(look.choice.dim, before.dim)

        // Picture missing locally: keep the background, take the rest.
        look.adopt(SyncLook(accent: "red", wallpaper: "custom:background-1.jpg", changedAt: 43, pictureSha256: "ab",
                            pictureBlur: nil, pictureDim: nil, hiddenKinds: nil), pictureReady: false)
        XCTAssertEqual(look.choice.accent, "red")
        XCTAssertEqual(look.choice.wallpaper, "photo:dusk")

        // An accent or background this build doesn't know becomes the default.
        look.adopt(SyncLook(accent: "nope", wallpaper: "photo:nope", changedAt: 44, pictureSha256: nil,
                            pictureBlur: nil, pictureDim: nil, hiddenKinds: nil), pictureReady: true)
        XCTAssertEqual(look.choice.accent, "indigo")
        XCTAssertEqual(look.choice.wallpaper, "violet")
        look.markChanged(50)
        XCTAssertEqual(look.choice.changedAt, 50)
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
