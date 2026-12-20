package dev.xacnio.keycove

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import com.google.android.gms.tasks.Tasks
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.PutDataRequest
import com.google.android.gms.wearable.Wearable
import com.google.android.gms.wearable.WearableListenerService
import uniffi.keycove_mobile.WatchBundle
import uniffi.keycove_mobile.watchBundle
import java.util.concurrent.Executors

/**
 * The one-time codes on a paired Wear OS watch (the `wear` module). While the vault is unlocked,
 * the items with a code go as a message (the library's JSON: id, title, account, uri and the
 * parsed secret, algorithm, digits, period) to the watches that have
 * Keycove (the `keycove_codes` capability). Messages travel encrypted between the paired devices
 * and, unlike data items, are not kept in Play services' storage; the watch keeps its own
 * encrypted copy. Turning it off or removing the vault tells the watch to clear its list.
 * The site icons go apart ([ICONS]), small and in parts under the message size limit, with each
 * code's icon look and the accent colour. What goes is the library's (`watchBundle`, one read of
 * the vault), the same as the Apple Watch gets: each code's letter, tile colour and icon look.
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
    /** The icon set's hash (icons, looks and accent) that went last. */
    @Volatile private var sentIcons: String? = null
    private const val ICON_SIZE = 48u
    /** Each icons message stays under this, well below the Data Layer's 100 KB. */
    private const val ICONS_PART = 80_000u
    /** No cap on the icons in all: they go in as many parts as they need. */
    private const val ICONS_BUDGET = 0u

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
                val bundle = bundle() ?: return
                runCatching { send(listOf(node), CODES, bundle.codesJson.toByteArray()) }
                runCatching { bundle.parts.forEach { send(listOf(node), ICONS, it) } }
            }
            Session.state.value == VaultState.None || !enabled ->
                runCatching { send(listOf(node), CLEAR, ByteArray(0)) }
        }
    }

    private fun push() {
        if (!enabled) return
        // Fails while locked: the watch keeps what it has.
        val bundle = bundle() ?: return
        val json = bundle.codesJson
        if (json == sent && bundle.set == sentIcons) return
        runCatching {
            val nodes = watches()
            if (json != sent && send(nodes, CODES, json.toByteArray()) > 0) sent = json
            if (bundle.set != sentIcons && bundle.parts.all { send(nodes, ICONS, it) > 0 }) sentIcons = bundle.set
        }
    }

    /**
     * The codes and the icon messages in one read of the vault (null while locked): the codes'
     * JSON, then `{"set", "part", "parts", "icons", "looks", "accent"}` parts of at most
     * [ICONS_PART] bytes (always at least one, for the accent). The watch takes a set once it has
     * all its parts; [WatchBundle.set] changes with the icons, the looks or the accent.
     */
    private fun bundle(): WatchBundle? = runCatching { watchBundle(Look.accentRgb, ICON_SIZE, ICONS_BUDGET, ICONS_PART) }.getOrNull()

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
