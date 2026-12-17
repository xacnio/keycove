import XCTest
@testable import Keycove

final class ShareParsingTests: XCTestCase {
    func testFirstWebAddressKeepsAScheme() {
        XCTAssertEqual(SharedParsing.firstWebAddress(in: "https://example.com/login?x=1"), "https://example.com/login?x=1")
        XCTAssertEqual(SharedParsing.firstWebAddress(in: "  http://example.com  "), "http://example.com")
    }

    func testFirstWebAddressAddsHttpsWhenTheSchemeIsMissing() {
        XCTAssertEqual(SharedParsing.firstWebAddress(in: "example.com/login"), "https://example.com/login")
    }

    func testFirstWebAddressFindsALinkInsideText() {
        XCTAssertEqual(SharedParsing.firstWebAddress(in: "Sign in here: https://example.com/in and be quick"), "https://example.com/in")
    }

    func testFirstWebAddressIgnoresWhatIsNotAWebAddress() {
        XCTAssertNil(SharedParsing.firstWebAddress(in: ""))
        XCTAssertNil(SharedParsing.firstWebAddress(in: "just some words"))
        XCTAssertNil(SharedParsing.firstWebAddress(in: "mailto:someone@example.com"))
        XCTAssertNil(SharedParsing.firstWebAddress(in: "ftp://example.com/file"))
    }

    func testContentFromSafariGivesTheAddressAndTheTitle() {
        let content = SharedParsing.content(urlStrings: ["https://accounts.example.com/signup"], texts: [], pageTitle: "  Create your account  ")
        XCTAssertEqual(content.url, "https://accounts.example.com/signup")
        XCTAssertEqual(content.title, "Create your account")
        XCTAssertEqual(content.text, "")
    }

    func testContentDropsATitleThatIsOnlyTheAddress() {
        let content = SharedParsing.content(urlStrings: ["https://example.com/"], texts: [], pageTitle: "https://example.com/")
        XCTAssertEqual(content.title, "")
    }

    func testContentTakesTheAddressFromSharedTextWhenThereIsNoLink() {
        let content = SharedParsing.content(urlStrings: [], texts: ["Try https://example.com/join today"], pageTitle: nil)
        XCTAssertEqual(content.url, "https://example.com/join")
        XCTAssertEqual(content.text, "Try today")
    }

    func testContentKeepsPlainTextAsTheNote() {
        let content = SharedParsing.content(urlStrings: [], texts: ["my wifi at the office"], pageTitle: nil)
        XCTAssertEqual(content.url, "")
        XCTAssertEqual(content.text, "my wifi at the office")
    }

    func testContentDoesNotRepeatTheTitleAsANote() {
        let content = SharedParsing.content(urlStrings: ["https://example.com/"], texts: ["Example Domain"], pageTitle: "Example Domain")
        XCTAssertEqual(content.title, "Example Domain")
        XCTAssertEqual(content.text, "")
    }

    func testContentFromOnlyTheAddressAsText() {
        let content = SharedParsing.content(urlStrings: [], texts: ["https://example.com/login"], pageTitle: nil)
        XCTAssertEqual(content.url, "https://example.com/login")
        XCTAssertEqual(content.text, "")
    }

    func testHostDropsWwwAndLowercases() {
        XCTAssertEqual(SharedParsing.host(of: "https://WWW.Example.com/path"), "example.com")
        XCTAssertEqual(SharedParsing.host(of: "accounts.example.com"), "accounts.example.com")
        XCTAssertEqual(SharedParsing.host(of: ""), "")
    }

    func testFallbackTitleIsTheSiteName() {
        XCTAssertEqual(SharedParsing.fallbackTitle(for: "https://accounts.example.com/x"), "Example")
        XCTAssertEqual(SharedParsing.fallbackTitle(for: "https://www.github.com"), "Github")
        XCTAssertEqual(SharedParsing.fallbackTitle(for: "localhost"), "Localhost")
        XCTAssertEqual(SharedParsing.fallbackTitle(for: ""), "")
    }
}
