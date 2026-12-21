// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.wear

import android.content.Context
import android.graphics.BitmapFactory
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * An item from the phone. Older phones send only the `otpauth://` link: parsed fields are then
 * empty or 0, [initial] empty (means "?"), [color] 0, [look] empty (else `inset`, `light`, `full`).
 */
data class WatchCode(
    val id: String,
    val title: String,
    val account: String,
    val uri: String,
    val secret: String = "",
    val algorithm: String = "",
    val digits: Int = 0,
    val period: Int = 0,
    val initial: String = "",
    val color: Int = 0,
    val look: String = "",
)

/** Codes encrypted with an Android Keystore AES key; icons and looks (not secret) in plain files. */
object CodeStore {
    private const val PREFS = "codes"
    private const val KEY = "keycove_codes"

    private val _codes = MutableStateFlow<List<WatchCode>>(emptyList())
    val codes: StateFlow<List<WatchCode>> = _codes
    @Volatile private var loaded = false

    private val _icons = MutableStateFlow<Map<String, ImageBitmap>>(emptyMap())
    val icons: StateFlow<Map<String, ImageBitmap>> = _icons
    private val _looks = MutableStateFlow<Map<String, String>>(emptyMap())
    /** Icon placement by id: `inset`, `light`, `full`. */
    val looks: StateFlow<Map<String, String>> = _looks

    private val _accent = MutableStateFlow<Int?>(null)
    /** 0xRRGGBB; null from an older phone (indigo then). */
    val accent: StateFlow<Int?> = _accent

    /** Icon set arriving in parts: its hash and the parts so far. */
    private var incoming: Pair<String, MutableMap<Int, JSONObject>>? = null

    private fun iconsFile(context: Context) = File(context.filesDir, "icons.json")

    /** `{"accent": 0xRRGGBB, "looks": {id: look}}`, beside the icons. */
    private fun lookFile(context: Context) = File(context.filesDir, "look.json")

    fun load(context: Context) {
        if (loaded) return
        loaded = true
        runCatching { _icons.value = decodeIcons(JSONObject(iconsFile(context).readText())) }
        runCatching { readLook(JSONObject(lookFile(context).readText())) }
        val stored = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("data", null) ?: return
        _codes.value = runCatching { parse(decrypt(stored)) }.getOrDefault(emptyList())
    }

    /** The JSON list, or null when the phone cleared it. */
    @Synchronized
    fun save(context: Context, json: String?) {
        loaded = true
        val list = json?.let { runCatching { parse(it) }.getOrNull() } ?: emptyList()
        _codes.value = list
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
        if (json == null || list.isEmpty()) {
            prefs.remove("data")
            if (json == null) {
                incoming = null
                _icons.value = emptyMap()
                _looks.value = emptyMap()
                iconsFile(context).delete()
                lookFile(context).delete()
            }
        } else {
            runCatching { prefs.putString("data", encrypt(json)) }.onFailure { prefs.remove("data") }
        }
        prefs.apply()
    }

    /** Once all parts arrive, the set replaces the icons. */
    @Synchronized
    fun saveIcons(context: Context, message: String) {
        val part = runCatching { JSONObject(message) }.getOrNull() ?: return
        val set = part.optString("set")
        val parts = part.optInt("parts", 1)
        val current = incoming?.takeIf { it.first == set } ?: (set to mutableMapOf<Int, JSONObject>()).also { incoming = it }
        current.second[part.optInt("part")] = part
        if (current.second.size < parts) return
        incoming = null
        val all = JSONObject()
        val looks = JSONObject()
        current.second.values.forEach { got ->
            got.optJSONObject("icons")?.let { map -> map.keys().forEach { all.put(it, map.getString(it)) } }
            got.optJSONObject("looks")?.let { map -> map.keys().forEach { looks.put(it, map.getString(it)) } }
        }
        _icons.value = decodeIcons(all)
        runCatching { iconsFile(context).writeText(all.toString()) }
        // Older phones send neither looks nor accent.
        val look = JSONObject().put("looks", looks)
        if (part.has("accent")) look.put("accent", part.optLong("accent"))
        readLook(look)
        runCatching { lookFile(context).writeText(look.toString()) }
    }

    private fun readLook(look: JSONObject) {
        val looks = look.optJSONObject("looks")
        _looks.value = buildMap { looks?.keys()?.forEach { id -> put(id, looks.optString(id)) } }
        _accent.value = if (look.has("accent")) (look.optLong("accent") and 0xFFFFFF).toInt() else null
    }

    private fun decodeIcons(map: JSONObject): Map<String, ImageBitmap> = buildMap {
        map.keys().forEach { id ->
            runCatching {
                val bytes = Base64.decode(map.getString(id), Base64.DEFAULT)
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { put(id, it.asImageBitmap()) }
            }
        }
    }

    private fun parse(json: String): List<WatchCode> {
        val array = JSONArray(json)
        return List(array.length()) {
            val item = array.getJSONObject(it)
            WatchCode(
                id = item.optString("id"),
                title = item.optString("title"),
                account = item.optString("account"),
                uri = item.optString("uri"),
                secret = item.optString("secret"),
                algorithm = item.optString("algorithm"),
                digits = item.optInt("digits", 0),
                period = item.optInt("period", 0),
                initial = item.optString("initial"),
                color = (item.optLong("color", 0) and 0xFFFFFF).toInt(),
                look = item.optString("look"),
            )
        }
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    private fun encrypt(text: String): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        val sealed = cipher.iv + cipher.doFinal(text.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(sealed, Base64.NO_WRAP)
    }

    private fun decrypt(stored: String): String {
        val sealed = Base64.decode(stored, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, 12))
        return String(cipher.doFinal(sealed, 12, sealed.size - 12), Charsets.UTF_8)
    }
}
