// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.wear

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

/** RFC 6238 appendix B vectors (8 digits, 30 s). */
class TotpTest {
    private fun ascii(text: String) = text.toByteArray(Charsets.US_ASCII)
    private val sha1 = Totp(ascii("12345678901234567890"), "HmacSHA1", 8, 30)
    private val sha256 = Totp(ascii("12345678901234567890123456789012"), "HmacSHA256", 8, 30)
    private val sha512 = Totp(ascii("1234567890123456789012345678901234567890123456789012345678901234"), "HmacSHA512", 8, 30)

    @Test
    fun groupsLikeThePhone() {
        assertEquals("1234", Totp.groupCode("1234"))
        assertEquals("123 456", Totp.groupCode("123456"))
        assertEquals("123 4567", Totp.groupCode("1234567"))
        assertEquals("1234 5678", Totp.groupCode("12345678"))
        assertEquals("123 456 789", Totp.groupCode("123456789"))
        assertEquals("123 456 7890", Totp.groupCode("1234567890"))
    }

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

    @Test
    fun parsedFieldsFromThePhone() {
        // "12345678901234567890" in base32.
        val secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        val made = Totp.of(secret, "SHA1", 8, 30)!!
        assertEquals("94287082", made.code(59_000))
        assertEquals("94287082", Totp.of(WatchCode("id", "t", "a", "", secret, "SHA1", 8, 30))!!.code(59_000))
        // Lowercase and an empty algorithm (SHA1) read the same.
        assertEquals("94287082", Totp.of(secret.lowercase(), "", 8, 30)!!.code(59_000))
        assertEquals(null, Totp.of(secret, "MD5", 6, 30))
        assertEquals(null, Totp.of(secret, "SHA1", 5, 30))
        assertEquals(null, Totp.of("", "SHA1", 6, 30))
    }

    @Test
    fun linkFieldsLikeThePhonesLibrary() {
        val secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        fun read(vararg fields: Pair<String, String>) = Totp.fromQuery(mapOf("secret" to secret, *fields)::get)
        // Absent: 6 digits, 30 s.
        val plain = read()!!
        assertEquals(6, plain.digits)
        assertEquals(30, plain.period)
        assertEquals("94287082", read("digits" to "8")!!.code(59_000))
        // Present but not a number: refused.
        assertEquals(null, read("digits" to "eight"))
        assertEquals(null, read("digits" to ""))
        assertEquals(null, read("period" to "30s"))
        assertEquals(null, read("digits" to "5"))
        assertEquals(null, read("algorithm" to "MD5"))
        assertEquals(null, Totp.fromQuery(emptyMap<String, String>()::get))
    }
}
