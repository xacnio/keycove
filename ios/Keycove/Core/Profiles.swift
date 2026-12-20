import SwiftUI
import KeycoveCore

/// The profiles on this iPhone: separate vaults, switched like accounts (`keycove_core::profiles`). The list is
/// `profiles.json` in the App Group's vault folder; the first profile's vault is that folder itself and the others' are
/// under `profiles/`. The AutoFill and share extensions open whichever is active (`Shared.startVault`).
///
/// What belongs to a vault is kept per profile: its folder, and the Keychain items and settings named through
/// `Shared.scoped` (the Secret Key, the Face ID keys, sync, the look). The theme, the language and the timings are the
/// app's, the same in every profile.
@MainActor
final class ProfileList: ObservableObject {
    static let shared = ProfileList()

    /// Every profile, in the order made; the first is the data folder's own.
    @Published private(set) var all: [ProfileInfo] = []
    /// While one vault locks and the next profile's folder opens: the screens wait (`RootView`).
    @Published private(set) var switching = false

    private var root: String { Shared.vaultDirectory.path }

    private init() {
        // The way back from a new profile's setup is kept in `profiles.json` now (the core's `setup`); what this app kept
        // for it before goes.
        Shared.defaults.removeObject(forKey: "profile_adding")
        Shared.defaults.removeObject(forKey: "profile_back")
        reload()
    }

    func reload() {
        all = KeycoveCore.profiles(root: root)
    }

    /// The profile in use.
    var active: ProfileInfo {
        all.first(where: { $0.active }) ?? Shared.profile
    }

    /// With one profile, nothing about profiles shows but the settings page.
    var several: Bool { all.count > 1 }

    /// The vault ids of the other profiles, for the sync to keep alongside in a shared account. Any thread.
    nonisolated static func siblingVaults() -> [String] {
        KeycoveCore.siblingVaults(root: Shared.vaultDirectory.path, id: Shared.profileId)
    }

    // MARK: Switching

    /// Locks the open vault (its last change goes up to the sync first, as locking does), makes `id` the active profile and
    /// points the library at its folder: its lock screen shows, or the first-run setup when it has no vault yet.
    func switchTo(_ id: String) async {
        guard !switching, id != Shared.profileId else { return }
        // First, so no lock screen of the last profile shows (and asks for its face) in between.
        switching = true
        let session = Session.shared
        if session.state == .unlocked { session.lockNow() }
        // Whatever the sync still does for the last profile finishes before its settings give way to the next one's.
        await CloudSync.shared.drain()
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

    /// Switches a moment later, once the sheet or menu it was asked from is gone.
    func switchSoon(_ id: String) {
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 350_000_000)
            await self.switchTo(id)
        }
    }

    /// What follows the profile in use, besides the vault: nothing of the last one stays in the system's lists or on the
    /// watch, and the sync, the look and the screens start over as the next one's.
    private func profileChanged() {
        SpotlightIndex.clear()
        AutofillIdentities.clear()
        WatchSync.shared.clear()
        TotpCache.clear()
        // The last profile's renewal notifications go; the next one's are scheduled when it is unlocked.
        RenewalNotifications.shared.profileChanged()
        GoogleAuth.shared.forgetAccess()
        // The look before the sync: the next profile's engine asks for its look, never the last one's.
        Look.shared.profileChanged()
        CloudSync.shared.profileChanged()
        Router.shared?.popToRoot()
    }

    // MARK: Adding

    /// Adds a profile named `name` and, a moment later, switches to it for its first-run setup (the core notes the way
    /// back, in `profiles.json`, so it survives the app being closed meanwhile). Returns an error to show (a name in use,
    /// too many profiles), or nil.
    func addAndOpen(_ name: String) -> String? {
        do {
            let added = try KeycoveCore.addProfile(root: root, name: name)
            // While the one it is added from is still the active one: that is the way back.
            try KeycoveCore.beginProfileSetup(root: root, added: added.id)
            reload()
            switchSoon(added.id)
            return nil
        } catch {
            return describe(error)
        }
    }

    /// Where the first-run setup can go back to, with more than one profile (the core's rule): the one a new profile was
    /// added from, else (a profile whose vault was removed) the first other one.
    var setupBack: ProfileInfo? {
        KeycoveCore.profileSetupBack(root: root)
    }

    /// Leaves the first-run setup for `setupBack`. A profile added for this setup is removed by the core (it has nothing
    /// yet; never the first one, nor one that holds a vault); one whose vault was removed stays, with its name and colour.
    func cancelSetup() async {
        guard !switching, setupBack != nil else { return }
        switching = true
        let session = Session.shared
        if session.state == .unlocked { session.lockNow() }
        // Whatever the sync still does for this profile finishes first, as for any switch.
        await CloudSync.shared.drain()
        // Asked of the profile being left, before the library follows the next one.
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
        // The removed profile's folder went with it; what was kept for it here goes too.
        if let removed = done.removed { forgetKept(removed) }
        profileChanged()
        reload()
        session.refresh()
        switching = false
    }

    // MARK: The vault of each

    /// Notes the open vault's id (after unlocking, creating or joining): the other profiles' sync keeps it alongside. A new
    /// profile with a vault is set up: the core no longer offers its way back.
    func noteVault() {
        let id = Shared.profileId
        guard let vaultId = KeycoveCore.vaultId(), all.first(where: { $0.id == id })?.vaultId != vaultId else { return }
        KeycoveCore.noteProfileVault(root: root, id: id, vaultId: vaultId)
        reload()
    }

    /// The vault of the profile in use was removed from this iPhone.
    func forgetVault() {
        KeycoveCore.noteProfileVault(root: root, id: Shared.profileId, vaultId: nil)
        reload()
    }

    // MARK: Editing

    /// Returns an error to show (an empty name or one in use), or nil.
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

    /// Neither the one in use nor the first can be removed.
    func canRemove(_ profile: ProfileInfo) -> Bool {
        !profile.active && profile.id != Shared.firstProfile
    }

    /// Deletes a profile: its folder (the vault, its pictures) and what was kept for it in the Keychain and the settings. Its
    /// copies in the sync account stay. Returns an error to show, or nil.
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

    /// What was kept for a removed profile in the Keychain and the settings.
    private func forgetKept(_ id: String) {
        Keys.forget(profile: id)
        SectionKeys.forget(profile: id)
        SyncKeys.forget(profile: id)
        Look.forget(profile: id)
        HomeTagFold.forget(profile: id)
        RenewalNotifications.forget(profile: id)
    }
}
