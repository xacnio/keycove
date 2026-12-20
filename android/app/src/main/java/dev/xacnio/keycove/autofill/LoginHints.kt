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
 * Where the vault has a login or a one-time code, for while it is locked: autofill then offers
 * "Unlock Keycove" only where unlocking can find something, not on every sign-in form.
 *
 * As [NeverSave]'s hints: the library names every place an item could match (`login_place_keys`:
 * `site:…`, `app:…`, words of package names), the profile's plain prefs keep an HMAC of each
 * under a key in the Android Keystore that never leaves this phone, and a fill request looks up
 * its own places (`place_keys_of`). The library's keys are broader than its matching, never
 * narrower, so a place with a match is always hinted.
 */
object LoginHints {
    private const val HINTS = "login_places_keyed"
    /** An HMAC of the whole key list the hints were made from: unchanged, nothing is redone. */
    private const val DIGEST = "login_places_digest"

    /** The Keystore alias of the hint key; other profiles' are named after it (Profiles.scoped). */
    const val ALIAS = "keycove.login_places.hmac"

    private val worker = Executors.newSingleThreadExecutor { Thread(it, "keycove-login-hints").apply { isDaemon = true } }
    private val pending = AtomicBoolean(false)

    /** The profile (and its prefs) the waiting refresh is for: the last one asked. */
    @Volatile private var next: Pair<String, SharedPreferences>? = null

    /**
     * After unlocking and after the vault changed (an item added, edited, moved, trashed or
     * restored; a sync merged): the hints again, off the main thread, merged with any refresh
     * still waiting. Locked meanwhile, the old hints stay. On the main thread.
     */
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
        // Another profile opened meanwhile: its own refresh follows.
        if (Profiles.activeId != profile) return
        val mac = mac(profile)
        val digest = hex(mac.doFinal(keys.joinToString("\n").toByteArray()))
        if (prefs.contains(HINTS) && prefs.getString(DIGEST, null) == digest) return
        val hints = keys.map { hex(mac.doFinal(it.toByteArray())) }
        if (Profiles.activeId != profile) return
        prefs.edit().putString(HINTS, hints.joinToString(",")).putString(DIGEST, digest).apply()
    }

    /**
     * Whether the vault may have a login or code for [pages] or the app [packageName], by the
     * hints (works while locked); null when this profile has none yet (not unlocked since), so
     * the caller does as before.
     */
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

    /** The vault left this phone: its hints go (the profile's key stays for the next one). */
    fun clear() {
        Profiles.vaultPrefs().edit().remove(HINTS).remove(DIGEST).apply()
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    private fun mac(profile: String): Mac = Mac.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256).apply { init(key(profile)) }

    /** The profile's hint key, made on first use; usable without the person (no auth). */
    private fun key(profile: String): SecretKey {
        val alias = Profiles.scoped(ALIAS, profile)
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore")
        generator.init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN).build())
        return generator.generateKey()
    }
}
