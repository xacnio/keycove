// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Fingerprint/face unlock, per profile. On by default where a strong biometric exists. The vault key
 * is sealed only right after the master password was given: anyone who knows the phone's PIN can add
 * a finger, which must not be enough to open the vault.
 */
object Biometric {
    private const val ENABLED = "biometric_unlock_enabled"

    fun available(context: Context): Boolean =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    val enabled: Boolean get() = Profiles.vaultPrefs().getBoolean(ENABLED, true)

    private val _asking = MutableStateFlow(false)
    /** Nothing sealed for the fingerprints and faces now on the phone: ask before accepting them. */
    val asking: StateFlow<Boolean> = _asking

    /** Off deletes the sealed vault key and its Keystore pair. On only after the master password. */
    fun setEnabled(context: Context, on: Boolean) {
        Profiles.vaultPrefs().edit().putBoolean(ENABLED, on).apply()
        _asking.value = false
        if (on) seal(context) else Keys.clearBiometric()
    }

    /** The vault was just opened with its master password, or made ([fresh]). */
    fun passwordGiven(context: Context, fresh: Boolean = false) {
        if (StoreDemo.active || !enabled || !isUnlocked() || !available(context)) return
        when {
            Keys.biometricUsable(vaultId()) -> {}
            fresh -> seal(context)
            else -> _asking.value = true
        }
    }

    fun locked() {
        _asking.value = false
    }

    fun canUnlock(context: Context): Boolean = enabled && available(context) && Keys.hasBiometric(vaultId())

    private fun seal(context: Context) {
        if (!enabled || !isUnlocked() || !available(context)) return
        val id = vaultId() ?: return
        Thread {
            try {
                if (enabled && isUnlocked()) {
                    Keys.sealBiometric(vaultKey(), id)
                    // Switched off while sealing: nothing may stay behind.
                    if (!enabled) Keys.clearBiometric()
                }
            } catch (failed: Exception) {
                Problems.note("biometric", "seal", failed)
                // The next master password asks again.
            }
        }.start()
    }

    /** [onFallback] gets null on "use password"/cancel, a message on errors. */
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
                Problems.note("biometric", "unlock", failed)
                Keys.clearBiometric()
                onFallback(activity.getString(R.string.biometric_changed))
            }
        }
    }

    /** Confirms a sensitive change: only the enrolled biometric can open the sealed vault key. */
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
