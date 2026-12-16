package app.keycove

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * What stays on the phone between unlocks, sealed by keys in the Android Keystore (hardware
 * backed where the phone has it; they cannot be copied out):
 *
 * * the Secret Key, under a key usable without the person, so only the master password needs
 *   typing;
 * * for fingerprint and face unlock, the vault key, under a key that works only right after a
 *   strong biometric check, and that dies when a new fingerprint is enrolled.
 */
object Keys {
    private const val STORE = "AndroidKeyStore"
    private const val DEVICE_KEY = "keycove.device"
    private const val BIOMETRIC_KEY = "keycove.biometric"
    private const val TRANSFORM = "AES/GCM/NoPadding"

    private fun prefs() = Session.prefs()

    private fun keyStore(): KeyStore = KeyStore.getInstance(STORE).apply { load(null) }

    private fun key(alias: String, biometric: Boolean): SecretKey {
        (keyStore().getKey(alias, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
        if (biometric) {
            spec.setUserAuthenticationRequired(true)
            spec.setInvalidatedByBiometricEnrollment(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
            }
        }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
        generator.init(spec.build())
        return generator.generateKey()
    }

    private fun seal(cipher: Cipher, plain: ByteArray): String {
        val sealed = cipher.doFinal(plain)
        return Base64.encodeToString(cipher.iv + sealed, Base64.NO_WRAP)
    }

    // ---- Secret Key ----

    fun saveSecretKey(text: String) {
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.ENCRYPT_MODE, key(DEVICE_KEY, false))
        prefs().edit().putString("secret_key", seal(cipher, text.toByteArray())).apply()
    }

    fun secretKey(): String? {
        val stored = prefs().getString("secret_key", null) ?: return null
        return try {
            val bytes = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, key(DEVICE_KEY, false), GCMParameterSpec(128, bytes, 0, 12))
            String(cipher.doFinal(bytes, 12, bytes.size - 12))
        } catch (_: Exception) {
            null
        }
    }

    // ---- Biometric unlock ----

    /** Whether fingerprint unlock is set up for the vault with this id. */
    fun hasBiometric(vaultId: String?): Boolean =
        vaultId != null && prefs().getString("biometric_vault", null) == vaultId && prefs().contains("biometric_key")

    /** A cipher to seal the vault key with, once the person passes the biometric check. */
    fun biometricSealer(): Cipher? = try {
        Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key(BIOMETRIC_KEY, true)) }
    } catch (_: KeyPermanentlyInvalidatedException) {
        keyStore().deleteEntry(BIOMETRIC_KEY)
        Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key(BIOMETRIC_KEY, true)) }
    }

    /** A cipher to open the vault key with; null when the fingerprints changed since. */
    fun biometricOpener(): Cipher? {
        val stored = prefs().getString("biometric_key", null) ?: return null
        return try {
            val bytes = Base64.decode(stored, Base64.NO_WRAP)
            Cipher.getInstance(TRANSFORM).apply {
                init(Cipher.DECRYPT_MODE, key(BIOMETRIC_KEY, true), GCMParameterSpec(128, bytes, 0, 12))
            }
        } catch (_: KeyPermanentlyInvalidatedException) {
            clearBiometric()
            null
        } catch (_: Exception) {
            null
        }
    }

    fun storeBiometric(cipher: Cipher, vaultKey: ByteArray, vaultId: String) {
        val sealed = seal(cipher, vaultKey)
        vaultKey.fill(0)
        prefs().edit().putString("biometric_key", sealed).putString("biometric_vault", vaultId).apply()
    }

    fun openBiometric(cipher: Cipher): ByteArray {
        val bytes = Base64.decode(prefs().getString("biometric_key", null), Base64.NO_WRAP)
        return cipher.doFinal(bytes, 12, bytes.size - 12)
    }

    fun clearBiometric() {
        prefs().edit().remove("biometric_key").remove("biometric_vault").apply()
        try {
            keyStore().deleteEntry(BIOMETRIC_KEY)
        } catch (_: Exception) {
        }
    }

    /** Everything, when the vault is removed from the phone. */
    fun clearAll() {
        clearBiometric()
        prefs().edit().remove("secret_key").apply()
        try {
            keyStore().deleteEntry(DEVICE_KEY)
        } catch (_: Exception) {
        }
    }
}
