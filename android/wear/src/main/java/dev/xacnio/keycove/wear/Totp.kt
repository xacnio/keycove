package dev.xacnio.keycove.wear

import android.net.Uri
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** A one-time code generator (RFC 6238), from an `otpauth://totp/...` URI. */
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
        fun parse(uri: String): Totp? = runCatching {
            val parsed = Uri.parse(uri)
            if (parsed.scheme != "otpauth" || parsed.host != "totp") return null
            val secret = base32(parsed.getQueryParameter("secret") ?: return null) ?: return null
            if (secret.isEmpty()) return null
            val algorithm = when (parsed.getQueryParameter("algorithm")?.uppercase()) {
                null, "", "SHA1" -> "HmacSHA1"
                "SHA256" -> "HmacSHA256"
                "SHA512" -> "HmacSHA512"
                else -> return null
            }
            val digits = parsed.getQueryParameter("digits")?.toIntOrNull() ?: 6
            val period = parsed.getQueryParameter("period")?.toIntOrNull() ?: 30
            if (digits !in 6..10 || period <= 0) return null
            Totp(secret, algorithm, digits, period)
        }.getOrNull()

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
