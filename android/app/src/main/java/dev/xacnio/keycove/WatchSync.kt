// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
 * One-time codes for paired Wear OS watches. Sent as messages, not data items: encrypted in
 * transit and not kept in Play services' storage. Icons go separately in parts under the size limit.
 */
object WatchSync {
    const val CODES = "/keycove/codes"
    const val CLEAR = "/keycove/clear"
    const val ICONS = "/keycove/icons"
    const val REQUEST = "/keycove/request"
    private const val CAPABILITY = "keycove_codes"
    private const val PREF = "watch_codes"
    /** Set once the legacy data item at [CODES] is deleted. */
    private const val PREF_OLD_ITEM_GONE = "watch_data_item_gone"

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private val pushLater = Runnable { worker.execute { push() } }

    /** Skips resending an unchanged list. */
    @Volatile private var sent: String? = null
    @Volatile private var sentIcons: String? = null
    private const val ICON_SIZE = 48u
    /** Per icons message, well below the Data Layer's 100 KB. */
    private const val ICONS_PART = 80_000u
    /** 0 = no cap; icons use as many parts as needed. */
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

    fun changed() {
        if (!enabled) return
        handler.removeCallbacks(pushLater)
        handler.postDelayed(pushLater, 800)
    }

    fun clear() {
        handler.removeCallbacks(pushLater)
        worker.execute {
            sent = null
            sentIcons = null
            runCatching { send(watches(), CLEAR, ByteArray(0)) }
        }
    }

    /** Sends only while unlocked; with no vault or the setting off, tells the watch to clear. */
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
        // Fails while locked: the watch keeps its list.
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
     * Codes JSON, then icon parts `{"set", "part", "parts", "icons", "looks", "accent"}` of at most
     * [ICONS_PART] bytes (at least one, for the accent). The watch applies a set once all parts arrive.
     */
    private fun bundle(): WatchBundle? = runCatching { watchBundle(Look.accentRgb, ICON_SIZE, ICONS_BUDGET, ICONS_PART) }.getOrNull()

    /** Blocking. */
    private fun watches(): List<String> =
        Tasks.await(Wearable.getCapabilityClient(app).getCapability(CAPABILITY, CapabilityClient.FILTER_REACHABLE)).nodes.map { it.id }

    /** Blocking. Returns how many nodes took it. */
    private fun send(nodes: List<String>, path: String, data: ByteArray): Int {
        val client = Wearable.getMessageClient(app)
        return nodes.count { node -> runCatching { Tasks.await(client.sendMessage(node, path, data)) }.isSuccess }
    }
}

class WatchListener : WearableListenerService() {
    override fun onMessageReceived(event: MessageEvent) {
        if (event.path == WatchSync.REQUEST) WatchSync.answer(event.sourceNodeId)
    }
}
