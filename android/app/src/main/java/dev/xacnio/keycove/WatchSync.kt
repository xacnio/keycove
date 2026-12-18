package dev.xacnio.keycove

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.util.Base64
import android.os.Handler
import android.os.Looper
import com.google.android.gms.tasks.Tasks
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.PutDataRequest
import com.google.android.gms.wearable.Wearable
import com.google.android.gms.wearable.WearableListenerService
import org.json.JSONArray
import org.json.JSONObject
import uniffi.keycove_mobile.watchCodes
import uniffi.keycove_mobile.WatchCode
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.concurrent.Executors

/**
 * The one-time codes on a paired Wear OS watch (the `wear` module). While the vault is unlocked,
 * the items with a code go as a message (JSON: id, title, account, uri) to the watches that have
 * Keycove (the `keycove_codes` capability). Messages travel encrypted between the paired devices
 * and, unlike data items, are not kept in Play services' storage; the watch keeps its own
 * encrypted copy. Turning it off or removing the vault tells the watch to clear its list.
 * The site icons go apart ([ICONS]), small and in parts under the message size limit.
 */
object WatchSync {
    const val CODES = "/keycove/codes"
    const val CLEAR = "/keycove/clear"
    const val ICONS = "/keycove/icons"
    const val REQUEST = "/keycove/request"
    private const val CAPABILITY = "keycove_codes"
    private const val PREF = "watch_codes"
    /** Set once the data item an earlier version stored at [CODES] is deleted. */
    private const val PREF_OLD_ITEM_GONE = "watch_data_item_gone"

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private val pushLater = Runnable { worker.execute { push() } }

    /** What went to the watches last, not to send the same list again. */
    @Volatile private var sent: String? = null
    /** The icon set's hash that went last. */
    @Volatile private var sentIcons: String? = null
    /** Icons already made small, by item id: (the original's hash, the small one in base64). */
    private val small = HashMap<String, Pair<Int, String>>()
    private const val ICON_SIZE = 48
    /** Each icons message stays under this, well below the Data Layer's 100 KB. */
    private const val ICONS_PART = 80_000

    fun init(context: Context) {
        app = context.applicationContext
        if (!Session.prefs().getBoolean(PREF_OLD_ITEM_GONE, false)) {
            worker.execute {
                runCatching {
                    val uri = Uri.Builder().scheme(PutDataRequest.WEAR_URI_SCHEME).path(CODES).build()
                    Tasks.await(Wearable.getDataClient(app).deleteDataItems(uri))
                    Session.prefs().edit().putBoolean(PREF_OLD_ITEM_GONE, true).apply()
                }
            }
        }
    }

    var enabled: Boolean
        get() = Session.prefs().getBoolean(PREF, true)
        set(value) {
            Session.prefs().edit().putBoolean(PREF, value).apply()
            if (value) changed() else clear()
        }

    /** The list may have changed (unlocked, an item saved or synced): sends it soon. */
    fun changed() {
        if (!enabled) return
        handler.removeCallbacks(pushLater)
        handler.postDelayed(pushLater, 800)
    }

    /** Tells the watches to clear their codes (turned off, or the vault removed). */
    fun clear() {
        handler.removeCallbacks(pushLater)
        worker.execute {
            sent = null
            sentIcons = null
            runCatching { send(watches(), CLEAR, ByteArray(0)) }
        }
    }

    /**
     * A watch opened Keycove and asks for the codes: they go to it only while the vault is
     * unlocked here (locked, it keeps what it has); with no vault or the setting off, it clears.
     */
    internal fun answer(node: String) {
        when {
            Session.state.value == VaultState.Unlocked && enabled -> {
                val codes = runCatching { watchCodes() }.getOrNull() ?: return
                runCatching { send(listOf(node), CODES, codesJson(codes).toByteArray()) }
                runCatching { iconParts(codes).second.forEach { send(listOf(node), ICONS, it) } }
            }
            Session.state.value == VaultState.None || !enabled ->
                runCatching { send(listOf(node), CLEAR, ByteArray(0)) }
        }
    }

