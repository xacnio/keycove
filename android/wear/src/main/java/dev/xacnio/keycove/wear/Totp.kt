// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.wear

import android.net.Uri
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** RFC 6238 TOTP from parsed fields or an `otpauth://totp/...` URI. */
class Totp(private val secret: ByteArray, private val algorithm: String, val digits: Int, val period: Int) {

    fun code(millis: Long): String {
        val counter = millis / 1000 / period
        val message = ByteArray(8) { (counter ushr (8 * (7 - it))).toByte() }
        val mac = Mac.getInstance(algorithm).apply { init(SecretKeySpec(secret, algorithm)) }
        val hash = mac.doFinal(message)
        val offset = hash.last().toInt() and 0x0f
        val binary = ((hash[offset].toInt() and 0x7f) shl 24) or
            ((hash[offset + 1].toInt() and 0xff) shl 16) or
            ((hash[offset + 2].toInt() and 0xff) shl 8) or
            (hash[offset + 3].toInt() and 0xff)
        var modulus = 1L
        repeat(digits) { modulus *= 10 }
        return (binary.toLong() % modulus).toString().padStart(digits, '0')
    }

    fun secondsLeft(millis: Long): Int = period - ((millis / 1000) % period).toInt()

    companion object {
        /** Parsed fields when sent, else the link (older phones send only that). */
        fun of(code: WatchCode): Totp? =
            (if (code.secret.isNotBlank()) of(code.secret, code.algorithm, code.digits, code.period) else null)
                ?: parse(code.uri)

        /** Base32 [secret]; an empty [algorithm] means SHA1. */
        fun of(secret: String, algorithm: String, digits: Int, period: Int): Totp? {
            val key = base32(secret)?.takeIf { it.isNotEmpty() } ?: return null
            val mac = hmac(algorithm) ?: return null
            // Same limits as the phone's library: 6-10 digits, 1 s to 1 h.
            if (digits !in 6..10 || period !in 1..3600) return null
            return Totp(key, mac, digits, period)
        }

        private fun hmac(algorithm: String?): String? = when (algorithm?.uppercase()) {
            null, "", "SHA1" -> "HmacSHA1"
            "SHA256" -> "HmacSHA256"
            "SHA512" -> "HmacSHA512"
            else -> null
        }

        /** Older phones send only the link. */
        fun parse(uri: String): Totp? = runCatching {
            val parsed = Uri.parse(uri)
            if (parsed.scheme != "otpauth" || parsed.host != "totp") return null
            fromQuery(parsed::getQueryParameter)
        }.getOrNull()

        /** As the phone's library: missing `digits`/`period` default to 6/30 s; bad values are refused. */
        internal fun fromQuery(query: (String) -> String?): Totp? {
            val secret = base32(query("secret") ?: return null)?.takeIf { it.isNotEmpty() } ?: return null
            val algorithm = hmac(query("algorithm")) ?: return null
            val digits = query("digits")?.let { it.toIntOrNull() ?: return null } ?: 6
            val period = query("period")?.let { it.toIntOrNull() ?: return null } ?: 30
            // Same limits as the phone's library: 6-10 digits, 1 s to 1 h.
            if (digits !in 6..10 || period !in 1..3600) return null
            return Totp(secret, algorithm, digits, period)
        }

        /**
         * Mirrors keycove-core's `totp::group_code`: up to 4 digits whole, else groups of 3 or 4,
         * longer last: 6 -> 3 3, 7 -> 3 4, 8 -> 4 4, 10 -> 3 3 4.
         */
        fun groupCode(code: String): String {
            val count = code.length
            if (count <= 4) return code
            val groups = (count + 3) / 4
            val size = count / groups
            val longer = count % groups
            val out = StringBuilder(count + groups)
            var at = 0
            for (group in 0 until groups) {
                if (group > 0) out.append(' ')
                val take = size + if (group >= groups - longer) 1 else 0
                out.append(code, at, at + take)
                at += take
            }
            return out.toString()
        }

        /** RFC 4648 base32; case and spaces ignored, padding optional. */
        fun base32(text: String): ByteArray? {
            val clean = text.uppercase().filter { it != ' ' && it != '=' && it != '-' }
            val out = java.io.ByteArrayOutputStream()
            var buffer = 0
            var bits = 0
            for (char in clean) {
                val value = when (char) {
                    in 'A'..'Z' -> char - 'A'
                    in '2'..'7' -> char - '2' + 26
                    else -> return null
                }
                buffer = (buffer shl 5) or value
                bits += 5
                if (bits >= 8) {
                    bits -= 8
                    out.write((buffer shr bits) and 0xff)
                }
            }
            return out.toByteArray()
        }
    }
}
