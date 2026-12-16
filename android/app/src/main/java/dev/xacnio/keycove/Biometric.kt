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
 * Fingerprint and face unlock. Always on where the phone has a strong biometric: the vault key
 * is sealed silently after each master password unlock, and the lock screens prompt at once.
 */
object Biometric {
    fun available(context: Context): Boolean =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    /** Whether the lock screen can offer it for this vault. */
    fun canUnlock(context: Context): Boolean = available(context) && Keys.hasBiometric(vaultId())

    /** Sets fingerprint unlock up for the open vault, if the phone can and it is not yet. */
    fun enroll(context: Context) {
        if (!isUnlocked() || !available(context)) return
        val id = vaultId() ?: return
        if (Keys.hasBiometric(id)) return
        Thread {
            try {
                if (isUnlocked() && !Keys.hasBiometric(id)) Keys.sealBiometric(vaultKey(), id)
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
