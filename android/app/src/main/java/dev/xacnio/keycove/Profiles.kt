package dev.xacnio.keycove

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.ui.graphics.Color
import dev.xacnio.keycove.sync.CloudSync
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.ProfileInfo
import uniffi.keycove_mobile.activeProfile
import uniffi.keycove_mobile.addProfile
import uniffi.keycove_mobile.beginProfileSetup
import uniffi.keycove_mobile.cancelProfileSetup
import uniffi.keycove_mobile.noteProfileVault
import uniffi.keycove_mobile.profileSetupBack
import uniffi.keycove_mobile.removeProfile
import uniffi.keycove_mobile.renameProfile
import uniffi.keycove_mobile.setProfileColor
import uniffi.keycove_mobile.siblingVaults
import uniffi.keycove_mobile.switchProfile
import uniffi.keycove_mobile.vaultId
import java.io.File
import java.security.KeyStore
import java.util.Locale

/**
 * Profiles: separate vaults on this phone, switched like accounts (`keycove_core::profiles`).
 * The list lives in `profiles.json` in the data folder; the first profile's vault is the data
 * folder's own, so a phone from before profiles goes on untouched.
 *
 * What belongs to a vault follows the active profile: the library's folder (the vault, its
 * rollback marks and caches), the prefs in [vaultPrefs] (the sealed Secret Key, fingerprint
 * unlock, sync, the look, the protected section) and the Keystore aliases named by [scoped].
 * The first profile keeps the names it always had. App-wide (one for every profile): the
 * profile list, the theme, the lock and clipboard timings, autofill and bubble behaviour, the
 * list and generator choices.
 */
object Profiles {
    /** The first profile's id: its folder is the data folder itself. */
    const val FIRST = "default"

    private lateinit var app: Context

    /** The data folder, where the list is kept. */
    lateinit var root: String
        private set

    private val _list = MutableStateFlow<List<ProfileInfo>>(emptyList())
    val list: StateFlow<List<ProfileInfo>> = _list

    private val _active = MutableStateFlow<ProfileInfo?>(null)
    val active: StateFlow<ProfileInfo?> = _active

    /** A switch is waiting for the sync thread to finish with the vault being left. */
    private val _switching = MutableStateFlow(false)
    val switching: StateFlow<Boolean> = _switching

    /**
     * Where the active profile's first-run setup goes back to (the library's, kept in
     * `profiles.json`, so it survives the app being closed): the profile a new one was added
     * from, else the first other one; null with a single profile.
     */
    private val _setupBack = MutableStateFlow<ProfileInfo?>(null)
    val setupBack: StateFlow<ProfileInfo?> = _setupBack

    /** The library's folder for the active profile; call before anything else asks the library. */
    fun init(context: Context): String {
        app = context.applicationContext
        root = File(app.filesDir, "vault").apply { mkdirs() }.path
        read()
        return activeFolder()
    }

    private fun activeFolder(): String = _active.value?.folder ?: root

    /** Reads the list again (after any change to it). */
    fun read() {
        val all = uniffi.keycove_mobile.profiles(root)
        _list.value = all
        _active.value = all.firstOrNull { it.active } ?: activeProfile(root)
        _setupBack.value = runCatching { profileSetupBack(root) }.getOrNull()
        // The app icon's profile shortcuts (added, removed, renamed, recoloured).
        Shortcuts.profilesChanged(app)
    }

    val activeId: String get() = _active.value?.id ?: FIRST

    /** Whether there is more than one: only then do the screens show which one is open. */
    val several: Boolean get() = _list.value.size > 1

    /** [base] for the first profile (the names from before profiles), `base.<id>` for the others. */
    fun scoped(base: String, id: String = activeId): String = if (id == FIRST) base else "$base.$id"

    private val prefsById = HashMap<String, SharedPreferences>()

    /** The prefs of a vault: the app's own file for the first profile, one of its own for each other. */
    fun vaultPrefs(id: String = activeId): SharedPreferences =
        if (id == FIRST) Session.prefs() else prefsById.getOrPut(id) { app.getSharedPreferences(scoped("keycove", id), Context.MODE_PRIVATE) }

    /** A file of the profile's own (a picture): the first keeps today's place under the app's files. */
    fun file(name: String): File = if (activeId == FIRST) File(app.filesDir, name) else File(activeFolder(), name)

