package dev.xacnio.keycove.ui.tools

import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.Session
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.lockSection
import uniffi.keycove_mobile.sectionLockDue
import uniffi.keycove_mobile.sectionState
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.spec.MGF1ParameterSpec
import java.security.spec.X509EncodedKeySpec
import javax.crypto.Cipher
import javax.crypto.spec.OAEPParameterSpec
import javax.crypto.spec.PSource

/**
 * The protected section's own lock on this phone: its key sealed for fingerprint unlock (a
 * Keystore RSA pair of its own, apart from the vault's, like [dev.xacnio.keycove.Keys]: sealing
 * needs no fingerprint, opening does, and new fingerprints kill it), and the timer that locks the
 * section again after a while.
 */
internal object SectionLock {
    private const val STORE = "AndroidKeyStore"
    /** The first profile's alias; the others' are named after it (Profiles.scoped). */
    const val ALIAS = "keycove.section.rsa"
    private const val RSA = "RSA/ECB/OAEPWithSHA-256AndMGF1Padding"
    private val OAEP = OAEPParameterSpec("SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT)

    private const val WANTED = "section_biometric"
    private const val SEALED = "section_biometric_sealed"
    private const val VAULT = "section_biometric_vault"
    private const val MINUTES = "section_lock_minutes"

    private fun prefs() = dev.xacnio.keycove.Profiles.vaultPrefs()

    private val alias get() = dev.xacnio.keycove.Profiles.scoped(ALIAS)

    private fun keyStore(): KeyStore = KeyStore.getInstance(STORE).apply { load(null) }

    // ---- Fingerprint ----

    /** The person turned fingerprint unlock on for the section (kept across a stale key). */
    var wanted: Boolean
        get() = prefs().getBoolean(WANTED, false)
        set(value) {
            prefs().edit().putBoolean(WANTED, value).apply()
            if (!value) clear()
        }

    /** Whether a sealed section key for this vault is waiting behind the fingerprint. */
    fun ready(vaultId: String?): Boolean = try {
        wanted && vaultId != null && prefs().getString(VAULT, null) == vaultId &&
            prefs().contains(SEALED) && keyStore().containsAlias(alias)
    } catch (_: Exception) {
        false
    }

    private fun pair() {
        if (keyStore().containsAlias(alias)) return
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(2048)
            .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_SHA1)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_RSA_OAEP)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        }
        val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, STORE)
        generator.initialize(spec.build())
        generator.generateKeyPair()
    }

    private fun privateCipher(): Cipher? = try {
        val private = keyStore().getKey(alias, null) as PrivateKey
        Cipher.getInstance(RSA).apply { init(Cipher.DECRYPT_MODE, private, OAEP) }
    } catch (_: KeyPermanentlyInvalidatedException) {
        null
    }

    /** Seals [key] with the public half, without asking; wipes [key]. */
    fun seal(key: ByteArray, vaultId: String) {
        try {
            if (keyStore().containsAlias(alias) && privateCipher() == null) keyStore().deleteEntry(alias)
            pair()
            val stored = keyStore().getCertificate(alias).publicKey
            val public = KeyFactory.getInstance(stored.algorithm).generatePublic(X509EncodedKeySpec(stored.encoded))
            val cipher = Cipher.getInstance(RSA).apply { init(Cipher.ENCRYPT_MODE, public, OAEP) }
            val sealed = Base64.encodeToString(cipher.doFinal(key), Base64.NO_WRAP)
            prefs().edit().putString(SEALED, sealed).putString(VAULT, vaultId).apply()
        } finally {
            key.fill(0)
        }
    }

    /** A cipher to open the section key with; null (and forgotten) when the fingerprints changed. */
    fun opener(): Cipher? {
        if (!prefs().contains(SEALED)) return null
        return try {
            privateCipher() ?: run {
                clear()
                null
            }
        } catch (_: Exception) {
            null
        }
    }

    fun open(cipher: Cipher): ByteArray = cipher.doFinal(Base64.decode(prefs().getString(SEALED, null), Base64.NO_WRAP))

    /** Forgets the sealed key (the wish to use the fingerprint stays). */
    fun clear() {
        prefs().edit().remove(SEALED).remove(VAULT).apply()
        try {
            keyStore().deleteEntry(alias)
        } catch (_: Exception) {
        }
    }

    /** Asks for a strong biometric to use [cipher]. [onFallback] gets null when dismissed. */
    fun prompt(
        activity: FragmentActivity,
        title: String,
        negative: String,
        lockedOut: String,
        cipher: Cipher,
        onFallback: (String?) -> Unit,
        onSuccess: (Cipher) -> Unit,
    ) {
        val callback = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                result.cryptoObject?.cipher?.let(onSuccess)
            }

            override fun onAuthenticationError(code: Int, message: CharSequence) {
                val dismissed = code == BiometricPrompt.ERROR_USER_CANCELED ||
                    code == BiometricPrompt.ERROR_NEGATIVE_BUTTON ||
                    code == BiometricPrompt.ERROR_CANCELED
                val locked = code == BiometricPrompt.ERROR_LOCKOUT || code == BiometricPrompt.ERROR_LOCKOUT_PERMANENT
                onFallback(
                    when {
                        dismissed -> null
                        locked -> lockedOut
                        else -> message.toString()
                    },
                )
            }
        }
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle(title)
            .setNegativeButtonText(negative)
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .build()
        BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
            .authenticate(info, BiometricPrompt.CryptoObject(cipher))
    }

    // ---- Locking again ----

    private val handler = Handler(Looper.getMainLooper())
    private val lockLater = Runnable { check() }

    /** When the open section was last used ([SystemClock.elapsedRealtime], deep sleep included). */
    private var lastUse = SystemClock.elapsedRealtime()

    private val _changes = MutableStateFlow(0)

    /** Goes up whenever the section was locked here, for screens showing its state. */
    val changes: StateFlow<Int> = _changes

    /** Minutes the open section stays open without use; 0 locks it only with the vault. The default and choices are the library's. */
    var minutes: Int
        get() = prefs().getInt(MINUTES, Session.defaults.sectionLockMinutes.toInt())
        set(value) {
            prefs().edit().putInt(MINUTES, value).apply()
            touch()
        }

    /** The section was used: its lock timer starts again. */
    fun touch() {
        lastUse = SystemClock.elapsedRealtime()
        handler.removeCallbacks(lockLater)
        val minutes = minutes
        if (minutes > 0) handler.postDelayed(lockLater, minutes * 60_000L)
    }

    /** Locks once unused for the chosen time (the library's rule); a timer late after deep sleep still counts the real time. */
    fun check() {
        handler.removeCallbacks(lockLater)
        val minutes = minutes
        if (minutes <= 0) return
        val unused = SystemClock.elapsedRealtime() - lastUse
        if (sectionLockDue(minutes.toUInt(), (unused / 1000).toULong())) {
            lockNow()
        } else {
            handler.postDelayed(lockLater, (minutes * 60_000L - unused).coerceAtLeast(1_000L))
        }
    }

    fun lockNow() {
        handler.removeCallbacks(lockLater)
        try {
            if (sectionState() == "open") {
                lockSection()
                Session.reload(quiet = true)
            }
        } catch (_: KeycoveException) {
            // The vault itself is locked: so is the section.
        }
        _changes.value++
    }
}
