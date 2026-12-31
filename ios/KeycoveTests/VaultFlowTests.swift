// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import XCTest
import KeycoveCore

/// End to end against the real Rust vault. One vault per process, so each test uses a fresh
/// folder and deletes it after.
@MainActor
final class VaultFlowTests: XCTestCase {
    private static let password = Data("correct horse battery".utf8)

    private var directory: URL!

    override func setUpWithError() throws {
        continueAfterFailure = false
        KeycoveCore.lock()
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("keycove-tests-\(UUID().uuidString)", isDirectory: true)
        KeycoveCore.start(dataDir: directory.path, language: "en")
        XCTAssertFalse(KeycoveCore.hasVault())
    }

    override func tearDownWithError() throws {
        KeycoveCore.lock()
        try? KeycoveCore.deleteVault()
        try? FileManager.default.removeItem(at: directory)
    }

    // MARK: Helpers

    private func isWrongCredentials(_ error: Error) -> Bool {
        guard let error = error as? KeycoveError else { return false }
        if case .WrongCredentials = error { return true }
        return false
    }

    private func isLocked(_ error: Error) -> Bool {
        guard let error = error as? KeycoveError else { return false }
        if case .Locked = error { return true }
        return false
    }

    private func saveLogin(title: String, password: String = "first-password", totp: String = "") throws -> String {
        var login = try KeycoveCore.newItem(kind: "login")
        login.title = title
        login.username = "ada@example.com"
        login.password = password
        login.urls = ["https://\(title.lowercased()).com/login"]
        login.totp = totp
        return try KeycoveCore.saveItem(input: login)
    }

    // MARK: Create, lock, unlock

    func testCreateLockAndUnlock() throws {
        let secretKey = try KeycoveCore.createVault(password: Self.password)
        XCTAssertTrue(KeycoveCore.hasVault())
        XCTAssertTrue(KeycoveCore.isUnlocked())
        XCTAssertNotNil(KeycoveCore.vaultId())
        // The Secret Key normalizes from any case.
        XCTAssertEqual(KeycoveCore.normalizeSecretKey(text: secretKey.lowercased()), secretKey)
        XCTAssertNil(KeycoveCore.normalizeSecretKey(text: "not a secret key"))

        let vaultKey = try KeycoveCore.vaultKey()
        KeycoveCore.lock()
        XCTAssertFalse(KeycoveCore.isUnlocked())
        XCTAssertTrue(KeycoveCore.hasVault())
        XCTAssertThrowsError(try KeycoveCore.items()) { XCTAssertTrue(self.isLocked($0)) }

        // A wrong password (or a malformed Secret Key) leaves it locked.
        XCTAssertThrowsError(try KeycoveCore.unlock(password: Data("wrong".utf8), secretKey: secretKey)) {
            XCTAssertTrue(self.isWrongCredentials($0))
        }
        XCTAssertThrowsError(try KeycoveCore.unlock(password: Self.password, secretKey: "K1-nope")) {
            XCTAssertTrue(self.isWrongCredentials($0))
        }
        XCTAssertFalse(KeycoveCore.isUnlocked())

        try KeycoveCore.unlock(password: Self.password, secretKey: secretKey)
        XCTAssertTrue(KeycoveCore.isUnlocked())

        // The vault key kept behind Face ID opens it as well.
        KeycoveCore.lock()
        try KeycoveCore.unlockWithKey(key: vaultKey)
        XCTAssertTrue(KeycoveCore.isUnlocked())
    }

    // MARK: Items

