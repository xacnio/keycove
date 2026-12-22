// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

/// Separate vaults switched like accounts (`keycove_core::profiles`). The first lives in the App Group's
/// vault folder, others under profiles/. Keychain items and settings are per profile (`Shared.scoped`).
@MainActor
final class ProfileList: ObservableObject {
    static let shared = ProfileList()

    @Published private(set) var all: [ProfileInfo] = []
    @Published private(set) var switching = false

    private var root: String { Shared.vaultDirectory.path }

    private init() {
        // Legacy key: the core keeps the setup's way back in profiles.json.
        Shared.defaults.removeObject(forKey: "profile_adding")
        Shared.defaults.removeObject(forKey: "profile_back")
        reload()
    }

    func reload() {
        all = KeycoveCore.profiles(root: root)
    }

    var active: ProfileInfo {
        all.first(where: { $0.active }) ?? Shared.profile
    }

    var several: Bool { all.count > 1 }

    /// For sync to keep alongside in a shared account. Any thread.
    nonisolated static func siblingVaults() -> [String] {
        KeycoveCore.siblingVaults(root: Shared.vaultDirectory.path, id: Shared.profileId)
    }

    // MARK: Switching

    func switchTo(_ id: String) async {
        guard !switching, id != Shared.profileId else { return }
        // Set first so the old profile's lock screen (and its Face ID prompt) never shows.
        switching = true
        let session = Session.shared
        // Whatever the state says: an unlock may just have ended.
        session.lockNow()
        // Let pending sync for the old profile finish before its settings give way.
        await CloudSync.shared.drain()
        KeycoveCore.lock()
        do {
            let next = try KeycoveCore.switchProfile(root: root, id: id)
            Shared.use(next)
        } catch {
            switching = false
            Toaster.shared.show(describe(error))
            return
        }
        profileChanged()
        reload()
        session.refresh()
        switching = false
    }

    /// Waits for the sheet or menu that asked to close.
    func switchSoon(_ id: String) {
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 350_000_000)
            await self.switchTo(id)
        }
    }

    private func profileChanged() {
        SpotlightIndex.clear()
        AutofillIdentities.clear()
        WatchSync.shared.clear()
        TotpCache.clear()
        RenewalNotifications.shared.profileChanged()
        GoogleAuth.shared.forgetAccess()
        // Look before sync: the next engine must never read the old profile's look.
        Look.shared.profileChanged()
        CloudSync.shared.profileChanged()
        Router.shared?.popToRoot()
    }

    // MARK: Adding

    /// The core records the way back in profiles.json, so it survives an app restart.
    func addAndOpen(_ name: String) -> String? {
        do {
            let added = try KeycoveCore.addProfile(root: root, name: name)
            // Must run while the source profile is still active: that is the way back.
            try KeycoveCore.beginProfileSetup(root: root, added: added.id)
            reload()
            switchSoon(added.id)
            return nil
        } catch {
            return describe(error)
        }
    }

    /// The profile it was added from, else (vault removed) the first other one.
    var setupBack: ProfileInfo? {
        KeycoveCore.profileSetupBack(root: root)
    }

    /// A profile added for this setup is removed by the core; one whose vault was removed stays.
    func cancelSetup() async {
        guard !switching, setupBack != nil else { return }
        switching = true
        let session = Session.shared
        session.lockNow()
        await CloudSync.shared.drain()
        KeycoveCore.lock()
        // Ask before the core follows the next profile.
        let hasVault = KeycoveCore.hasVault()
        let done: ProfileSetupCancel
        do {
            done = try KeycoveCore.cancelProfileSetup(root: root, hasVault: hasVault)
        } catch {
            switching = false
            Toaster.shared.show(describe(error))
            return
        }
        Shared.use(done.open)
        if let removed = done.removed { forgetKept(removed) }
        profileChanged()
        reload()
        session.refresh()
        switching = false
    }

    // MARK: The vault of each

    /// Records the open vault's id for the other profiles' sync; also ends a new profile's setup.
    func noteVault() {
        let id = Shared.profileId
        guard let vaultId = KeycoveCore.vaultId(), all.first(where: { $0.id == id })?.vaultId != vaultId else { return }
        KeycoveCore.noteProfileVault(root: root, id: id, vaultId: vaultId)
        reload()
    }

    func forgetVault() {
        KeycoveCore.noteProfileVault(root: root, id: Shared.profileId, vaultId: nil)
        reload()
    }

    // MARK: Editing

    func rename(_ id: String, to name: String) -> String? {
        do {
            try KeycoveCore.renameProfile(root: root, id: id, name: name)
            reload()
            return nil
        } catch {
            return describe(error)
        }
    }

    func setColor(_ id: String, _ color: UInt32) {
        do {
            try KeycoveCore.setProfileColor(root: root, id: id, color: color)
            reload()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    func canRemove(_ profile: ProfileInfo) -> Bool {
        !profile.active && profile.id != Shared.firstProfile
    }

    /// Deletes folder, Keychain items and settings; sync account copies stay. Returns an error, or nil.
    func remove(_ id: String) -> String? {
        do {
            try KeycoveCore.removeProfile(root: root, id: id)
        } catch {
            return describe(error)
        }
        forgetKept(id)
        reload()
        return nil
    }

    private func forgetKept(_ id: String) {
        Keys.forget(profile: id)
        SectionKeys.forget(profile: id)
        SyncKeys.forget(profile: id)
        Look.forget(profile: id)
        HomeTagFold.forget(profile: id)
        RenewalNotifications.forget(profile: id)
        Session.forgetRules(profile: id)
    }
}
