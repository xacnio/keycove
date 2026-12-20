package dev.xacnio.keycove.wear

import android.net.Uri
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** A one-time code generator (RFC 6238), from the phone's parsed fields or an `otpauth://totp/...` URI. */
class Totp(private val secret: ByteArray, private val algorithm: String, val digits: Int, val period: Int) {

    /** The code at [millis], as digits. */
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

    /** Seconds until the code changes. */
    fun secondsLeft(millis: Long): Int = period - ((millis / 1000) % period).toInt()

    companion object {
        /**
         * The code the phone sent: its parsed fields when it sent them (the phone's library read
         * the link), else the link itself, as older phones send only that.
         */
        fun of(code: WatchCode): Totp? =
            (if (code.secret.isNotBlank()) of(code.secret, code.algorithm, code.digits, code.period) else null)
                ?: parse(code.uri)

        /** From the parsed fields: base32 [secret], [algorithm] `SHA1`/`SHA256`/`SHA512` (empty: SHA1). */
        fun of(secret: String, algorithm: String, digits: Int, period: Int): Totp? {
            val key = base32(secret)?.takeIf { it.isNotEmpty() } ?: return null
            val mac = hmac(algorithm) ?: return null
            // The phone's library takes the same: 6–10 digits, 1 s to an hour.
            if (digits !in 6..10 || period !in 1..3600) return null
            return Totp(key, mac, digits, period)
        }

        private fun hmac(algorithm: String?): String? = when (algorithm?.uppercase()) {
            null, "", "SHA1" -> "HmacSHA1"
            "SHA256" -> "HmacSHA256"
            "SHA512" -> "HmacSHA512"
            else -> null
        }

        /** From an `otpauth://totp/...` link: what older phones send. */
        fun parse(uri: String): Totp? = runCatching {
            val parsed = Uri.parse(uri)
            if (parsed.scheme != "otpauth" || parsed.host != "totp") return null
            fromQuery(parsed::getQueryParameter)
        }.getOrNull()

        /**
         * A link's fields ([query] gives each by name, null when absent), read as the phone's
         * library reads them: a missing `digits` or `period` takes the default (6, 30 s), one that
         * is there but not a number is refused, like an unknown algorithm.
         */
        internal fun fromQuery(query: (String) -> String?): Totp? {
            val secret = base32(query("secret") ?: return null)?.takeIf { it.isNotEmpty() } ?: return null
            val algorithm = hmac(query("algorithm")) ?: return null
            val digits = query("digits")?.let { it.toIntOrNull() ?: return null } ?: 6
            val period = query("period")?.let { it.toIntOrNull() ?: return null } ?: 30
            // The phone's library takes the same: 6–10 digits, 1 s to an hour.
            if (digits !in 6..10 || period !in 1..3600) return null
            return Totp(secret, algorithm, digits, period)
        }

        /**
         * A code as every Keycove screen shows it (keycove-core's `totp::group_code`): up to four
         * digits whole, else in groups of three or four as even as possible, a longer one last:
         * 6 → 3 3, 7 → 3 4, 8 → 4 4, 10 → 3 3 4.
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

        /** RFC 4648 base32, case and spaces ignored, padding optional. */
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
