package dev.xacnio.keycove.autofill

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.xacnio.keycove.Profiles
import dev.xacnio.keycove.sync.CloudSync
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey
import uniffi.keycove_mobile.importNeverSave
import uniffi.keycove_mobile.neverSaveList
import uniffi.keycove_mobile.neverSaveSiteOf
import uniffi.keycove_mobile.setNeverSaveSite

/**
 * The sites where autofill never offers to save a NEW login (updates are still offered): the
 * vault keeps the list, encrypted and synced with the items, merged site by site across devices.
 *
 * While the vault is locked the list can't be read; for that one check (not asking to unlock just
 * to save on such a site) the profile's plain prefs keep hints: an HMAC of each site under a key
 * that lives in the Android Keystore and never leaves this phone. A copy of the prefs alone can't
 * be tested against guesses ("is google.com on it?"), unlike a plain hash of a domain.
 */
object NeverSave {
    /** The list as plain prefs kept it before the vault did (moved in once, then deleted). */
    private const val OLD_LIST = "look_never_save"
    /** Hints written under the older scheme (a plain hash with the vault's id): dropped. */
    private const val OLD_HINTS = "never_save_hints"
    private const val HINTS = "never_save_keyed"

    /** The Keystore alias of the hint key; other profiles' are named after it (Profiles.scoped). */
    const val ALIAS = "keycove.never_save.hmac"

    /** The vault's list, for the settings page; read again by [refresh] and after a change. */
    var sites by mutableStateOf<List<String>>(emptyList())
        private set

    /**
     * After unlocking and after the vault changed (a sync merged another device's list): moves a
     * list the prefs still hold into the vault once, then reads the list and refreshes the hints.
     */
    fun refresh() {
        val prefs = Profiles.vaultPrefs()
        if (prefs.contains(OLD_LIST)) {
            val old = prefs.getString(OLD_LIST, "").orEmpty().split(",").filter { it.isNotBlank() }
            val moved = runCatching { if (old.isNotEmpty() && importNeverSave(old)) CloudSync.soon() }.isSuccess
            if (moved) prefs.edit().remove(OLD_LIST).apply()
        }
        val list = runCatching { neverSaveList() }
        sites = list.getOrDefault(sites)
        list.mapCatching { found -> found.map(::hint) }.onSuccess { hints ->
            prefs.edit().putString(HINTS, hints.joinToString(",")).remove(OLD_HINTS).apply()
        }
    }

    /** "Never ask on this site" ([on]) or "Ask again": the site of [siteOrUrl]. */
    fun set(siteOrUrl: String, on: Boolean) {
        if (siteOrUrl.isBlank()) return
        val changed = runCatching { setNeverSaveSite(siteOrUrl, on) }.getOrDefault(false)
        if (!changed) return
        refresh()
        CloudSync.soon()
    }

    /**
     * Whether any of [pages] is on the list, by the hints (works while locked). Only for what
     * can't wait for the vault: asking the system to offer saving, and asking to unlock for it.
     */
    fun hinted(pages: List<String>): Boolean {
        val hints = Profiles.vaultPrefs().getString(HINTS, "").orEmpty().split(",").filter { it.isNotEmpty() }.toSet()
        if (hints.isEmpty()) return false
        return pages.any { page ->
            runCatching {
                val site = neverSaveSiteOf(page)
                site.isNotEmpty() && hint(site) in hints
            }.getOrDefault(false)
        }
    }

    /** The keyed hash of [site] (as [neverSaveList] / [neverSaveSiteOf] name it), hex. */
    private fun hint(site: String): String {
        val mac = Mac.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256)
        mac.init(key())
        return mac.doFinal(site.toByteArray()).joinToString("") { "%02x".format(it) }
    }

    /** The active profile's hint key, made on first use; usable without the person (no auth). */
    private fun key(): SecretKey {
        val alias = Profiles.scoped(ALIAS)
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore")
        generator.init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN).build())
        return generator.generateKey()
    }
}
