package dev.xacnio.keycove.passkey

import android.os.Build
import android.util.Base64
import androidx.annotation.RequiresApi
import androidx.credentials.provider.CallingAppInfo
import org.json.JSONArray
import org.json.JSONObject
import uniffi.keycove_mobile.PasskeyAssertion
import uniffi.keycove_mobile.PasskeyRegistration
import java.security.MessageDigest

/**
 * The WebAuthn JSON that Android's Credential Manager speaks: what a site or app asks for
 * (`PublicKeyCredentialRequestOptionsJSON`, `…CreationOptionsJSON`) and what Keycove answers.
 * The keys and the signing are in the Rust vault (`passkey_assert`, `passkey_create`).
 */
object WebAuthn {
    private const val FLAGS = Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP

    /** COSE ES256, the only algorithm Keycove makes keys for. */
    const val ES256 = -7L

    fun encode(bytes: ByteArray): String = Base64.encodeToString(bytes, FLAGS)

    /** base64url (or standard base64), with or without padding. */
    fun decode(text: String?): ByteArray? {
        val cleaned = text?.trim()?.replace('+', '-')?.replace('/', '_')?.trimEnd('=') ?: return null
        if (cleaned.isEmpty()) return null
        return runCatching { Base64.decode(cleaned, FLAGS) }.getOrNull()?.takeIf { it.isNotEmpty() }
    }

    private fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

    private fun ids(array: JSONArray?): List<ByteArray> =
        (0 until (array?.length() ?: 0)).mapNotNull { index -> decode(array?.optJSONObject(index)?.optString("id")) }

    /** A sign-in request (`navigator.credentials.get`). */
    class GetOptions(val rpId: String, val challenge: String, val allowed: List<ByteArray>)

    fun getOptions(requestJson: String): GetOptions? {
        val json = runCatching { JSONObject(requestJson) }.getOrNull() ?: return null
        val rpId = json.optString("rpId").trim().takeIf { it.isNotEmpty() } ?: return null
        val challenge = json.optString("challenge").takeIf { it.isNotEmpty() } ?: return null
        return GetOptions(rpId, challenge, ids(json.optJSONArray("allowCredentials")))
    }

    /** A registration request (`navigator.credentials.create`). */
    class CreateOptions(
        val rpId: String,
        val challenge: String,
        val userId: ByteArray,
        val userName: String,
        val displayName: String,
        /** The COSE algorithms the site takes; empty when it did not say (then ES256 and RS256 by WebAuthn's default). */
        val algorithms: List<Long>,
        val excluded: List<ByteArray>,
    ) {
        val takesEs256: Boolean get() = algorithms.isEmpty() || ES256 in algorithms
    }

    fun createOptions(requestJson: String): CreateOptions? {
        val json = runCatching { JSONObject(requestJson) }.getOrNull() ?: return null
        val rpId = json.optJSONObject("rp")?.optString("id")?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val user = json.optJSONObject("user") ?: return null
        val userId = decode(user.optString("id")) ?: return null
        val challenge = json.optString("challenge").takeIf { it.isNotEmpty() } ?: return null
        val params = json.optJSONArray("pubKeyCredParams")
        val algorithms = (0 until (params?.length() ?: 0)).mapNotNull { index ->
            params?.optJSONObject(index)?.takeIf { it.optString("type", "public-key") == "public-key" }?.optLong("alg")
        }
        return CreateOptions(
            rpId = rpId,
            challenge = challenge,
            userId = userId,
            userName = user.optString("name"),
            displayName = user.optString("displayName"),
            algorithms = algorithms,
            excluded = ids(json.optJSONArray("excludeCredentials")),
        )
    }

    /** The account a registration request is for, as the "save to Keycove" entry shows it. */
    fun createRpId(requestJson: String): String? =
        runCatching { JSONObject(requestJson).optJSONObject("rp")?.optString("id") }.getOrNull()?.takeIf { it.isNotBlank() }

    /**
     * The client data the signature covers. A browser that Android lets speak for a web origin
     * (it holds the privileged permission, so the framework filled in its origin) sends the hash
     * of its own client data, and puts that client data in the answer itself. For any other app
     * Keycove writes the client data, with the app's signing certificate as the origin
     * (`android:apk-key-hash:…`), which the site checks against the apps it trusts.
     */
    class ClientData(val json: ByteArray?, val hash: ByteArray) {
        /** What goes in the answer's `clientDataJSON` (the browser replaces it with its own). */
        val encoded: String get() = encode(json ?: "{}".toByteArray())
    }

    @RequiresApi(Build.VERSION_CODES.P)
    fun clientData(type: String, challenge: String, caller: CallingAppInfo, givenHash: ByteArray?): ClientData {
        if (givenHash != null && givenHash.size == 32 && caller.isOriginPopulated()) {
            return ClientData(null, givenHash)
        }
        // Built by hand: the order of the members matters to some sites (WebAuthn §5.8.1.2), and
        // every value here is plain ASCII without quotes (base64url, a package name).
        val text = """{"type":"$type","challenge":"$challenge","origin":"${appOrigin(caller)}","crossOrigin":false,""" +
            """"androidPackageName":"${caller.packageName}"}"""
        val bytes = text.toByteArray(Charsets.UTF_8)
        return ClientData(bytes, sha256(bytes))
    }

    /** `android:apk-key-hash:<base64url SHA-256 of the calling app's signing certificate>`. */
    @RequiresApi(Build.VERSION_CODES.P)
    fun appOrigin(caller: CallingAppInfo): String {
        val signing = caller.signingInfo
        val signers = if (signing.hasMultipleSigners()) signing.apkContentsSigners else signing.signingCertificateHistory
        val certificate = signers.firstOrNull()?.toByteArray() ?: ByteArray(0)
        return "android:apk-key-hash:" + encode(sha256(certificate))
    }

    /** The answer to a sign-in (`PublicKeyCredential` JSON with an `AuthenticatorAssertionResponse`). */
    fun assertionJson(signed: PasskeyAssertion, clientData: ClientData): String {
        val id = encode(signed.credentialId)
        val response = JSONObject()
            .put("clientDataJSON", clientData.encoded)
            .put("authenticatorData", encode(signed.authenticatorData))
            .put("signature", encode(signed.signature))
            .put("userHandle", encode(signed.userHandle))
        return JSONObject()
            .put("id", id)
            .put("rawId", id)
            .put("type", "public-key")
            .put("authenticatorAttachment", "platform")
            .put("response", response)
            .put("clientExtensionResults", JSONObject())
            .toString()
    }

    /** The answer to a registration (`PublicKeyCredential` JSON with an `AuthenticatorAttestationResponse`). */
    fun registrationJson(made: PasskeyRegistration, clientData: ClientData): String {
        val id = encode(made.credentialId)
        val response = JSONObject()
            .put("clientDataJSON", clientData.encoded)
            .put("attestationObject", encode(made.attestationObject))
            .put("authenticatorData", encode(made.authenticatorData))
            .put("publicKey", encode(made.publicKeyDer))
            .put("publicKeyAlgorithm", made.algorithm)
            .put("transports", JSONArray().put("internal").put("hybrid"))
        return JSONObject()
            .put("id", id)
            .put("rawId", id)
            .put("type", "public-key")
            .put("authenticatorAttachment", "platform")
            .put("response", response)
            .put("clientExtensionResults", JSONObject().put("credProps", JSONObject().put("rk", true)))
            .toString()
    }
}
