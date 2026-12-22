// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
import uniffi.keycove_mobile.isUnlocked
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
 * Separate vaults on this phone (`keycove_core::profiles`). The first profile uses the data folder
 * and the original pref/Keystore names, so pre-profile installs work unchanged.
 */
object Profiles {
    /** Its folder is the data folder itself. */
    const val FIRST = "default"

    private lateinit var app: Context

    lateinit var root: String
        private set

    private val _list = MutableStateFlow<List<ProfileInfo>>(emptyList())
    val list: StateFlow<List<ProfileInfo>> = _list

    private val _active = MutableStateFlow<ProfileInfo?>(null)
    val active: StateFlow<ProfileInfo?> = _active

    /** Waiting for the sync thread to release the vault being left. */
    private val _switching = MutableStateFlow(false)
    val switching: StateFlow<Boolean> = _switching

    /** Kept in `profiles.json` by the library; null with a single profile. */
    private val _setupBack = MutableStateFlow<ProfileInfo?>(null)
    val setupBack: StateFlow<ProfileInfo?> = _setupBack

    /** Call before anything else uses the library. */
    fun init(context: Context): String {
        app = context.applicationContext
        root = File(app.filesDir, "vault").apply { mkdirs() }.path
        read()
        return activeFolder()
    }

    private fun activeFolder(): String = _active.value?.folder ?: root

    /** [StoreDemo] only: one unnamed profile, so nothing reads or notes the real list. */
    fun enterStoreDemo() {
        if (!BuildConfig.DEBUG) return
        _list.value = emptyList()
        _active.value = null
        _setupBack.value = null
    }

    fun read() {
        val all = uniffi.keycove_mobile.profiles(root)
        _list.value = all
        _active.value = all.firstOrNull { it.active } ?: activeProfile(root)
        _setupBack.value = runCatching { profileSetupBack(root) }.getOrNull()
        Shortcuts.profilesChanged(app)
    }

    val activeId: String get() = _active.value?.id ?: FIRST

    val several: Boolean get() = _list.value.size > 1

    /** [base] for the first profile (pre-profile names), `base.<id>` for others. */
    fun scoped(base: String, id: String = activeId): String = if (id == FIRST) base else "$base.$id"

    private val prefsById = HashMap<String, SharedPreferences>()

    fun vaultPrefs(id: String = activeId): SharedPreferences =
        if (id == FIRST) Session.prefs() else prefsById.getOrPut(id) { app.getSharedPreferences(scoped("keycove", id), Context.MODE_PRIVATE) }

    fun file(name: String): File = if (activeId == FIRST) File(app.filesDir, name) else File(activeFolder(), name)

    fun colorOf(profile: ProfileInfo): Color = Color(0xFF000000.toInt() or profile.color.toInt())

    /** Lets the other profiles' sync keep this vault alongside. */
    fun noteVault() {
        if (StoreDemo.active) return
        val id = vaultId() ?: return
        if (_active.value?.vaultId == id) return
        noteProfileVault(root, activeId, id)
        read()
    }

    fun siblings(): List<String> = runCatching { siblingVaults(root, activeId) }.getOrDefault(emptyList())

    /** Locks (pushing last changes), waits for the sync thread, then repoints the library. */
    fun switchTo(id: String, onDone: (String?) -> Unit = {}) {
        if (id == activeId || _switching.value) return onDone(null)
        _switching.value = true
        Session.lock()
        CloudSync.afterPending {
            val error = try {
                // Unlocked again while the sync thread finished?
                if (isUnlocked()) Session.lock()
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

    /** [onDone] gets an error, or null. */
    fun add(name: String, onDone: (String?) -> Unit) {
        val made = try {
            addProfile(root, name).also { beginProfileSetup(root, it.id) }
        } catch (failed: KeycoveException) {
            return onDone(failed.message.orEmpty())
        }
        read()
        switchTo(made.id, onDone)
    }

    /** The library removes the abandoned profile if it is not the first and still has no vault. */
    fun cancelSetup(onDone: (String?) -> Unit = {}) {
        if (_switching.value || _setupBack.value == null) return onDone(null)
        // Before leaving it.
        val hasVault = uniffi.keycove_mobile.hasVault()
        _switching.value = true
        Session.lock()
        CloudSync.afterPending {
            val error = try {
                if (isUnlocked()) Session.lock()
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

    /** Not the active one nor the first. */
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

    /** Prefs and Keystore keys; the library deletes the folder. */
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
