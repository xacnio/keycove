import Foundation

/// A text from the string tables (`Localizable.strings`, written from the Android resources by
/// `scripts/ios_strings.py`, so the keys are Android's names): `L("unlock_keycove")`,
/// `L("home_search_in", "Logins")`. Placeholders are `%1$@` for text and `%d` for numbers.
func L(_ key: String, _ arguments: CVarArg...) -> String {
    let format = NSLocalizedString(key, comment: "")
    guard !arguments.isEmpty else { return format }
    return String(format: format, locale: Locale.current, arguments: arguments)
}

/// A plural text (`Localizable.stringsdict`): `Lp("drive_found", 2)` → "Vault from 2 devices".
func Lp(_ key: String, _ count: Int) -> String {
    String.localizedStringWithFormat(NSLocalizedString(key, comment: ""), count)
}

/// A plural text with more than its count, the count not first: `Lp("join_vault_detail", count: 3, "2 hours ago", 3)` →
/// "synced 2 hours ago · 3 devices" (Android's `%1$s … %2$d`). The generated stringsdict picks its form by the first
/// argument, so `Lp` can't take these: `count` picks the form here, "one" for exactly 1 (English's and Turkish's rule),
/// else "other", and the form is formatted with `arguments`, every one of its placeholders in order (the count too).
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
