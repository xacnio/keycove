// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

/** Credential Manager WebAuthn JSON. Signing and checks live in Rust (`passkey_assert`, etc.). */
object WebAuthn {
    private const val FLAGS = Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP

    fun encode(bytes: ByteArray): String = Base64.encodeToString(bytes, FLAGS)

    /** base64url or standard, padding optional. */
    fun decode(text: String?): ByteArray? {
        val cleaned = text?.trim()?.replace('+', '-')?.replace('/', '_')?.trimEnd('=') ?: return null
        if (cleaned.isEmpty()) return null
        return runCatching { Base64.decode(cleaned, FLAGS) }.getOrNull()?.takeIf { it.isNotEmpty() }
    }

    private fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

    private fun ids(array: JSONArray?): List<ByteArray> =
        (0 until (array?.length() ?: 0)).mapNotNull { index -> decode(array?.optJSONObject(index)?.optString("id")) }

    /**
     * Strictly base64url. It goes into the signed client data as is, where a quote would let the
     * caller add members of its own, such as another origin. Standard base64 is written again.
     */
    internal fun challenge(json: JSONObject): String? {
        val given = json.optString("challenge")
        if (given.isEmpty()) return null
        return if (given.all { it in 'A'..'Z' || it in 'a'..'z' || it in '0'..'9' || it == '-' || it == '_' }) given else decode(given)?.let(::encode)
    }

    /** `navigator.credentials.get`. */
    class GetOptions(
        val rpId: String,
        val challenge: String,
        val allowed: List<ByteArray>,
        /** The site wants to know that the user was checked. */
        val verify: Boolean = true,
    )

    fun getOptions(requestJson: String): GetOptions? {
        val json = runCatching { JSONObject(requestJson) }.getOrNull() ?: return null
        val rpId = json.optString("rpId").trim().takeIf { it.isNotEmpty() } ?: return null
        val challenge = challenge(json) ?: return null
        return GetOptions(rpId, challenge, ids(json.optJSONArray("allowCredentials")), verify(json))
    }

    /** `navigator.credentials.create`. */
    class CreateOptions(
        val rpId: String,
        val challenge: String,
        val userId: ByteArray,
        val userName: String,
        val displayName: String,
        /** COSE algorithm ids; empty when unspecified (the core checks for ES256). */
        val algorithms: List<Long>,
        val excluded: List<ByteArray>,
        val verify: Boolean = true,
    )

    /** "preferred", the default, counts too: sites that send it often refuse the answer without it. */
    private fun verify(json: JSONObject?): Boolean = json?.optString("userVerification") != "discouraged"

    fun createOptions(requestJson: String): CreateOptions? {
        val json = runCatching { JSONObject(requestJson) }.getOrNull() ?: return null
        val rpId = json.optJSONObject("rp")?.optString("id")?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val user = json.optJSONObject("user") ?: return null
        val userId = decode(user.optString("id")) ?: return null
        val challenge = challenge(json) ?: return null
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
            verify = verify(json.optJSONObject("authenticatorSelection")),
        )
    }

    fun createRpId(requestJson: String): String? =
        runCatching { JSONObject(requestJson).optJSONObject("rp")?.optString("id") }.getOrNull()?.takeIf { it.isNotBlank() }

    /**
     * Privileged browsers send the hash of their own client data and replace it in the answer. For other
     * apps Keycove builds it with origin `android:apk-key-hash:…`, which the site checks.
     */
    class ClientData(val json: ByteArray?, val hash: ByteArray) {
        /** Browsers replace it with their own. */
        val encoded: String get() = encode(json ?: "{}".toByteArray())
    }

    /** [browser]: the caller speaks for a page, checked by [Passwords.caller]. Only then its hash is signed. */
    @RequiresApi(Build.VERSION_CODES.P)
    fun clientData(type: String, challenge: String, caller: CallingAppInfo, browser: Boolean, givenHash: ByteArray?): ClientData {
        if (browser) {
            require(givenHash != null && givenHash.size == 32) { "no client data hash from the browser" }
            return ClientData(null, givenHash)
        }
        // Hand-built: member order matters to some sites (WebAuthn §5.8.1.2); values are quote-free ASCII.
        val text = """{"type":"$type","challenge":"$challenge","origin":"${appOrigin(caller)}","crossOrigin":false,""" +
            """"androidPackageName":"${caller.packageName}"}"""
        val bytes = text.toByteArray(Charsets.UTF_8)
        return ClientData(bytes, sha256(bytes))
    }

    /** `android:apk-key-hash:<base64url SHA-256 of the signing cert>`. */
    @RequiresApi(Build.VERSION_CODES.P)
    fun appOrigin(caller: CallingAppInfo): String {
        val signing = caller.signingInfo
        val signers = if (signing.hasMultipleSigners()) signing.apkContentsSigners else signing.signingCertificateHistory
        val certificate = signers.firstOrNull()?.toByteArray() ?: ByteArray(0)
        return "android:apk-key-hash:" + encode(sha256(certificate))
    }

    /** `PublicKeyCredential` with an `AuthenticatorAssertionResponse`. */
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

    /** `PublicKeyCredential` with an `AuthenticatorAttestationResponse`. */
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