    func testLoginAndCardSaveSortAndReadBack() throws {
        _ = try KeycoveCore.createVault(password: Self.password)

        var login = try KeycoveCore.newItem(kind: "login")
        login.title = "GitHub"
        login.username = "ada@example.com"
        login.password = "pw-1"
        login.urls = ["https://github.com/login"]
        login.totp = "JBSWY3DPEHPK3PXP"
        let loginId = try KeycoveCore.saveItem(input: login)

        var card = try KeycoveCore.newItem(kind: "card")
        card.title = "Ada Visa"
        card.card.number = "4111111111111111"
        card.card.holder = "Ada Lovelace"
        card.card.expiry = "08/29"
        card.card.cvv = "123"
        let cardId = try KeycoveCore.saveItem(input: card)

        // Sorted by title.
        let items = try KeycoveCore.items()
        XCTAssertEqual(items.map(\.title), ["Ada Visa", "GitHub"])
        XCTAssertEqual(items.map(\.kind), ["card", "login"])
        XCTAssertTrue(items[1].hasTotp)

        let full = try KeycoveCore.itemFull(id: loginId)
        XCTAssertEqual(full.item.title, "GitHub")
        XCTAssertEqual(full.input.username, "ada@example.com")
        XCTAssertEqual(full.input.password, "pw-1")
        XCTAssertEqual(full.totp?.code.count, 6)
        XCTAssertNotNil(full.passwordStrength)
        XCTAssertTrue(full.rows.contains { $0.key == "password" && $0.hidden })

        let cardFull = try KeycoveCore.itemFull(id: cardId)
        XCTAssertEqual(cardFull.input.card.number.filter(\.isNumber), "4111111111111111")
        XCTAssertEqual(cardFull.card?.luhnValid, true)
        XCTAssertEqual(cardFull.item.card?.network, "Visa")
        XCTAssertEqual(cardFull.item.card?.networkKey, "visa")

        // Matching for autofill.
        XCTAssertEqual(try KeycoveCore.findLogins(webDomain: "github.com", packageName: nil).map(\.id), [loginId])
        XCTAssertTrue(try KeycoveCore.findLogins(webDomain: "example.org", packageName: nil).isEmpty)
        let credentials = try KeycoveCore.credentials(id: loginId, markUsed: true)
        XCTAssertEqual(credentials.username, "ada@example.com")
        XCTAssertEqual(credentials.password, "pw-1")
    }

    func testChangingAPasswordKeepsTheOldOneInTheHistory() throws {
        _ = try KeycoveCore.createVault(password: Self.password)
        let id = try saveLogin(title: "Example", password: "first-password")
        var input = try KeycoveCore.itemFull(id: id).input
        input.password = "second-password"
        _ = try KeycoveCore.saveItem(input: input)

        let full = try KeycoveCore.itemFull(id: id)
        XCTAssertEqual(full.input.password, "second-password")
        XCTAssertEqual(full.passwordHistory.map(\.password), ["first-password"])
        XCTAssertGreaterThan(full.revision, 1)
    }

    func testValidationFailuresComeBackInWords() throws {
        _ = try KeycoveCore.createVault(password: Self.password)
        var card = try KeycoveCore.newItem(kind: "card")
        card.card.number = "4111111111111111"
        card.card.expiry = "13/29"
        card.card.cvv = "123"
        XCTAssertThrowsError(try KeycoveCore.saveItem(input: card)) { error in
            guard case .Failed(let message)? = error as? KeycoveError else { return XCTFail("expected a message") }
            XCTAssertFalse(message.isEmpty)
        }
    }

    func testTotpFromAnOtpauthAddress() throws {
        _ = try KeycoveCore.createVault(password: Self.password)
        let uri = "otpauth://totp/Example:ada?secret=JBSWY3DPEHPK3PXP&issuer=Example&digits=6&period=30"
        let id = try saveLogin(title: "Example", totp: uri)

        let totp = try XCTUnwrap(try KeycoveCore.itemFull(id: id).totp)
        XCTAssertEqual(totp.secret, "JBSWY3DPEHPK3PXP")
        XCTAssertEqual(totp.issuer, "Example")
        XCTAssertEqual(totp.digits, 6)
        XCTAssertEqual(totp.period, 30)
        XCTAssertEqual(totp.code.count, 6)
        XCTAssertTrue(totp.code.allSatisfy(\.isNumber))
        XCTAssertTrue((1...30).contains(totp.remaining))

        let code = try XCTUnwrap(try KeycoveCore.totpCode(id: id))
        XCTAssertEqual(code.code.count, 6)
        XCTAssertEqual(code.period, 30)

        // A login without one has no code.
        let plain = try saveLogin(title: "Plain")
        XCTAssertNil(try KeycoveCore.totpCode(id: plain))
    }

    // MARK: Trash

