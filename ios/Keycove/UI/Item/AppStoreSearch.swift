import SwiftUI
import KeycoveCore

/// An app found on the App Store: what an iOS app link keeps (bundle ID, name) and what the list shows.
struct StoreApp: Identifiable {
    let trackId: Int
    let bundleId: String
    let name: String
    let seller: String
    let artwork: URL?

    var id: Int { trackId }
}

/// Apple's public iTunes Search API, for apps by name. Asked only when the person submits a search; the term and the
/// phone's region go to Apple, nothing from the vault.
enum AppStoreSearch {
    private struct Reply: Decodable {
        let results: [Found]
    }

    private struct Found: Decodable {
        let trackId: Int?
        let trackName: String?
        let bundleId: String?
        let sellerName: String?
        let artworkUrl100: String?
        let artworkUrl60: String?
    }

    /// No cookies or cache kept between searches.
    private static let session = URLSession(configuration: .ephemeral)

    /// The App Store region of this phone (two letters, lowercase); `us` when it has none.
    private static var country: String {
        let region: String?
        if #available(iOS 16, *) {
            region = Locale.current.region?.identifier
        } else {
            region = Locale.current.regionCode
        }
        guard let code = region, code.count == 2, code.allSatisfy({ $0.isLetter }) else { return "us" }
        return code.lowercased()
    }

    static func search(_ term: String) async throws -> [StoreApp] {
        var parts = URLComponents()
        parts.scheme = "https"
        parts.host = "itunes.apple.com"
        parts.path = "/search"
        parts.queryItems = [
            URLQueryItem(name: "entity", value: "software"),
            URLQueryItem(name: "limit", value: "20"),
            URLQueryItem(name: "country", value: country),
            URLQueryItem(name: "term", value: term),
        ]
        guard let url = parts.url else { throw URLError(.badURL) }
        let request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
        let (data, response) = try await session.data(for: request)
        if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw URLError(.badServerResponse)
        }
        let reply = try JSONDecoder().decode(Reply.self, from: data)
        var seen = Set<Int>()
        return reply.results.compactMap { found in
            guard let trackId = found.trackId, let bundleId = found.bundleId, !bundleId.isEmpty,
                  let name = found.trackName, !name.isEmpty, seen.insert(trackId).inserted else { return nil }
            let artwork = (found.artworkUrl100 ?? found.artworkUrl60).flatMap { URL(string: $0) }
            return StoreApp(trackId: trackId, bundleId: bundleId, name: name, seller: found.sellerName ?? "", artwork: artwork)
        }
    }
}

/// "Add app" on iOS: a search of the App Store by name (iOS lists no installed apps), run only when the person submits
/// it; the results with their artwork, name and seller, those already linked marked. Manual entry stays at the bottom.
struct AppStorePicker: View {
    let linked: [AppLinkInput]
    let onPick: (StoreApp) -> Void
    let onManual: () -> Void

    @Environment(\.look) private var look
    @State private var term = ""
    @State private var results: [StoreApp]?
    @State private var searched = ""
    @State private var searching = false
    @State private var error: String?
    @State private var running: Task<Void, Never>?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text(L("itm_add_app")).font(.kcHeadline).foregroundStyle(Palette.text)
                EditField(
                    label: L("apppick_store_search"), value: term, hint: L("apppick_store_hint"),
                    actions: AnyView(searchButton),
                    onSubmit: { search() },
                    onChange: { term = $0 }
                )
                ItemHint(text: L("apppick_store_note"))
                if let error {
                    Note(text: error, color: Palette.danger)
                }
                found
                ItemSmallAction(text: L("apppick_manual"), symbol: "keyboard", action: onManual)
            }
            .padding(20)
        }
        .onDisappear { running?.cancel() }
    }

    private var searchButton: some View {
        Button { search() } label: {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(look.accentText)
                .frame(width: 36, height: 32)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L("apppick_store_search"))
    }

    @ViewBuilder private var found: some View {
        if searching {
            HStack {
                Spacer()
                ProgressView()
                Spacer()
            }
            .padding(.vertical, 20)
        } else if let results {
            if results.isEmpty {
                Note(text: L("no_results"))
            } else {
                Panel {
                    ForEach(Array(results.enumerated()), id: \.offset) { index, app in
                        if index > 0 { RowDivider() }
                        row(app)
                    }
                }
            }
        }
    }

    private func row(_ app: StoreApp) -> some View {
        let taken = isLinked(app)
        return Button { onPick(app) } label: {
            HStack(spacing: 12) {
                artwork(app)
                VStack(alignment: .leading, spacing: 2) {
                    Text(app.name).font(.kcBody).foregroundStyle(Palette.text).lineLimit(1)
                    Text(taken ? L("apppick_linked") : app.seller).font(.kcLabel).foregroundStyle(Palette.mute).lineLimit(1)
                }
                Spacer(minLength: 8)
                if taken {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.success)
                }
            }
            .padding(.horizontal, 14).padding(.vertical, 10)
            .frame(minHeight: 60)
            .contentShape(Rectangle())
            .opacity(taken ? 0.55 : 1)
        }
        .buttonStyle(.plain)
        .disabled(taken)
    }

    private func artwork(_ app: StoreApp) -> some View {
        AsyncImage(url: app.artwork) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Palette.line
        }
        .frame(width: 40, height: 40)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
    }

    private func isLinked(_ app: StoreApp) -> Bool {
        linked.contains { $0.platform == "ios" && $0.id.caseInsensitiveCompare(app.bundleId) == .orderedSame }
    }

    /// Searches for what was typed, a moment after the last submit (several in a row ask once); nothing for an empty
    /// field or the term already shown.
    private func search() {
        let query = term.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return }
        if query == searched, results != nil, error == nil { return }
        running?.cancel()
        running = Task { @MainActor in
            try? await Task.sleep(nanoseconds: 350_000_000)
            if Task.isCancelled { return }
            searching = true
            error = nil
            do {
                let apps = try await AppStoreSearch.search(query)
                if Task.isCancelled { return }
                results = apps
                searched = query
            } catch {
                if Task.isCancelled { return }
                self.error = Self.message(for: error)
            }
            searching = false
        }
    }

    /// A short message: offline, or the search failed.
    private static func message(for failure: Error) -> String {
        let offline: [URLError.Code] = [.notConnectedToInternet, .networkConnectionLost, .dataNotAllowed, .internationalRoamingOff]
        if let url = failure as? URLError, offline.contains(url.code) {
            return L("apppick_store_offline")
        }
        return L("apppick_store_failed")
    }
}
