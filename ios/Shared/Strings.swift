// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation

/// Localizable.strings, generated from the Android resources by scripts/ios_strings.py (Android key
/// names). Placeholders: %1$@ for text, %d for numbers.
func L(_ key: String, _ arguments: CVarArg...) -> String {
    let format = NSLocalizedString(key, comment: "")
    guard !arguments.isEmpty else { return format }
    return String(format: format, locale: Locale.current, arguments: arguments)
}

/// A plural text (`Localizable.stringsdict`): `Lp("drive_found", 2)` → "Vault from 2 devices".
func Lp(_ key: String, _ count: Int) -> String {
    String.localizedStringWithFormat(NSLocalizedString(key, comment: ""), count)
}

/// Plural whose count isn't the first argument (Android's %1$s … %2$d). The generated stringsdict
/// picks by the first argument, so `count` picks "one" (exactly 1) or "other" here, then all
/// arguments fill the placeholders in order.
func Lp(_ key: String, count: Int, _ arguments: CVarArg...) -> String {
    let forms = Bundle.main.url(forResource: "Localizable", withExtension: "stringsdict")
        .flatMap { NSDictionary(contentsOf: $0) as? [String: Any] }
        .flatMap { $0[key] as? [String: Any] }
        .flatMap { $0["count"] as? [String: Any] }
    let one = count == 1 ? forms?["one"] as? String : nil
    guard let format = one ?? forms?["other"] as? String else {
        return arguments.map { "\($0)" }.joined(separator: " · ")
    }
    return String(format: format, locale: Locale.current, arguments: arguments)
}
