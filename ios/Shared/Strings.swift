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