    private fun push() {
        if (!enabled) return
        // Fails while locked: the watch keeps what it has.
        val codes = runCatching { watchCodes() }.getOrNull() ?: return
        val json = codesJson(codes)
        val (iconsHash, parts) = runCatching { iconParts(codes) }.getOrElse { return }
        if (json == sent && iconsHash == sentIcons) return
        runCatching {
            val nodes = watches()
            if (json != sent && send(nodes, CODES, json.toByteArray()) > 0) sent = json
            if (iconsHash != sentIcons && parts.all { send(nodes, ICONS, it) > 0 }) sentIcons = iconsHash
        }
    }

    private fun codesJson(codes: List<WatchCode>): String =
        JSONArray().apply {
            codes.forEach { code ->
                put(JSONObject().put("id", code.id).put("title", code.title).put("account", code.account).put("uri", code.uri))
            }
        }.toString()

    /**
     * The icons at [ICON_SIZE] px, as messages of a JSON map id → base64 under [ICONS_PART]
     * bytes each: `{"set": hash, "part": i, "parts": n, "icons": {...}}`. The watch takes a set
     * once it has all its parts. Also the set's hash, to send it only when it changed.
     */
    private fun iconParts(codes: List<WatchCode>): Pair<String, List<ByteArray>> {
        val icons = LinkedHashMap<String, String>()
        synchronized(small) {
            small.keys.retainAll(codes.map { it.id }.toSet())
            for (code in codes) {
                val original = code.icon ?: continue
                val hash = original.hashCode()
                val made = small[code.id]?.takeIf { it.first == hash }?.second
                    ?: shrink(original)?.also { small[code.id] = hash to it }
                    ?: continue
                icons[code.id] = made
            }
        }
        val digest = MessageDigest.getInstance("SHA-256")
        icons.forEach { (id, icon) -> digest.update("$id=$icon;".toByteArray()) }
        val set = digest.digest().joinToString("") { "%02x".format(it) }.take(16)

        val maps = mutableListOf(JSONObject())
        var size = 0
        for ((id, icon) in icons) {
            val entry = id.length + icon.length + 8
            if (size + entry > ICONS_PART - 200 && maps.last().length() > 0) {
                maps += JSONObject()
                size = 0
            }
            maps.last().put(id, icon)
            size += entry
        }
        val parts = maps.mapIndexed { index, map ->
            JSONObject().put("set", set).put("part", index).put("parts", maps.size).put("icons", map).toString().toByteArray()
        }
        return set to parts
    }

    /** An item's icon (base64) at [ICON_SIZE] px: WebP, or PNG when it has see-through parts. */
    private fun shrink(base64: String): String? = runCatching {
        val bytes = Base64.decode(base64.trim(), Base64.DEFAULT)
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
        val scale = ICON_SIZE.toFloat() / maxOf(decoded.width, decoded.height)
        val bitmap = if (scale < 1f) {
            Bitmap.createScaledBitmap(decoded, maxOf(1, (decoded.width * scale).toInt()), maxOf(1, (decoded.height * scale).toInt()), true)
        } else {
            decoded
        }
        val out = ByteArrayOutputStream()
        if (seeThrough(bitmap)) {
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
        } else {
            @Suppress("DEPRECATION")
            val webp = if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP
            bitmap.compress(webp, 80, out)
        }
        Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
    }.getOrNull()

    private fun seeThrough(bitmap: Bitmap): Boolean {
        if (!bitmap.hasAlpha()) return false
        val pixels = IntArray(bitmap.width * bitmap.height)
        bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
        return pixels.any { (it ushr 24) != 0xff }
    }

    /** Blocking: the reachable watches with Keycove. */
    private fun watches(): List<String> =
        Tasks.await(Wearable.getCapabilityClient(app).getCapability(CAPABILITY, CapabilityClient.FILTER_REACHABLE)).nodes.map { it.id }

    /** Blocking: sends to each node; how many took it. */
    private fun send(nodes: List<String>, path: String, data: ByteArray): Int {
        val client = Wearable.getMessageClient(app)
        return nodes.count { node -> runCatching { Tasks.await(client.sendMessage(node, path, data)) }.isSuccess }
    }
}

/** Answers a watch asking for the codes ([WatchSync.answer]). */
class WatchListener : WearableListenerService() {
    override fun onMessageReceived(event: MessageEvent) {
        if (event.path == WatchSync.REQUEST) WatchSync.answer(event.sourceNodeId)
    }
}
