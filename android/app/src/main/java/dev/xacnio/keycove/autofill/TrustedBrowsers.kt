// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.content.Context
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.os.Build
import android.os.SystemClock
import dev.xacnio.keycove.R
import java.security.MessageDigest
import java.util.Locale
import org.json.JSONObject

/**
 * Browsers whose word about the page counts: on Google's privileged list, by package and signing
 * certificate. Any app may name itself after a browser or declare any web domain, so for the others
 * the page is only a claim ([FillCheck]).
 */
object TrustedBrowsers {
    @Volatile
    private var signers: Map<String, Set<String>>? = null

    /** Package → SHA-256 of its release certificates, lowercase hex. The file Credential Manager gets too. */
    private fun signers(context: Context): Map<String, Set<String>> = signers ?: runCatching {
        val json = context.resources.openRawResource(R.raw.privileged_browsers).bufferedReader().use { it.readText() }
        parse(json)
    }.getOrDefault(emptyMap()).also { signers = it }

    internal fun parse(json: String): Map<String, Set<String>> {
        val apps = JSONObject(json).getJSONArray("apps")
        val found = mutableMapOf<String, Set<String>>()
        for (index in 0 until apps.length()) {
            val info = apps.optJSONObject(index)?.optJSONObject("info") ?: continue
            val name = info.optString("package_name").takeIf { it.isNotBlank() } ?: continue
            val listed = info.optJSONArray("signatures") ?: continue
            val digests = (0 until listed.length()).mapNotNull { listed.optJSONObject(it) }
                // Test keys of phones built from source.
                .filter { it.optString("build") != "userdebug" }
                .map { it.optString("cert_fingerprint_sha256").replace(":", "").lowercase(Locale.ROOT) }
                .filter { it.length == 64 }
            found[name] = found[name].orEmpty() + digests
        }
        return found
    }

    fun names(context: Context): Set<String> = signers(context).keys

    private class Known(val trusted: Boolean, val at: Long)

    private val known = HashMap<String, Known>()

    fun isTrusted(context: Context, packageName: String): Boolean {
        val wanted = signers(context)[packageName] ?: return false
        val now = SystemClock.elapsedRealtime()
        synchronized(known) { known[packageName]?.takeIf { now - it.at < 60_000 }?.let { return it.trusted } }
        val trusted = signedBy(context, packageName, wanted)
        synchronized(known) { known[packageName] = Known(trusted, now) }
        return trusted
    }

    private fun signedBy(context: Context, packageName: String, wanted: Set<String>): Boolean {
        val manager = context.packageManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            return wanted.any { digest ->
                val bytes = digest.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
                runCatching { manager.hasSigningCertificate(packageName, bytes, PackageManager.CERT_INPUT_SHA256) }.getOrDefault(false)
            }
        }
        val signed = certificates(context, packageName)
        // Every signer: an extra one may not hide behind the real one.
        return signed.isNotEmpty() && signed.all { it in wanted }
    }

    /** Who signed the installed app; empty when it can't be read. */
    fun signer(context: Context, packageName: String): String = certificates(context, packageName).sorted().joinToString(",")

    @Suppress("DEPRECATION")
    private fun certificates(context: Context, packageName: String): List<String> = runCatching {
        val manager = context.packageManager
        val found: Array<Signature>? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            manager.getPackageInfo(packageName, PackageManager.GET_SIGNING_CERTIFICATES).signingInfo?.apkContentsSigners
        } else {
            manager.getPackageInfo(packageName, PackageManager.GET_SIGNATURES).signatures
        }
        found.orEmpty().map { signature ->
            MessageDigest.getInstance("SHA-256").digest(signature.toByteArray()).joinToString("") { "%02x".format(it) }
        }
    }.getOrDefault(emptyList())
}
