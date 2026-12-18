import SwiftUI
import ImageIO
import WatchConnectivity
import KeycoveCore

/// Sends the one-time codes to the paired Apple Watch (the KeycoveWatch app), which makes the codes itself.
/// The list goes as the application context, so the watch gets only the latest: after unlocking, when the items change
/// while unlocked, and an empty list when the setting is turned off or the vault is removed (which clears the watch).
/// A locked vault sends nothing: the watch keeps what it has. The site icons, made 48 px, go under their own key of the
/// same context (`transferUserInfo` never arrives in the simulator), so the watch decodes them only when they change.
@MainActor
final class WatchSync: NSObject, ObservableObject {
    static let shared = WatchSync()

    /// An iPhone (an iPad has no watch).
    nonisolated static var supported: Bool { WCSession.isSupported() }

    /// What was last handed to WatchConnectivity, so an unchanged list isn't sent again.
    private var lastSent: Data?
    /// Icons already made small: item id → (the vault's base64, the 48 px PNG as base64).
    private var small: [String: (source: String, png: String)] = [:]
    /// The icons together stay under this, so the context stays small; past it the watch shows letters.
    private static let iconBudget = 48 * 1024

    private override init() {
        super.init()
        guard Self.supported else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    /// Settings › Apple Watch: on by default.
    var enabled: Bool {
        get { Shared.defaults.object(forKey: "watch_codes") as? Bool ?? true }
        set {
            Shared.defaults.set(newValue, forKey: "watch_codes")
            objectWillChange.send()
            update()
        }
    }

    /// The vault's codes to the watch (while unlocked), or none when the setting is off or there is no vault.
    func update() {
        guard Self.supported else { return }
        #if DEBUG
        // Simulator testing without a vault: `-KeycoveWatchSample` sends two made-up codes.
        if ProcessInfo.processInfo.arguments.contains("-KeycoveWatchSample") {
            send(Self.sample)
            return
        }
        #endif
        if !enabled || !KeycoveCore.hasVault() {
            send([])
        } else if KeycoveCore.isUnlocked(), let codes = try? KeycoveCore.watchCodes() {
            send(codes)
        }
    }

    private func send(_ codes: [WatchCode]) {
        let list = codes.map { ["id": $0.id, "title": $0.title, "account": $0.account, "uri": $0.uri] }
        var payload: [String: Any] = ["codes": list]
        if let rgb = Look.accents.first(where: { $0.id == Look.shared.choice.accent })?.rgb { payload["accent"] = rgb }
        let session = WCSession.default
        guard session.activationState == .activated, session.isPaired, session.isWatchAppInstalled else { return }
        guard let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]),
              let icons = try? JSONSerialization.data(withJSONObject: icons(codes), options: [.sortedKeys]) else { return }
        let both = data + icons
        guard both != lastSent else { return }
        do {
            try session.updateApplicationContext(["payload": data, "icons": icons])
            lastSent = both
        } catch {
            // Tried again on the next change, activation or watch state change.
        }
    }

    /// Item id → its icon as a 48 px PNG in base64, for the codes that have one (made once per icon).
    private func icons(_ codes: [WatchCode]) -> [String: String] {
        var result: [String: String] = [:]
        var total = 0
        var kept: [String: (source: String, png: String)] = [:]
        for code in codes {
            guard let icon = code.icon else { continue }
            let png: String
            if let known = small[code.id], known.source == icon {
                png = known.png
            } else if let made = Self.thumbnail(icon)?.base64EncodedString() {
                png = made
            } else {
                continue
            }
            kept[code.id] = (icon, png)
            guard total + png.count <= Self.iconBudget else { continue }
            total += png.count
            result[code.id] = png
        }
        small = kept
        return result
    }

    #if DEBUG
    /// Two made-up codes (RFC 6238's test key), one with an icon (a white ring, to check the dark circle) and one without.
    private static let sample: [WatchCode] = [
        WatchCode(
            id: "sample-1", title: "Example", account: "someone@example.com",
            uri: "otpauth://totp/Example:someone%40example.com?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Example",
            icon: "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAACqaXHeAAAA+ElEQVR42u2aiw2FMAwDScT+K/dN8AT9pXE4LxD74hYJuC6EEEIIfVUWPbC11h5NmVkZAG8CnwRimYNHgDCF4DtBuFr41XNMKfiONrhy+BXzXTn8Ch+uHn7Wj1cIP+PrznxZRYD2Ktsf9eeVwo/49Ovj8mrb7/VLAypuv8c3DQAAAGqe/7f+aQAAAAAAAAAAAAD4q8gPlTv05J8GAAAA8+dI9fzTgB4Aai1465cG7KCqsv2hBmSH0Osv7ONo1ldrHkE56/anLsFsEEb9+ImhWcIveQyehjA7f6n5yItuFXjPaCpyDv8KKzz/Jf8WnwGi/hoOIYQQEtEP9498WiFV6dIAAAAASUVORK5CYII="
        ),
        WatchCode(
            id: "sample-2", title: "Sample Bank", account: "",
            uri: "otpauth://totp/Sample%20Bank?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA&algorithm=SHA256&digits=8",
            icon: nil
        ),
    ]
    #endif

    /// The icon as a PNG no larger than 48 px.
    private static func thumbnail(_ base64: String) -> Data? {
        let options = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 48,
        ] as CFDictionary
        guard let data = Data(base64Encoded: base64.trimmingCharacters(in: .whitespacesAndNewlines), options: .ignoreUnknownCharacters),
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return nil }
        return UIImage(cgImage: image).pngData()
    }
}

extension WatchSync: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        Task { @MainActor in WatchSync.shared.update() }
    }

    /// The watch app was installed or removed, or another watch was paired.
    nonisolated func sessionWatchStateDidChange(_ session: WCSession) {
        Task { @MainActor in
            WatchSync.shared.lastSent = nil
            WatchSync.shared.update()
        }
    }

    nonisolated func sessionDidBecomeInactive(_ session: WCSession) {}

    /// Switching to another watch: activate again for the new one.
    nonisolated func sessionDidDeactivate(_ session: WCSession) {
        session.activate()
    }
}

/// Settings › Apple Watch: whether the codes go to the watch. Shown on an iPhone only.
struct WatchSettingsGroup: View {
    @ObservedObject private var watch = WatchSync.shared

    var body: some View {
        if WatchSync.supported {
            PrefGroup(L("ios_watch_title"), note: L("ios_watch_note")) {
                PrefSwitchRow(
                    title: L("ios_watch_show"),
                    symbol: "applewatch",
                    tint: PrefHue.security,
                    isOn: Binding(get: { watch.enabled }, set: { watch.enabled = $0 })
                )
            }
        }
    }
}
