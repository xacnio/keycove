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

/** An item with a one-time code, as the phone sends it. */
data class WatchCode(val id: String, val title: String, val account: String, val uri: String)

/**
 * The codes the phone sent last, kept across restarts encrypted with an AES key in the Android
 * Keystore (it never leaves the watch's secure hardware). The site icons, not secret, sit beside
 * them in a plain file, decoded once into [icons].
 */
object CodeStore {
    private const val PREFS = "codes"
    private const val KEY = "keycove_codes"

    private val _codes = MutableStateFlow<List<WatchCode>>(emptyList())
    val codes: StateFlow<List<WatchCode>> = _codes
    @Volatile private var loaded = false

    private val _icons = MutableStateFlow<Map<String, ImageBitmap>>(emptyMap())
    /** Each item's icon, by id; decoded once, as they arrive or load. */
    val icons: StateFlow<Map<String, ImageBitmap>> = _icons
    /** The parts of an icon set still coming: the set's hash and the parts so far. */
    private var incoming: Pair<String, MutableMap<Int, JSONObject>>? = null

    private fun iconsFile(context: Context) = File(context.filesDir, "icons.json")

    fun load(context: Context) {
        if (loaded) return
        loaded = true
        runCatching { _icons.value = decodeIcons(JSONObject(iconsFile(context).readText())) }
        val stored = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("data", null) ?: return
        _codes.value = runCatching { parse(decrypt(stored)) }.getOrDefault(emptyList())
    }

    /** What came from the phone: the JSON list, or null when it took them away. */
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
                iconsFile(context).delete()
            }
        } else {
            runCatching { prefs.putString("data", encrypt(json)) }.onFailure { prefs.remove("data") }
        }
        prefs.apply()
    }

    /** One part of an icon set from the phone; once all parts are in, the set replaces the icons. */
    @Synchronized
    fun saveIcons(context: Context, message: String) {
        val part = runCatching { JSONObject(message) }.getOrNull() ?: return
        val set = part.optString("set")
        val parts = part.optInt("parts", 1)
        val current = incoming?.takeIf { it.first == set } ?: (set to mutableMapOf<Int, JSONObject>()).also { incoming = it }
        current.second[part.optInt("part")] = part.optJSONObject("icons") ?: JSONObject()
        if (current.second.size < parts) return
        incoming = null
        val all = JSONObject()
        current.second.values.forEach { map -> map.keys().forEach { all.put(it, map.getString(it)) } }
        _icons.value = decodeIcons(all)
        runCatching { iconsFile(context).writeText(all.toString()) }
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
            WatchCode(item.optString("id"), item.optString("title"), item.optString("account"), item.optString("uri"))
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
