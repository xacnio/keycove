// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import XCTest

/// Raw App Store screenshots (scripts/store-screens/ios.sh), only in the KeycoveScreenshots scheme. Each
/// screen launches the debug app afresh in its store demo (sample vault in a folder of its own, see
/// Shared/StoreDemo.swift), waits for the app's "ready" marker and keeps a screenshot attachment named
/// after the screen. The language comes from KEYCOVE_STORE_LANG (set by the script as
/// TEST_RUNNER_KEYCOVE_STORE_LANG), else from the runner's own language (-testLanguage).
@MainActor
final class StoreScreenshots: XCTestCase {
    private static let readyMarker = "keycove-store-ready"

    override func setUpWithError() throws {
        // A screen that never reports ready is still captured; the failure is only a warning sign.
        continueAfterFailure = true
    }

    func test01Vault() { capture("01-vault") }
    func test02Item() { capture("02-item") }
    func test03Generator() { capture("03-generator") }
    func test04Codes() { capture("04-codes") }
    func test05Check() { capture("05-check") }
    func test06Cards() { capture("06-cards") }
    func test07Lock() { capture("07-lock") }

    private var language: String {
        let asked = ProcessInfo.processInfo.environment["KEYCOVE_STORE_LANG"] ?? ""
        if asked == "en" || asked == "tr" { return asked }
        return (Locale.preferredLanguages.first ?? "en").hasPrefix("tr") ? "tr" : "en"
    }

    private func capture(_ screen: String) {
        let language = self.language
        XCUIDevice.shared.orientation = .portrait

        let app = XCUIApplication()
        app.launchArguments = [
            "-KeycoveStoreDemo", language,
            "-KeycoveStoreScreen", screen,
            "-AppleLanguages", "(\(language))",
            "-AppleLocale", language == "tr" ? "tr_TR" : "en_US",
        ]
        app.launch()

        let ready = app.descendants(matching: .any)[Self.readyMarker]
        if !ready.waitForExistence(timeout: 30) {
            XCTFail("\(screen) (\(language)): the app never showed its ready marker")
        }
        // The last animations (push, countdown ring) settle.
        Thread.sleep(forTimeInterval: 1.0)

        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = screen
        attachment.lifetime = .keepAlways
        add(attachment)

        app.terminate()
    }
}
