// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
 * Sites where autofill never offers to save a new login (updates still are). The list lives in the
 * vault. Locked checks use HMACs keyed by a Keystore key, so a prefs copy can't be tested against
 * guesses ("is google.com on it?") as a plain hash could.
 */
object NeverSave {
    /** Legacy plain-prefs list, migrated into the vault once. */
    private const val OLD_LIST = "look_never_save"
    /** Legacy plain-hash hints: dropped. */
    private const val OLD_HINTS = "never_save_hints"
    private const val HINTS = "never_save_keyed"

    /** Other profiles derive theirs (Profiles.scoped). */
    const val ALIAS = "keycove.never_save.hmac"

    var sites by mutableStateOf<List<String>>(emptyList())
        private set

    /** Migrates a prefs list into the vault once, then reads the list and refreshes the hints. */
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

    fun set(siteOrUrl: String, on: Boolean) {
        if (siteOrUrl.isBlank()) return
        val changed = runCatching { setNeverSaveSite(siteOrUrl, on) }.getOrDefault(false)
        if (!changed) return
        refresh()
        CloudSync.soon()
    }

    /** Works while locked. Only for what can't wait for the vault. */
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

    /** Hex HMAC of [site] as [neverSaveList] / [neverSaveSiteOf] name it. */
    private fun hint(site: String): String {
        val mac = Mac.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256)
        mac.init(key())
        return mac.doFinal(site.toByteArray()).joinToString("") { "%02x".format(it) }
    }

    /** No user auth required. */
    private fun key(): SecretKey {
        val alias = Profiles.scoped(ALIAS)
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore")
        generator.init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN).build())
        return generator.generateKey()
    }
}
