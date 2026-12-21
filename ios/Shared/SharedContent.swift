// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation

/// A share sheet's payload, reduced to what a login needs.
struct SharedContent: Equatable {
    var title = ""
    /// With scheme (`https://…`), or empty.
    var url = ""
    /// Shared text minus the address.
    var text = ""
}

/// UIKit-free so it can be tested.
enum SharedParsing {
    /// Scheme-less addresses get https (example.com/login → https://example.com/login).
    static func firstWebAddress(in text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return nil }
        let whole = NSRange(trimmed.startIndex..., in: trimmed)
        for match in detector.matches(in: trimmed, options: [], range: whole) {
            guard let url = match.url, let range = Range(match.range, in: trimmed) else { continue }
            let written = String(trimmed[range])
            if written.contains("://") {
                // Typed with a scheme: keep it if it's a web address.
                let scheme = url.scheme?.lowercased()
                if scheme == "http" || scheme == "https" { return written }
                continue
            }
            // Typed without one: the detector adds http; logins belong on https.
            let scheme = url.scheme?.lowercased()
            if scheme == "http" || scheme == "https" { return "https://" + written }
        }
        return nil
    }

    /// Address from urlStrings, else the first in texts; title from pageTitle unless it's just
    /// the address; the remaining text as `text`.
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
                // Remove the address from its text (it may lack its scheme).
                rest = rest.replacingOccurrences(of: address, with: "")
                if let bare = address.components(separatedBy: "://").last { rest = rest.replacingOccurrences(of: bare, with: "") }
                rest = rest.replacingOccurrences(of: " {2,}", with: " ", options: .regularExpression)
                rest = rest.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            // The title often arrives as shared text too: it's the title, not a note.
            if rest.isEmpty || rest == result.title { continue }
            pieces.append(rest)
        }
        result.text = pieces.joined(separator: "\n")
        return result
    }
}
