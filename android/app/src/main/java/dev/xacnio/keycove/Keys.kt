// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.spec.MGF1ParameterSpec
import java.security.spec.X509EncodedKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.OAEPParameterSpec
import javax.crypto.spec.PSource

/**
 * Device secrets sealed by Android Keystore keys. The Secret Key uses a key that needs no auth.
 * The vault key uses an RSA pair: sealing with the public half is silent, the private half opens
 * only after a strong biometric check and is invalidated when a new fingerprint is enrolled.
 */
object Keys {
    private const val STORE = "AndroidKeyStore"

    // First profile's aliases; other profiles derive theirs (Profiles.scoped).
    private const val DEVICE = "keycove.device"
    private const val OLD_BIOMETRIC = "keycove.biometric"
    private const val BIOMETRIC = "keycove.biometric.rsa"

    /** Every alias a profile has, for forgetting a removed one. */
    val ALIASES = listOf(DEVICE, OLD_BIOMETRIC, BIOMETRIC)

    private val DEVICE_KEY get() = Profiles.scoped(DEVICE)
    private val OLD_BIOMETRIC_KEY get() = Profiles.scoped(OLD_BIOMETRIC)
    private val BIOMETRIC_KEY get() = Profiles.scoped(BIOMETRIC)
    private const val TRANSFORM = "AES/GCM/NoPadding"
    private const val RSA = "RSA/ECB/OAEPWithSHA-256AndMGF1Padding"
    private val OAEP = OAEPParameterSpec("SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT)

    private fun prefs() = Profiles.vaultPrefs()

    private fun keyStore(): KeyStore = KeyStore.getInstance(STORE).apply { load(null) }

    private fun deviceKey(): SecretKey {
        (keyStore().getKey(DEVICE_KEY, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(DEVICE_KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
        generator.init(spec.build())
        return generator.generateKey()
    }

    private fun seal(cipher: Cipher, plain: ByteArray): String {
        val sealed = cipher.doFinal(plain)
        return Base64.encodeToString(cipher.iv + sealed, Base64.NO_WRAP)
    }

    private fun sealBytes(plain: ByteArray): String {
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.ENCRYPT_MODE, deviceKey())
        return seal(cipher, plain)
    }

    private fun sealText(text: String): String = sealBytes(text.toByteArray())

    /** Null when missing or no longer decryptable. */
    private fun openBytes(pref: String): ByteArray? {
        val stored = prefs().getString(pref, null) ?: return null
        return try {
            val bytes = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, deviceKey(), GCMParameterSpec(128, bytes, 0, 12))
            cipher.doFinal(bytes, 12, bytes.size - 12)
        } catch (_: Exception) {
            null
        }
    }

    private fun openText(pref: String): String? = openBytes(pref)?.let { String(it) }

    fun saveSecretKey(text: String) {
        prefs().edit().putString("secret_key", sealText(text)).apply()
    }

    fun secretKey(): String? = openText("secret_key")

    fun clearSecretKey() {
        prefs().edit().remove("secret_key").apply()
    }

    /** Opaque bytes from `RemoteStore.session()`. */
    fun saveSyncSession(provider: String, session: ByteArray) {
        prefs().edit().putString("sync_store_session", sealBytes(session)).putString("sync_store_provider", provider).apply()
    }

    fun syncSession(provider: String): ByteArray? =
        if (prefs().getString("sync_store_provider", null) == provider) openBytes("sync_store_session") else null

    /** Pre-sync-engine bare token (iCloud `ckWebAuthToken`) and provider id, for one-time migration. */
    fun legacySyncSession(): Pair<String, String>? {
        val provider = prefs().getString("sync_session_provider", null) ?: return null
        val token = openText("sync_session") ?: return null
        return provider to token
    }

    fun clearLegacySyncSession() {
        prefs().edit().remove("sync_session").remove("sync_session_provider").apply()
    }

    fun clearSyncSession() {
        clearLegacySyncSession()
        prefs().edit().remove("sync_store_session").remove("sync_store_provider").apply()
    }

    fun hasBiometric(vaultId: String?): Boolean =
        vaultId != null && prefs().getString("biometric_vault", null) == vaultId &&
            prefs().contains("biometric_sealed") && keyStore().containsAlias(BIOMETRIC_KEY)

    private fun biometricPair() {
        if (keyStore().containsAlias(BIOMETRIC_KEY)) return
        val spec = KeyGenParameterSpec.Builder(BIOMETRIC_KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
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

    /** Seals with the public half, no prompt. A pair invalidated by fingerprint changes is replaced. */
    fun sealBiometric(vaultKey: ByteArray, vaultId: String) {
        try {
            if (keyStore().containsAlias(BIOMETRIC_KEY) && opener() == null) keyStore().deleteEntry(BIOMETRIC_KEY)
            biometricPair()
            // Only the Keystore's own public key carries the auth rule; a plain copy does not.
            val stored = keyStore().getCertificate(BIOMETRIC_KEY).publicKey
            val public = KeyFactory.getInstance(stored.algorithm).generatePublic(X509EncodedKeySpec(stored.encoded))
            val cipher = Cipher.getInstance(RSA).apply { init(Cipher.ENCRYPT_MODE, public, OAEP) }
            val sealed = Base64.encodeToString(cipher.doFinal(vaultKey), Base64.NO_WRAP)
            prefs().edit()
                .remove("biometric_key")
                .putString("biometric_sealed", sealed)
                .putString("biometric_vault", vaultId)
                .apply()
        } finally {
            vaultKey.fill(0)
        }
    }

    private fun opener(): Cipher? = try {
        val private = keyStore().getKey(BIOMETRIC_KEY, null) as PrivateKey
        Cipher.getInstance(RSA).apply { init(Cipher.DECRYPT_MODE, private, OAEP) }
    } catch (_: KeyPermanentlyInvalidatedException) {
        null
    }

    /** Sealed for [vaultId], and no finger or face was added since. */
    fun biometricUsable(vaultId: String?): Boolean =
        hasBiometric(vaultId) && runCatching { opener() != null }.getOrDefault(true)

    /** Null when the fingerprints changed since sealing. */
    fun biometricOpener(): Cipher? {
        if (!prefs().contains("biometric_sealed")) return null
        return try {
            opener() ?: run {
                clearBiometric()
                null
            }
        } catch (_: Exception) {
            null
        }
    }

    fun openBiometric(cipher: Cipher): ByteArray =
        cipher.doFinal(Base64.decode(prefs().getString("biometric_sealed", null), Base64.NO_WRAP))

    fun clearBiometric() {
        prefs().edit().remove("biometric_key").remove("biometric_sealed").remove("biometric_vault").apply()
        for (alias in listOf(BIOMETRIC_KEY, OLD_BIOMETRIC_KEY)) {
            try {
                keyStore().deleteEntry(alias)
            } catch (_: Exception) {
            }
        }
    }

    fun clearAll() {
        clearBiometric()
        clearSyncSession()
        prefs().edit().remove("secret_key").apply()
        try {
            keyStore().deleteEntry(DEVICE_KEY)
        } catch (_: Exception) {
        }
    }
}
