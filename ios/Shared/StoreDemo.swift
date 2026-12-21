// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation

/// App Store screenshots only (scripts/store-screens/ios.sh, KeycoveUITests). A debug build started with
/// `-KeycoveStoreDemo en|tr -KeycoveStoreScreen <id>` runs on the sample vault in a folder, settings suite
/// and Keychain service of its own, emptied on every launch, so the real vault and its keys are never
/// touched. Release builds never enter it (`language` is always nil there).
enum StoreDemo {
    #if DEBUG
    /// en or tr; nil outside the demo.
    static let language: String? = {
        guard let value = argument(after: "-KeycoveStoreDemo") else { return nil }
        return value.hasPrefix("tr") ? "tr" : "en"
    }()

    /// 01-vault, 02-item, 03-generator, 04-codes, 05-check, 06-cards or 07-lock.
    static let screen: String = argument(after: "-KeycoveStoreScreen") ?? "01-vault"

    private static func argument(after flag: String) -> String? {
        let arguments = ProcessInfo.processInfo.arguments
        guard let index = arguments.firstIndex(of: flag), index + 1 < arguments.count else { return nil }
        return arguments[index + 1]
    }
    #else
    static let language: String? = nil
    static let screen = ""
    #endif

    static var active: Bool { language != nil }

    /// Settings suite and Keychain service used instead of the App Group and the real service.
    static let defaultsSuite = "dev.xacnio.keycove.storedemo"
    static let keychainService = "dev.xacnio.keycove.storedemo"

    /// Caches/store-demo/<language>: stands in for the App Group container.
    static var folder: URL? {
        guard let language else { return nil }
        return FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("store-demo", isDirectory: true)
            .appendingPathComponent(language, isDirectory: true)
    }
}
