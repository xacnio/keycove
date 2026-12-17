import Foundation

/// What a share sheet handed over (Safari, or any app sharing a link or some text), reduced to what a login needs.
struct SharedContent: Equatable {
    /// The page's title, as the sharing app gave it (may be empty).
    var title = ""
    /// The web address, with its scheme (`https://…`), or empty when none was shared.
    var url = ""
    /// Any other shared text (the part that is not the address).
    var text = ""
}

/// Pure text handling for the Share extension, kept apart from UIKit so it can be tested.
enum SharedParsing {
    /// The first `http` or `https` address in `text`, with its scheme (`example.com/login` becomes
    /// `https://example.com/login`), or nil.
    static func firstWebAddress(in text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return nil }
        let whole = NSRange(trimmed.startIndex..., in: trimmed)
        for match in detector.matches(in: trimmed, options: [], range: whole) {
            guard let url = match.url, let range = Range(match.range, in: trimmed) else { continue }
            let written = String(trimmed[range])
            if written.contains("://") {
                // Typed with a scheme: keep what was typed, if it is a web address.
                let scheme = url.scheme?.lowercased()
                if scheme == "http" || scheme == "https" { return written }
                continue
            }
            // Typed without one: the detector adds `http`; a login belongs on https.
            let scheme = url.scheme?.lowercased()
            if scheme == "http" || scheme == "https" { return "https://" + written }
        }
        return nil
    }

    /// The shared pieces as one `SharedContent`: the address from `urlStrings` (what the sharing app gave as a link),
    /// else the first address found in `texts`; the title from `pageTitle` unless it is only the address; the rest of
    /// the text (without the address) as `text`.
    static func content(urlStrings: [String], texts: [String], pageTitle: String?) -> SharedContent {
        var result = SharedContent()
        result.url = urlStrings.lazy.compactMap { firstWebAddress(in: $0) }.first
            ?? texts.lazy.compactMap { firstWebAddress(in: $0) }.first
            ?? ""
        let title = (pageTitle ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !title.isEmpty, firstWebAddress(in: title) != title, title != result.url {
            result.title = title
        }
        var pieces: [String] = []
        for text in texts {
            var rest = text.trimmingCharacters(in: .whitespacesAndNewlines)
            if let address = firstWebAddress(in: rest) {
                // Take the address out of the text it came in (it may have been typed without its scheme).
                rest = rest.replacingOccurrences(of: address, with: "")
                if let bare = address.components(separatedBy: "://").last { rest = rest.replacingOccurrences(of: bare, with: "") }
                // Closing the gap it leaves.
                rest = rest.replacingOccurrences(of: " {2,}", with: " ", options: .regularExpression)
                rest = rest.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            // The page title often arrives as the shared text too: it is the title, not a note.
            if rest.isEmpty || rest == result.title { continue }
            pieces.append(rest)
        }
        result.text = pieces.joined(separator: "\n")
        return result
    }

    /// The host of an address without its `www.`, in lower case; empty when there is none.
    static func host(of address: String) -> String {
        let trimmed = address.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        let withScheme = trimmed.contains("://") ? trimmed : "https://" + trimmed
        guard var host = URLComponents(string: withScheme)?.host?.lowercased() else { return "" }
        if host.hasPrefix("www.") { host.removeFirst(4) }
        return host
    }

    /// A title to suggest when the page gave none: the host without `www.` and its last label's dot part,
    /// capitalised (`accounts.example.com` → `Example`); empty when there is no host.
    static func fallbackTitle(for address: String) -> String {
        let labels = host(of: address).split(separator: ".").map(String.init)
        guard let name = labels.count >= 2 ? labels[labels.count - 2] : labels.first, !name.isEmpty else { return "" }
        return name.prefix(1).uppercased() + name.dropFirst()
    }
}
