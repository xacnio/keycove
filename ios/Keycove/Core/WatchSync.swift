import SwiftUI
import WatchConnectivity
import KeycoveCore

/// Sends the one-time codes to the paired Apple Watch (the KeycoveWatch app), which makes the codes itself.
/// The list goes as the application context, so the watch gets only the latest: after unlocking, when the items change
/// while unlocked, and an empty list when the setting is turned off or the vault is removed (which clears the watch).
/// A locked vault sends nothing: the watch keeps what it has. Everything comes from the core in one read of the vault
/// (`watchBundle`, Wear OS's too): the list (each code's link and parsed parts, the letter, tile colour and icon look the
/// phone draws, and the accent) and the site icons, made 48 px. The icons go under their own key of the same context
/// (`transferUserInfo` never arrives in the simulator), so the watch decodes them only when they change, with how each
/// sits in its circle under a third key.
@MainActor
final class WatchSync: NSObject, ObservableObject {
    static let shared = WatchSync()

    /// An iPhone (an iPad has no watch).
    nonisolated static var supported: Bool { WCSession.isSupported() }

    /// What was last handed to WatchConnectivity, so an unchanged list isn't sent again.
    private var lastSent: Data?
    /// The icons together stay under this (base64 bytes), so the context stays small; past it the watch shows letters.
    private static let iconBudget: UInt32 = 48 * 1024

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
            sendSample()
            return
        }
        #endif
        if !enabled || !KeycoveCore.hasVault() {
            send(payload: Self.empty, icons: [:], looks: [:])
        } else if KeycoveCore.isUnlocked(), let bundle = try? KeycoveCore.watchBundle(
            accent: Look.accents.first(where: { $0.id == Look.shared.choice.accent })?.rgb,
            iconSide: 48, iconBudget: Self.iconBudget, partBytes: 0
        ) {
            send(payload: Data(bundle.payload.utf8), icons: bundle.icons, looks: bundle.looks)
        }
    }

    /// Takes the codes off the watch (another profile is in use: its codes go once its vault is open).
    func clear() {
        guard Self.supported else { return }
        send(payload: Self.empty, icons: [:], looks: [:])
    }

    /// No codes: the watch keeps nothing.
    private static let empty = Data(#"{"codes":[]}"#.utf8)

    /// `payload`: the list as JSON (`watchBundle`'s `payload`); `icons` and `looks`: item id → its 48 px PNG in base64, and
    /// how it sits in its circle (`inset`, `light` or `full`).
    private func send(payload data: Data, icons: [String: String], looks: [String: String]) {
        let session = WCSession.default
        guard session.activationState == .activated, session.isPaired, session.isWatchAppInstalled else { return }
        guard let iconData = try? JSONSerialization.data(withJSONObject: icons, options: [.sortedKeys]),
              let lookData = try? JSONSerialization.data(withJSONObject: looks, options: [.sortedKeys]) else { return }
        let all = data + iconData + lookData
        guard all != lastSent else { return }
        do {
            try session.updateApplicationContext(["payload": data, "icons": iconData, "looks": lookData])
            lastSent = all
        } catch {
            // Tried again on the next change, activation or watch state change.
        }
    }

    #if DEBUG
    /// The made-up codes below as the core would send them: the letter and tile colour by its rules, the icon made small.
    private func sendSample() {
        var icons: [String: String] = [:]
        var looks: [String: String] = [:]
        var list: [[String: Any]] = []
        for code in Self.sample {
            if let icon = code.icon, let png = KeycoveCore.watchIcon(icon: icon, side: 48) {
                icons[code.id] = png.base64EncodedString()
                looks[code.id] = KeycoveCore.siteIconLook(icon: icon)
            }
            list.append([
                "id": code.id, "title": code.title, "account": code.account, "uri": code.uri,
                "initial": KeycoveCore.initial(title: code.title) ?? "",
                "color": Int(KeycoveCore.tileColor(kind: "login", title: code.title)),
            ])
        }
        if let payload = try? JSONSerialization.data(withJSONObject: ["codes": list], options: [.sortedKeys]) {
            send(payload: payload, icons: icons, looks: looks)
        }
    }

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
