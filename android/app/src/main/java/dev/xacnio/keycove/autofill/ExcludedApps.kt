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
import java.util.Locale
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey
import javax.crypto.spec.SecretKeySpec
import uniffi.keycove_mobile.ExcludedAppInfo
import uniffi.keycove_mobile.excludedApps
import uniffi.keycove_mobile.setExcludedApp

/**
 * Apps Keycove stays out of, per [Part]. The list lives in the vault; locked checks use hints:
 * HMACs of `part:package` in plain prefs, keyed by a non-exportable Keystore key, so a prefs copy
 * can't be tested against guesses.
 */
object ExcludedApps {
    /** [key] is the hint's spelling. */
    enum class Part(val key: String) { Save("save"), Bubble("bubble"), Fill("fill") }

    private const val HINTS = "excluded_apps_keyed"

    /** Other profiles derive theirs (Profiles.scoped). */
    const val ALIAS = "keycove.excluded_apps.hmac"

    var apps by mutableStateOf<List<ExcludedAppInfo>>(emptyList())
        private set

    /** Cached so a check is a map lookup. */
    private var seen: String? = null
    private var seenProfile: String? = null
    private var hintSet: Set<String> = emptySet()
    private val answers = HashMap<String, Boolean>()

    private val subKeys = HashMap<String, SecretKeySpec>()

    /** After unlocking, after a sync merge, and after a local change. */
    fun refresh() {
        val list = runCatching { excludedApps() }.getOrNull() ?: return
        apps = list
        runCatching {
            val profile = Profiles.activeId
            val hints = list.flatMap { app ->
                listOfNotNull(
                    Part.Save.takeIf { app.save },
                    Part.Bubble.takeIf { app.bubble },
                    Part.Fill.takeIf { app.fill },
                ).map { part -> hint(profile, part, app.packageName()) }
            }
            Profiles.vaultPrefs().edit().putString(HINTS, hints.joinToString(",")).apply()
        }
    }

    /** All false removes it. Needs the vault unlocked. Returns whether anything changed. */
    fun set(packageName: String, save: Boolean, bubble: Boolean, fill: Boolean): Boolean {
        if (packageName.isBlank()) return false
        val changed = runCatching { setExcludedApp(packageName, save, bubble, fill) }.getOrDefault(false)
        if (!changed) return false
        refresh()
        CloudSync.soon()
        return true
    }

    /** Needs the vault unlocked. */
    fun exclude(packageName: String, part: Part): Boolean {
        val had = runCatching { excludedApps() }.getOrNull()?.firstOrNull { it.`package` == packageName.lowercase(Locale.ROOT) }
        return set(
            packageName,
            save = part == Part.Save || had?.save == true,
            bubble = part == Part.Bubble || had?.bubble == true,
            fill = part == Part.Fill || had?.fill == true,
        )
    }

    /** By the hints, so it works while locked. */
    fun isExcluded(packageName: String?, part: Part): Boolean {
        if (packageName.isNullOrBlank()) return false
        val profile = Profiles.activeId
        val stored = Profiles.vaultPrefs().getString(HINTS, "").orEmpty()
        if (stored.isEmpty()) return false
        synchronized(this) {
            if (stored != seen || profile != seenProfile) {
                seen = stored
                seenProfile = profile
                hintSet = stored.split(",").filter { it.isNotEmpty() }.toSet()
                answers.clear()
            }
            val asked = part.key + ":" + packageName.trim().lowercase(Locale.ROOT)
            answers[asked]?.let { return it }
            val found = runCatching { hint(profile, part, packageName) in hintSet }.getOrDefault(false)
            answers[asked] = found
            return found
        }
    }

    /** The profile's key stays for the next vault. */
    fun clear() {
        Profiles.vaultPrefs().edit().remove(HINTS).apply()
        apps = emptyList()
    }

    private fun ExcludedAppInfo.packageName(): String = `package`

    /** Hex HMAC; package lowercased. */
    private fun hint(profile: String, part: Part, packageName: String): String {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(subKey(profile))
        val bytes = mac.doFinal((part.key + ":" + packageName.trim().lowercase(Locale.ROOT)).toByteArray())
        return bytes.joinToString("") { "%02x".format(it) }
    }

    /** Keystore HMAC over a fixed label, cached per profile so a check costs no Keystore call. */
    private fun subKey(profile: String): SecretKeySpec = synchronized(subKeys) {
        subKeys.getOrPut(profile) {
            val mac = Mac.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256)
            mac.init(key(profile))
            SecretKeySpec(mac.doFinal("keycove excluded apps".toByteArray()), "HmacSHA256")
        }
    }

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
