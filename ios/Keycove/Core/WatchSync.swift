// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import CryptoKit
import WatchConnectivity
import KeycoveCore

/// Sends one-time codes to the paired watch, which generates them itself, sealed to the watch's own key
/// (WatchSeal). Uses the application context (latest only); a locked vault sends nothing. Icons ride a separate context key because
/// `transferUserInfo` never arrives in the simulator.
@MainActor
final class WatchSync: NSObject, ObservableObject {
    static let shared = WatchSync()

    nonisolated static var supported: Bool { WCSession.isSupported() }

    /// Hash of what was sent, not the codes themselves.
    private var lastSent: Data?
    /// Keeps the context small; past it the watch shows letters.
    private static let iconBudget: UInt32 = 48 * 1024

    private override init() {
        super.init()
        guard Self.supported else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    var enabled: Bool {
        get { Shared.defaults.object(forKey: Shared.scoped("watch_codes")) as? Bool ?? true }
        set {
            Shared.defaults.set(newValue, forKey: Shared.scoped("watch_codes"))
            objectWillChange.send()
            update()
        }
    }

    func update() {
        guard Self.supported else { return }
        #if DEBUG
        // Simulator testing: `-KeycoveWatchSample` sends two made-up codes.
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

    /// Another profile is active; its codes go once its vault opens.
    func clear() {
        guard Self.supported else { return }
        send(payload: Self.empty, icons: [:], looks: [:])
    }

    private static let empty = Data(#"{"codes":[]}"#.utf8)

    /// `icons`: item id → 48 px PNG (base64); `looks`: inset, light or full.
    private func send(payload data: Data, icons: [String: String], looks: [String: String]) {
        let session = WCSession.default
        guard session.activationState == .activated, session.isPaired, session.isWatchAppInstalled else { return }
        guard let iconData = try? JSONSerialization.data(withJSONObject: icons, options: [.sortedKeys]),
              let lookData = try? JSONSerialization.data(withJSONObject: looks, options: [.sortedKeys]) else { return }
        let key = session.receivedApplicationContext["key"] as? Data
        let all = Data(SHA256.hash(data: (key ?? Data()) + data + iconData + lookData))
        guard all != lastSent else { return }
        do {
            if data == Self.empty {
                // Nothing secret: this one also reaches a watch whose key isn't here.
                try session.updateApplicationContext(["payload": data])
            } else {
                // Without a key the watch keeps what it has; it sends one when it starts.
                guard let key else { return }
                let parts = try PropertyListEncoder().encode(["payload": data, "icons": iconData, "looks": lookData])
                try session.updateApplicationContext(["sealed": WatchSeal.seal(parts, to: key)])
            }
            lastSent = all
        } catch {
            // Retried on the next change, activation or watch state change.
        }
    }

    #if DEBUG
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

    /// RFC 6238 test key; one with an icon (white ring, to check the dark circle), one without.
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

    /// The watch's key.
    nonisolated func session(_ session: WCSession, didReceiveApplicationContext context: [String: Any]) {
        Task { @MainActor in WatchSync.shared.update() }
    }

    nonisolated func sessionWatchStateDidChange(_ session: WCSession) {
        Task { @MainActor in
            WatchSync.shared.lastSent = nil
            WatchSync.shared.update()
        }
    }

    nonisolated func sessionDidBecomeInactive(_ session: WCSession) {}

    nonisolated func sessionDidDeactivate(_ session: WCSession) {
        session.activate()
    }
}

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
