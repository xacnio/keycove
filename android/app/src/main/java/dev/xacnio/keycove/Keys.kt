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
 * What stays on the phone between unlocks, sealed by keys in the Android Keystore (hardware
 * backed where the phone has it; they cannot be copied out):
 *
 * * the Secret Key, under a key usable without the person, so only the master password needs
 *   typing;
 * * for fingerprint and face unlock, the vault key, under an RSA pair: anyone may seal with the
 *   public half (so it is set up silently after a password unlock), but the private half opens
 *   only right after a strong biometric check, and dies when a new fingerprint is enrolled.
 */
object Keys {
    private const val STORE = "AndroidKeyStore"

    // The Keystore aliases of the first profile; the others' are named after them (Profiles.scoped).
    private const val DEVICE = "keycove.device"
    private const val OLD_BIOMETRIC = "keycove.biometric"
    private const val BIOMETRIC = "keycove.biometric.rsa"

    /** Every alias a profile has here, for forgetting a removed one. */
    val ALIASES = listOf(DEVICE, OLD_BIOMETRIC, BIOMETRIC)

    private val DEVICE_KEY get() = Profiles.scoped(DEVICE)
    private val OLD_BIOMETRIC_KEY get() = Profiles.scoped(OLD_BIOMETRIC)
    private val BIOMETRIC_KEY get() = Profiles.scoped(BIOMETRIC)
    private const val TRANSFORM = "AES/GCM/NoPadding"
    private const val RSA = "RSA/ECB/OAEPWithSHA-256AndMGF1Padding"
    private val OAEP = OAEPParameterSpec("SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT)

    /** The active profile's: each vault keeps its own Secret Key, sync session and fingerprint seal. */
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

    // ---- Secret Key ----

    /** [plain] sealed by the device key, for the prefs. */
    private fun sealBytes(plain: ByteArray): String {
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.ENCRYPT_MODE, deviceKey())
        return seal(cipher, plain)
    }

    /** [text] sealed by the device key, for the prefs. */
    private fun sealText(text: String): String = sealBytes(text.toByteArray())

    /** The bytes sealed under [pref], or null when there are none or they no longer open. */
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

    /** The text sealed under [pref], or null when there is none or it no longer opens. */
    private fun openText(pref: String): String? = openBytes(pref)?.let { String(it) }

    fun saveSecretKey(text: String) {
        prefs().edit().putString("secret_key", sealText(text)).apply()
    }

    fun secretKey(): String? = openText("secret_key")

    /** Forgets the stored Secret Key (e.g. after switching to a password-only vault). */
    fun clearSecretKey() {
        prefs().edit().remove("secret_key").apply()
    }

    // ---- Sync session ----

    /** Keeps a sync store's session (opaque bytes from `RemoteStore.session()`) with the provider's id next to it. */
    fun saveSyncSession(provider: String, session: ByteArray) {
        prefs().edit().putString("sync_store_session", sealBytes(session)).putString("sync_store_provider", provider).apply()
    }

    /** The session kept for [provider], if any. */
    fun syncSession(provider: String): ByteArray? =
        if (prefs().getString("sync_store_provider", null) == provider) openBytes("sync_store_session") else null

    /**
     * The bare session token kept before the sync engine (iCloud's `ckWebAuthToken`, under
     * `sync_session`) and its provider's id, for moving it over once; null when there is none.
     */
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

    // ---- Biometric unlock ----

    /** Whether fingerprint unlock is set up for the vault with this id. */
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

    /**
     * Seals [vaultKey] for fingerprint unlock with the public half, without asking the person.
     * A pair whose fingerprints changed is replaced first.
     */
    fun sealBiometric(vaultKey: ByteArray, vaultId: String) {
        try {
            if (keyStore().containsAlias(BIOMETRIC_KEY) && opener() == null) keyStore().deleteEntry(BIOMETRIC_KEY)
            biometricPair()
            // The Keystore's own public key carries the auth rule; a plain copy of it does not.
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

    /** A cipher to open the vault key with; null when the fingerprints changed since. */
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

    /** Everything, when the vault is removed from the phone. */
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
