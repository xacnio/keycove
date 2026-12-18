package dev.xacnio.keycove.wear

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

/** The RFC 6238 appendix B vectors (8 digits, 30 s). */
class TotpTest {
    private fun ascii(text: String) = text.toByteArray(Charsets.US_ASCII)
    private val sha1 = Totp(ascii("12345678901234567890"), "HmacSHA1", 8, 30)
    private val sha256 = Totp(ascii("12345678901234567890123456789012"), "HmacSHA256", 8, 30)
    private val sha512 = Totp(ascii("1234567890123456789012345678901234567890123456789012345678901234"), "HmacSHA512", 8, 30)

    @Test
    fun rfc6238() {
        val cases = listOf(
            59L to listOf("94287082", "46119246", "90693936"),
            1111111109L to listOf("07081804", "68084774", "25091201"),
            1234567890L to listOf("89005924", "91819424", "93441116"),
            20000000000L to listOf("65353130", "77737706", "47863826"),
        )
        for ((seconds, codes) in cases) {
            assertEquals(codes[0], sha1.code(seconds * 1000))
            assertEquals(codes[1], sha256.code(seconds * 1000))
            assertEquals(codes[2], sha512.code(seconds * 1000))
        }
        assertEquals(1, sha1.secondsLeft(59_000))
    }

    @Test
    fun base32() {
        assertArrayEquals(ascii("12345678901234567890"), Totp.base32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"))
        assertArrayEquals(ascii("foobar"), Totp.base32("mzxw6 ytboi======"))
        assertEquals(null, Totp.base32("not base32!"))
    }
}
