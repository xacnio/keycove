package dev.xacnio.keycove

import android.content.Context
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.unlockWithKey
import uniffi.keycove_mobile.vaultId
import uniffi.keycove_mobile.vaultKey
import javax.crypto.Cipher

/**
 * Fingerprint and face unlock. On by default where the phone has a strong biometric: the vault
 * key is sealed silently after each master password unlock, and the lock screens prompt at once.
 * Settings can switch it off, for the open profile (as the iPhone's `Biometric.enabled`).
 */
object Biometric {
    /** In the profile's own prefs, next to its seal: each profile chooses for itself. */
    private const val ENABLED = "biometric_unlock_enabled"

    fun available(context: Context): Boolean =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    /** The person's choice in Settings for the open profile; on until switched off. */
    val enabled: Boolean get() = Profiles.vaultPrefs().getBoolean(ENABLED, true)

    /**
     * Switches fingerprint unlock on or off for the open profile. Off deletes the sealed vault key
     * and its Keystore pair, so only the master password opens the vault and nothing is sealed
     * again after it; on seals the key right away when the vault is open (else at the next unlock).
     */
    fun setEnabled(context: Context, on: Boolean) {
        Profiles.vaultPrefs().edit().putBoolean(ENABLED, on).apply()
        if (on) enroll(context) else Keys.clearBiometric()
    }

    /** Whether the lock screen can offer it for this vault. */
    fun canUnlock(context: Context): Boolean = enabled && available(context) && Keys.hasBiometric(vaultId())

    /** Sets fingerprint unlock up for the open vault, if switched on, the phone can and it is not yet. */
    fun enroll(context: Context) {
        if (!enabled || !isUnlocked() || !available(context)) return
        val id = vaultId() ?: return
        if (Keys.hasBiometric(id)) return
        Thread {
            try {
                if (enabled && isUnlocked() && !Keys.hasBiometric(id)) {
                    Keys.sealBiometric(vaultKey(), id)
                    // Switched off while it was being sealed: nothing may stay behind.
                    if (!enabled) Keys.clearBiometric()
                }
            } catch (_: Exception) {
                // Stays on the master password; the next unlock tries again.
            }
        }.start()
    }

    /**
     * Prompts and unlocks. [onFallback] runs when the person turns to the master password: with
     * null after "use password" or cancel, with a message after an error (too many tries, the
     * fingerprints changed).
     */
    fun unlock(activity: FragmentActivity, onUnlocked: () -> Unit, onFallback: (String?) -> Unit) {
        val cipher = Keys.biometricOpener()
        if (cipher == null) {
            onFallback(activity.getString(R.string.biometric_changed))
            return
        }
        prompt(activity, activity.getString(R.string.unlock_keycove), cipher, onFallback) { ready ->
            try {
                unlockWithKey(Keys.openBiometric(ready))
                Session.refresh()
                onUnlocked()
            } catch (failed: KeycoveException) {
                Keys.clearBiometric()
                onFallback(failed.message ?: "")
            } catch (failed: Exception) {
                Keys.clearBiometric()
                onFallback(activity.getString(R.string.biometric_changed))
            }
        }
    }

    /**
     * Confirms a sensitive change while the vault is open: the fingerprint has to open the sealed
     * vault key, so only the enrolled person passes. [onPassword] runs when the master password
     * has to do instead (no fingerprint for this vault, fingerprints changed, "use password", too
     * many tries: with a message for the last two), [onCancel] when the prompt is dismissed.
     */
    fun confirm(
        activity: FragmentActivity,
        title: String,
        onConfirmed: () -> Unit,
        onPassword: (String?) -> Unit,
        onCancel: () -> Unit,
    ) {
        val cipher = if (canUnlock(activity)) Keys.biometricOpener() else null
        if (cipher == null) return onPassword(null)
        val callback = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                val ready = result.cryptoObject?.cipher ?: return onPassword(null)
                try {
                    Keys.openBiometric(ready).fill(0)
                } catch (_: Exception) {
                    return onPassword(activity.getString(R.string.biometric_changed))
                }
                onConfirmed()
            }

            override fun onAuthenticationError(code: Int, message: CharSequence) {
                when (code) {
                    BiometricPrompt.ERROR_NEGATIVE_BUTTON -> onPassword(null)
                    BiometricPrompt.ERROR_USER_CANCELED, BiometricPrompt.ERROR_CANCELED -> onCancel()
                    BiometricPrompt.ERROR_LOCKOUT, BiometricPrompt.ERROR_LOCKOUT_PERMANENT ->
                        onPassword(activity.getString(R.string.biometric_lockout))
                    else -> onPassword(message.toString())
                }
            }
        }
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle(title)
            .setNegativeButtonText(activity.getString(R.string.use_password))
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .build()
        BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
            .authenticate(info, BiometricPrompt.CryptoObject(cipher))
    }

    private fun prompt(
        activity: FragmentActivity,
        title: String,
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
                val lockedOut = code == BiometricPrompt.ERROR_LOCKOUT || code == BiometricPrompt.ERROR_LOCKOUT_PERMANENT
                onFallback(
                    when {
                        dismissed -> null
                        lockedOut -> activity.getString(R.string.biometric_lockout)
                        else -> message.toString()
                    },
                )
            }
        }
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle(title)
            .setNegativeButtonText(activity.getString(R.string.use_password))
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .build()
        BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
            .authenticate(info, BiometricPrompt.CryptoObject(cipher))
    }
}
