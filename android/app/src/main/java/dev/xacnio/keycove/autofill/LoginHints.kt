// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import dev.xacnio.keycove.Profiles
import java.security.KeyStore
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey
import uniffi.keycove_mobile.loginPlaceKeys
import uniffi.keycove_mobile.placeKeysOf

/**
 * Where the vault has logins, for while it is locked, so "Unlock Keycove" shows only where useful.
 * HMACs of `login_place_keys` in plain prefs, keyed in the Keystore. The keys are broader than the
 * matching, never narrower, so a place with a match is always hinted.
 */
object LoginHints {
    private const val HINTS = "login_places_keyed"
    /** HMAC of the full key list: unchanged means nothing to redo. */
    private const val DIGEST = "login_places_digest"

    /** Other profiles derive theirs (Profiles.scoped). */
    const val ALIAS = "keycove.login_places.hmac"

    private val worker = Executors.newSingleThreadExecutor { Thread(it, "keycove-login-hints").apply { isDaemon = true } }
    private val pending = AtomicBoolean(false)

    /** Last profile asked; coalesces pending refreshes. */
    @Volatile private var next: Pair<String, SharedPreferences>? = null

    /** Call on main; runs off it, coalesced. Locked meanwhile, the old hints stay. */
    fun refresh() {
        next = Profiles.activeId to Profiles.vaultPrefs()
        if (!pending.compareAndSet(false, true)) return
        worker.execute {
            pending.set(false)
            val (profile, prefs) = next ?: return@execute
            runCatching { write(profile, prefs) }
        }
    }

    private fun write(profile: String, prefs: SharedPreferences) {
        val keys = loginPlaceKeys()
        // Another profile opened meanwhile; its own refresh follows.
        if (Profiles.activeId != profile) return
        val mac = mac(profile)
        val digest = hex(mac.doFinal(keys.joinToString("\n").toByteArray()))
        if (prefs.contains(HINTS) && prefs.getString(DIGEST, null) == digest) return
        val hints = keys.map { hex(mac.doFinal(it.toByteArray())) }
        if (Profiles.activeId != profile) return
        prefs.edit().putString(HINTS, hints.joinToString(",")).putString(DIGEST, digest).apply()
    }

    /** Works while locked; null when this profile has no hints yet. */
    fun hinted(pages: List<String>, packageName: String?): Boolean? {
        val prefs = Profiles.vaultPrefs()
        val stored = prefs.getString(HINTS, null) ?: return null
        val hints = stored.split(",").filter { it.isNotEmpty() }.toSet()
        if (hints.isEmpty()) return false
        return runCatching {
            val mac = mac(Profiles.activeId)
            placeKeysOf(pages, packageName).any { hex(mac.doFinal(it.toByteArray())) in hints }
        }.getOrNull()
    }

    /** [text] under the same key; null when the Keystore fails. */
    fun digest(text: String): String? = runCatching { hex(mac(Profiles.activeId).doFinal(text.toByteArray())) }.getOrNull()

    /** The profile's key stays for the next vault. */
    fun clear() {
        Profiles.vaultPrefs().edit().remove(HINTS).remove(DIGEST).apply()
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    private fun mac(profile: String): Mac = Mac.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256).apply { init(key(profile)) }

    /** No user auth required. */
    private fun key(profile: String): SecretKey {
        val alias = Profiles.scoped(ALIAS, profile)
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore")
        generator.init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN).build())
        return generator.generateKey()
    }
}
