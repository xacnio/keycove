// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import com.google.android.gms.tasks.Tasks
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.CapabilityInfo
import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.PutDataRequest
import com.google.android.gms.wearable.Wearable
import com.google.android.gms.wearable.WearableListenerService
import uniffi.keycove_mobile.WatchBundle
import uniffi.keycove_mobile.watchBundle
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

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
    internal const val PREF = "watch_codes"
    /** Watches that may still keep codes they were told to remove, by node id. */
    private const val PREF_OWED = "watch_clear_owed"
    /** Set once the legacy data item at [CODES] is deleted. */
    private const val PREF_OLD_ITEM_GONE = "watch_data_item_gone"

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private val pushLater = Runnable { worker.execute { push() } }

    /** By node, a digest of what it has: skips resending an unchanged list. Only on [worker]. */
    private val sent = HashMap<String, String>()
    private val sentIcons = HashMap<String, String>()

    private val _removing = MutableStateFlow(false)
    /** A watch out of reach still has to be told to remove its codes. */
    val removing: StateFlow<Boolean> = _removing
    private const val ICON_SIZE = 48u
    /** Per icons message, well below the Data Layer's 100 KB. */
    private const val ICONS_PART = 80_000u
    /** 0 = no cap; icons use as many parts as needed. */
    private const val ICONS_BUDGET = 0u

    fun init(context: Context) {
        app = context.applicationContext
        _removing.value = owed().isNotEmpty()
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

    /** Each profile's own: its codes leave the vault only if whoever opens that vault wants it. */
    var enabled: Boolean
        get() = Profiles.vaultPrefs().getBoolean(PREF, true)
        set(value) {
            Profiles.vaultPrefs().edit().putBoolean(PREF, value).apply()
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
            sent.clear()
            sentIcons.clear()
            val every = runCatching { watches(CapabilityClient.FILTER_ALL) }.getOrDefault(emptyList())
            owe(owed() + every)
            settle()
        }
    }

    private fun owed(): Set<String> = Session.prefs().getStringSet(PREF_OWED, null).orEmpty().toSet()

    private fun owe(nodes: Set<String>) {
        Session.prefs().edit().putStringSet(PREF_OWED, nodes).commit()
        _removing.value = nodes.isNotEmpty()
    }

    /** On [worker]: tells the watches in reach that haven't been told. */
    private fun settle() {
        val waiting = owed()
        if (waiting.isEmpty()) return
        val near = runCatching { watches() }.getOrDefault(emptyList())
        owe(waiting - near.filter { it in waiting && send(it, CLEAR, ByteArray(0)) }.toSet())
    }

    /** A watch came in reach. */
    internal fun appeared() = worker.execute { settle() }

    private fun mayShow() = enabled && Session.state.value == VaultState.Unlocked && Session.stillOpen()

    /**
     * Sends only while unlocked; with no vault or the setting off, tells the watch to clear. On
     * [worker], so a removal asked for meanwhile always comes after it. Blocking.
     */
    internal fun answer(node: String) {
        runCatching {
            worker.submit {
                when {
                    mayShow() -> {
                        val bundle = bundle() ?: return@submit
                        if (mayShow()) deliver(node, bundle)
                    }
                    Session.state.value == VaultState.None || !enabled || node in owed() ->
                        if (send(node, CLEAR, ByteArray(0))) owe(owed() - node)
                }
            }.get(20, TimeUnit.SECONDS)
        }
    }

    /** The new list replaces the old one, so nothing is left to remove. */
    private fun deliver(node: String, bundle: WatchBundle) {
        val codes = bundle.codesJson.toByteArray()
        val digest = MessageDigest.getInstance("SHA-256").digest(codes).joinToString("") { "%02x".format(it) }
        if (sent[node] != digest && send(node, CODES, codes)) {
            sent[node] = digest
            if (node in owed()) owe(owed() - node)
        }
        codes.fill(0)
        if (sentIcons[node] != bundle.set && bundle.parts.all { send(node, ICONS, it) }) sentIcons[node] = bundle.set
    }

    private fun push() {
        if (!mayShow()) return
        // Fails while locked: the watch keeps its list.
        val bundle = bundle() ?: return
        runCatching { watches() }.getOrDefault(emptyList()).forEach { node -> if (mayShow()) deliver(node, bundle) }
        settle()
    }

    /**
     * Codes JSON, then icon parts `{"set", "part", "parts", "icons", "looks", "accent"}` of at most
     * [ICONS_PART] bytes (at least one, for the accent). The watch applies a set once all parts arrive.
     */
    private fun bundle(): WatchBundle? = runCatching { watchBundle(Look.accentRgb, ICON_SIZE, ICONS_BUDGET, ICONS_PART) }.getOrNull()

    /** Blocking. */
    private fun watches(filter: Int = CapabilityClient.FILTER_REACHABLE): List<String> =
        Tasks.await(Wearable.getCapabilityClient(app).getCapability(CAPABILITY, filter), 10, TimeUnit.SECONDS).nodes.map { it.id }

    /** Blocking. Whether the node took it. */
    private fun send(node: String, path: String, data: ByteArray): Boolean =
        runCatching { Tasks.await(Wearable.getMessageClient(app).sendMessage(node, path, data), 10, TimeUnit.SECONDS) }.isSuccess
}

class WatchListener : WearableListenerService() {
    override fun onMessageReceived(event: MessageEvent) {
        if (event.path == WatchSync.REQUEST) WatchSync.answer(event.sourceNodeId)
    }

    override fun onCapabilityChanged(info: CapabilityInfo) = WatchSync.appeared()
}
