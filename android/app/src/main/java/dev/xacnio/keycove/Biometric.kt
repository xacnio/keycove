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

/** Fingerprint/face unlock, per profile. On by default where a strong biometric exists. */
object Biometric {
    private const val ENABLED = "biometric_unlock_enabled"

    fun available(context: Context): Boolean =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    val enabled: Boolean get() = Profiles.vaultPrefs().getBoolean(ENABLED, true)

    /** Off deletes the sealed vault key and its Keystore pair; on seals now if the vault is open. */
    fun setEnabled(context: Context, on: Boolean) {
        Profiles.vaultPrefs().edit().putBoolean(ENABLED, on).apply()
        if (on) enroll(context) else Keys.clearBiometric()
    }

    fun canUnlock(context: Context): Boolean = enabled && available(context) && Keys.hasBiometric(vaultId())

    fun enroll(context: Context) {
        if (!enabled || !isUnlocked() || !available(context)) return
        val id = vaultId() ?: return
        if (Keys.hasBiometric(id)) return
        Thread {
            try {
                if (enabled && isUnlocked() && !Keys.hasBiometric(id)) {
                    Keys.sealBiometric(vaultKey(), id)
                    // Switched off while sealing: nothing may stay behind.
                    if (!enabled) Keys.clearBiometric()
                }
            } catch (_: Exception) {
                // Next unlock retries.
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
