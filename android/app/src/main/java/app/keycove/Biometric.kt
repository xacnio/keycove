package app.keycove

import android.content.Context
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.unlockWithKey
import uniffi.keycove_mobile.vaultId
import uniffi.keycove_mobile.vaultKey
import javax.crypto.Cipher

/** Fingerprint and face unlock, with the vault key sealed by a biometric-bound Keystore key. */
object Biometric {
    fun available(context: Context): Boolean =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    /** Whether the lock screen can offer it for this vault. */
    fun canUnlock(context: Context): Boolean = available(context) && Keys.hasBiometric(vaultId())

    fun unlock(activity: FragmentActivity, onUnlocked: () -> Unit, onError: (String) -> Unit) {
        val cipher = Keys.biometricOpener()
        if (cipher == null) {
            onError(activity.getString(R.string.biometric_changed))
            return
        }
        prompt(activity, activity.getString(R.string.unlock_keycove), cipher, onError) { ready ->
            try {
                unlockWithKey(Keys.openBiometric(ready))
                Session.refresh()
                onUnlocked()
            } catch (failed: KeycoveException) {
                Keys.clearBiometric()
                onError(failed.message ?: "")
            } catch (failed: Exception) {
                onError(activity.getString(R.string.biometric_changed))
            }
        }
    }

    /** Seals the open vault's key for fingerprint unlock, after one check. */
    fun enable(activity: FragmentActivity, onEnabled: () -> Unit, onError: (String) -> Unit) {
        val cipher = try {
            Keys.biometricSealer()
        } catch (failed: Exception) {
            null
        }
        val id = vaultId()
        if (cipher == null || id == null) {
            onError(activity.getString(R.string.biometric_unavailable))
            return
        }
        prompt(activity, activity.getString(R.string.enable_biometric), cipher, onError) { ready ->
            try {
                Keys.storeBiometric(ready, vaultKey(), id)
                onEnabled()
            } catch (failed: Exception) {
                onError(activity.getString(R.string.biometric_unavailable))
            }
        }
    }

    private fun prompt(
        activity: FragmentActivity,
        title: String,
        cipher: Cipher,
        onError: (String) -> Unit,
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
                if (!dismissed) onError(message.toString())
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