    /** The colour of a profile's badge. */
    fun colorOf(profile: ProfileInfo): Color = Color(0xFF000000.toInt() or profile.color.toInt())

    /** Notes the open vault's id in the list, so the other profiles' sync keeps it alongside. */
    fun noteVault() {
        val id = vaultId() ?: return
        if (_active.value?.vaultId == id) return
        noteProfileVault(root, activeId, id)
        read()
    }

    /** The vaults of the other profiles, which sync keeps alongside this one in a shared account. */
    fun siblings(): List<String> = runCatching { siblingVaults(root, activeId) }.getOrDefault(emptyList())

    /**
     * Leaves the open vault and opens [id]'s: locks (sending this phone's last changes the way a
     * lock does), waits for the sync thread to be done with it, then points the library at the
     * profile's folder and shows its unlock screen (or the setup when it has no vault yet).
     */
    fun switchTo(id: String, onDone: (String?) -> Unit = {}) {
        if (id == activeId || _switching.value) return onDone(null)
        _switching.value = true
        Session.lock()
        CloudSync.afterPending {
            val error = try {
                val next = switchProfile(root, id)
                uniffi.keycove_mobile.start(next.folder, Locale.getDefault().language)
                read()
                Session.profileChanged()
                null
            } catch (failed: KeycoveException) {
                failed.message.orEmpty()
            }
            _switching.value = false
            onDone(error)
        }
    }

    /**
     * Adds a profile named [name] and switches to it, so its setup runs; [cancelSetup] brings the
     * person back. [onDone] gets an error, or null.
     */
    fun add(name: String, onDone: (String?) -> Unit) {
        val made = try {
            addProfile(root, name).also { beginProfileSetup(root, it.id) }
        } catch (failed: KeycoveException) {
            return onDone(failed.message.orEmpty())
        }
        read()
        switchTo(made.id, onDone)
    }

    /**
     * The setup given up: back to [setupBack]. The library removes the profile left behind when
     * it was added for this setup, is not the first and still has no vault (one made during this
     * setup, as the Secret Key step comes after the vault exists, is kept).
     */
    fun cancelSetup(onDone: (String?) -> Unit = {}) {
        if (_switching.value || _setupBack.value == null) return onDone(null)
        // Asked while still in it.
        val hasVault = uniffi.keycove_mobile.hasVault()
        _switching.value = true
        Session.lock()
        CloudSync.afterPending {
            val error = try {
                val cancelled = cancelProfileSetup(root, hasVault)
                uniffi.keycove_mobile.start(cancelled.open.folder, Locale.getDefault().language)
                read()
                cancelled.removed?.let { forget(it) }
                Session.profileChanged()
                null
            } catch (failed: KeycoveException) {
                failed.message.orEmpty()
            }
            _switching.value = false
            onDone(error)
        }
    }

    fun rename(id: String, name: String): String? = change { renameProfile(root, id, name) }

    fun setColor(id: String, color: UInt): String? = change { setProfileColor(root, id, color) }

    /** Removes a profile (not the active one, nor the first) and what of it the phone keeps outside its folder. */
    fun remove(id: String, onDone: (String?) -> Unit) {
        val error = change { removeProfile(root, id) }
        if (error == null) forget(id)
        onDone(error)
    }

    private fun change(block: () -> Unit): String? = try {
        block()
        read()
        null
    } catch (failed: KeycoveException) {
        failed.message.orEmpty()
    }

    /** A removed profile's prefs and Keystore keys (its folder the library deleted). */
    private fun forget(id: String) {
        if (id == FIRST) return
        prefsById.remove(id)
        Shortcuts.profileRemoved(app, id)
        Renewals.forget(id)
        for (name in listOf(scoped("keycove", id), scoped(dev.xacnio.keycove.sync.GoogleAuth.PREFS, id))) {
            runCatching { app.deleteSharedPreferences(name) }
        }
        runCatching {
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            for (alias in Keys.ALIASES + dev.xacnio.keycove.ui.tools.SectionLock.ALIAS + dev.xacnio.keycove.autofill.NeverSave.ALIAS +
                dev.xacnio.keycove.autofill.LoginHints.ALIAS + dev.xacnio.keycove.autofill.ExcludedApps.ALIAS
            ) {
                val scopedAlias = scoped(alias, id)
                if (store.containsAlias(scopedAlias)) store.deleteEntry(scopedAlias)
            }
        }
    }
}