    func testTrashRestoreAndDelete() throws {
        _ = try KeycoveCore.createVault(password: Self.password)
        let id = try saveLogin(title: "Example")

        try KeycoveCore.setFavorite(id: id, favorite: true)
        XCTAssertTrue(try KeycoveCore.items()[0].favorite)

        try KeycoveCore.trashItem(id: id)
        XCTAssertTrue(try KeycoveCore.items().isEmpty)
        let trashed = try KeycoveCore.trashedItems()
        XCTAssertEqual(trashed.count, 1)
        XCTAssertTrue(trashed[0].trashed)

        try KeycoveCore.restoreItem(id: id)
        XCTAssertEqual(try KeycoveCore.items().count, 1)
        XCTAssertTrue(try KeycoveCore.trashedItems().isEmpty)

        try KeycoveCore.trashItem(id: id)
        try KeycoveCore.deleteItem(id: id)
        XCTAssertTrue(try KeycoveCore.trashedItems().isEmpty)
        XCTAssertThrowsError(try KeycoveCore.itemFull(id: id))

        // Empty the trash.
        let a = try saveLogin(title: "A")
        let b = try saveLogin(title: "B")
        try KeycoveCore.trashItem(id: a)
        try KeycoveCore.trashItem(id: b)
        XCTAssertEqual(try KeycoveCore.emptyTrash(), 2)
        XCTAssertTrue(try KeycoveCore.trashedItems().isEmpty)
    }

    // MARK: Backup

    func testBackupRoundTripOnAnotherPhone() throws {
        let secretKey = try KeycoveCore.createVault(password: Self.password)
        let id = try saveLogin(title: "Example", password: "pw-1")
        let backup = try KeycoveCore.exportBackup()
        XCTAssertTrue(KeycoveCore.isBackup(backup: backup))
        XCTAssertFalse(KeycoveCore.isBackup(backup: Data([1, 2, 3])))

        // The phone is gone; another one joins from the backup.
        KeycoveCore.lock()
        try KeycoveCore.deleteVault()
        XCTAssertFalse(KeycoveCore.hasVault())
        try KeycoveCore.joinFromBackup(backup: backup, password: Self.password, secretKey: secretKey)
        XCTAssertTrue(KeycoveCore.isUnlocked())
        XCTAssertEqual(try KeycoveCore.items().count, 1)
        XCTAssertEqual(try KeycoveCore.itemFull(id: id).input.password, "pw-1")
    }

    func testJoiningWithAWrongPasswordFails() throws {
        let secretKey = try KeycoveCore.createVault(password: Self.password)
        let backup = try KeycoveCore.exportBackup()
        KeycoveCore.lock()
        try KeycoveCore.deleteVault()
        XCTAssertThrowsError(
            try KeycoveCore.joinFromBackup(backup: backup, password: Data("wrong".utf8), secretKey: secretKey)
        ) { XCTAssertTrue(self.isWrongCredentials($0)) }
        XCTAssertFalse(KeycoveCore.isUnlocked())
    }

    // MARK: Tools that need no vault

    func testPasswordGeneratorAndRating() throws {
        var options = KeycoveCore.passwordOptions()
        options.length = 24
        let password = try KeycoveCore.generatePasswordWith(options: options)
        XCTAssertEqual(password.count, 24)

        let strong = KeycoveCore.passwordRating(password: password)
        let weak = KeycoveCore.passwordRating(password: "123456")
        XCTAssertGreaterThanOrEqual(strong.score, 3)
        XCTAssertLessThanOrEqual(weak.score, 1)
        XCTAssertGreaterThan(strong.fraction, weak.fraction)
        XCTAssertNotEqual(password, try KeycoveCore.generatePasswordWith(options: options))
    }

    func testCardInfoChecksTheNumber() {
        let good = KeycoveCore.cardInfo(number: "4111111111111111", title: "")
        XCTAssertTrue(good.luhnValid)
        XCTAssertTrue(good.complete)
        XCTAssertEqual(good.network, "Visa")
        XCTAssertEqual(good.networkKey, "visa")
        XCTAssertEqual(good.formatted, "4111 1111 1111 1111")
        XCTAssertTrue(good.masked.hasSuffix("1111"))

        let bad = KeycoveCore.cardInfo(number: "4111111111111112", title: "")
        XCTAssertFalse(bad.luhnValid)
        XCTAssertNotNil(bad.warning)
    }

    func testKindsAreComplete() {
        let kinds = KeycoveCore.kinds()
        XCTAssertEqual(kinds.count, 15)
        XCTAssertEqual(kinds.filter(\.addable).count, 13)
        XCTAssertEqual(Set(kinds.map(\.kind)).count, 15)
        XCTAssertNotNil(KeycoveCore.kindInfo(kind: "login"))
        XCTAssertNil(KeycoveCore.kindInfo(kind: "nope"))
    }
}
