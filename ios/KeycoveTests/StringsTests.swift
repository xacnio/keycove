import XCTest
@testable import Keycove

/// The string tables written by scripts/ios_strings.py from the Android resources, read through the app's bundle.
final class StringsTests: XCTestCase {
    private func table(_ name: String, _ language: String) throws -> [String: Any] {
        let path = try XCTUnwrap(
            Bundle.main.path(forResource: "Localizable", ofType: name, inDirectory: nil, forLocalization: language),
            "Localizable.\(name) for \(language)"
        )
        return try XCTUnwrap(NSDictionary(contentsOfFile: path) as? [String: Any])
    }

    private func isEnglish() -> Bool { Bundle.main.preferredLocalizations.first == "en" }

    func testAppNameIsKeycove() {
        XCTAssertEqual(L("app_name"), "Keycove")
    }

    func testAMissingKeyShowsItself() {
        XCTAssertEqual(L("this_key_does_not_exist"), "this_key_does_not_exist")
    }

    func testPlaceholdersTakeTheirArguments() throws {
        let text = L("home_search_in", "Logins")
        XCTAssertTrue(text.contains("Logins"), text)
        XCTAssertFalse(text.contains("%"), text)
        // Two arguments, in the order the text numbers them.
        let conflict = L("conflict_text", "Pixel", "5 min ago")
        XCTAssertTrue(conflict.contains("Pixel") && conflict.contains("5 min ago"), conflict)
        XCTAssertFalse(conflict.contains("%"), conflict)
        try XCTSkipUnless(isEnglish(), "the exact wording is English")
        XCTAssertEqual(text, "Search Logins")
    }

    func testPluralsFollowTheCount() throws {
        try XCTSkipUnless(isEnglish(), "the exact wording is English")
        XCTAssertEqual(Lp("drive_found", 1), "Vault from 1 device")
        XCTAssertEqual(Lp("drive_found", 2), "Vault from 2 devices")
    }

    func testEveryEnglishKeyIsInTurkish() throws {
        let en = try table("strings", "en")
        let tr = try table("strings", "tr")
        XCTAssertGreaterThan(en.count, 500)
        XCTAssertEqual(Set(en.keys), Set(tr.keys), "keys only in one language")

        let enPlurals = try table("stringsdict", "en")
        let trPlurals = try table("stringsdict", "tr")
        XCTAssertFalse(enPlurals.isEmpty)
        XCTAssertEqual(Set(enPlurals.keys), Set(trPlurals.keys))
    }

    func testPlaceholdersAgreeBetweenLanguagesAndNoneIsAndroids() throws {
        let en = try table("strings", "en")
        let tr = try table("strings", "tr")
        let placeholder = try NSRegularExpression(pattern: "%(?:\\d+\\$)?[@dsf]")
        func placeholders(_ text: String) -> [String] {
            let range = NSRange(text.startIndex..., in: text)
            return placeholder.matches(in: text, range: range).map { (text as NSString).substring(with: $0.range) }.sorted()
        }
        for (key, value) in en {
            guard let english = value as? String, let turkish = tr[key] as? String else { continue }
            XCTAssertEqual(placeholders(english), placeholders(turkish), key)
            // Android's `%s` / `%1$s` must have become `%@`: a `%s` would crash the formatter.
            XCTAssertFalse(placeholders(english).contains { $0.hasSuffix("s") }, key)
            XCTAssertFalse(placeholders(turkish).contains { $0.hasSuffix("s") }, key)
        }
    }
}
