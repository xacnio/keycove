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
 * The apps Keycove stays out of, each part on its own ([Part]): no offer to save a new login
 * there (updates are still offered, as on a never-save site), no floating button, no autofill
 * suggestions. The vault keeps the list, encrypted and synced with the items, merged app by app.
 *
 * The checks must work while the vault is locked, so, as [NeverSave] and [LoginHints] do, the
 * profile's plain prefs keep hints: an HMAC of each excluded part (`save:com.example.app`) under a
 * key that only the Android Keystore's key for this profile can make and that never leaves this
 * phone. A copy of the prefs alone can't be tested against guesses.
 */
object ExcludedApps {
    /** What Keycove can stay out of in an app; [key] is how its hint is spelled. */
    enum class Part(val key: String) { Save("save"), Bubble("bubble"), Fill("fill") }

    private const val HINTS = "excluded_apps_keyed"

    /** The Keystore alias of the hint key; other profiles' are named after it (Profiles.scoped). */
    const val ALIAS = "keycove.excluded_apps.hmac"

    /** The vault's list, for the settings page; read again by [refresh] and after a change. */
    var apps by mutableStateOf<List<ExcludedAppInfo>>(emptyList())
        private set

    /** The hints as last read, and what was looked up in them, so a check is a map lookup. */
    private var seen: String? = null
    private var seenProfile: String? = null
    private var hintSet: Set<String> = emptySet()
    private val answers = HashMap<String, Boolean>()

    /** Per profile: the key the hints are made with, made once by the Keystore's key. */
    private val subKeys = HashMap<String, SecretKeySpec>()

    /** After unlocking, after the vault changed (a sync merged another device's list) and after a change here. */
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

    /**
     * Sets what Keycove stays out of in [packageName]; all three false takes it off the list.
     * Needs the vault unlocked. Returns whether anything changed.
     */
    fun set(packageName: String, save: Boolean, bubble: Boolean, fill: Boolean): Boolean {
        if (packageName.isBlank()) return false
        val changed = runCatching { setExcludedApp(packageName, save, bubble, fill) }.getOrDefault(false)
        if (!changed) return false
        refresh()
        CloudSync.soon()
        return true
    }

    /** Adds [part] to what Keycove stays out of in [packageName] (the rest as it was). Needs the vault unlocked. */
    fun exclude(packageName: String, part: Part): Boolean {
        val had = runCatching { excludedApps() }.getOrNull()?.firstOrNull { it.`package` == packageName.lowercase(Locale.ROOT) }
        return set(
            packageName,
            save = part == Part.Save || had?.save == true,
            bubble = part == Part.Bubble || had?.bubble == true,
            fill = part == Part.Fill || had?.fill == true,
        )
    }

    /** Whether Keycove stays out of [part] in [packageName], by the hints (works while locked). */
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

    /** The vault left this phone: its hints go (the profile's key stays for the next one). */
    fun clear() {
        Profiles.vaultPrefs().edit().remove(HINTS).apply()
        apps = emptyList()
    }

    private fun ExcludedAppInfo.packageName(): String = `package`

    /** The keyed hash of [part] in [packageName] (lowercase), hex. */
    private fun hint(profile: String, part: Part, packageName: String): String {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(subKey(profile))
        val bytes = mac.doFinal((part.key + ":" + packageName.trim().lowercase(Locale.ROOT)).toByteArray())
        return bytes.joinToString("") { "%02x".format(it) }
    }

    /**
     * The key the hints are made with: the Keystore's key (which never leaves it) over a fixed
     * label, once per profile and process, so a check costs no Keystore call.
     */
    private fun subKey(profile: String): SecretKeySpec = synchronized(subKeys) {
        subKeys.getOrPut(profile) {
            val mac = Mac.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256)
            mac.init(key(profile))
            SecretKeySpec(mac.doFinal("keycove excluded apps".toByteArray()), "HmacSHA256")
        }
    }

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
