package dev.xacnio.keycove

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.SharedPreferences
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat
import dev.xacnio.keycove.sync.CloudSync
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.hasVault
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.items

enum class VaultState { None, Locked, Unlocked }

/**
 * The vault as the whole app sees it: the screens, the autofill service and the accessibility
 * service share one unlocked vault (it lives in the Rust library for the process). Locks after
 * a while without use and when the screen turns off.
 */
object Session {
    private lateinit var prefs: SharedPreferences
    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val lockLater = Runnable { lock() }

    private val _state = MutableStateFlow(VaultState.None)
    val state: StateFlow<VaultState> = _state

    private val _items = MutableStateFlow<List<Item>>(emptyList())
    val itemList: StateFlow<List<Item>> = _items

    /** Minutes without use before locking; 0 locks only with the screen or by hand. */
    var lockMinutes: Int
        get() = prefs.getInt("lock_minutes", 5)
        set(value) {
            prefs.edit().putInt("lock_minutes", value).apply()
            touch()
        }

    var lockWithScreen: Boolean
        get() = prefs.getBoolean("lock_with_screen", true)
        set(value) = prefs.edit().putBoolean("lock_with_screen", value).apply()

    fun init(context: Context) {
        app = context.applicationContext
        prefs = context.getSharedPreferences("keycove", Context.MODE_PRIVATE)
        val screenOff = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (lockWithScreen) lock()
            }
        }
        Look.init(context)
        CloudSync.init(context)
        WatchSync.init(context)
        ContextCompat.registerReceiver(context, screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF), ContextCompat.RECEIVER_NOT_EXPORTED)
        refresh()
    }

    fun prefs(): SharedPreferences = prefs

    /** Reads the state from the library again (after creating, joining or unlocking). */
    fun refresh() {
        _state.value = when {
            isUnlocked() -> VaultState.Unlocked
            hasVault() -> VaultState.Locked
            else -> VaultState.None
        }
        if (_state.value == VaultState.Unlocked) {
            reload()
            touch()
            Biometric.enroll(app)
            CloudSync.soon()
        } else {
            _items.value = emptyList()
            // The vault removed from this phone: off the watch too.
            if (_state.value == VaultState.None) WatchSync.clear()
        }
    }

    /** The list again, after an item changed (here: sync it soon; [quiet] after a sync merged). */
    fun reload(quiet: Boolean = false) {
        if (!quiet) CloudSync.soon()
        _items.value = try {
            items()
        } catch (_: KeycoveException) {
            emptyList()
        }
        WatchSync.changed()
    }

    /** Counts as use: the idle lock starts again. */
    fun touch() {
        handler.removeCallbacks(lockLater)
        val minutes = lockMinutes
        if (minutes > 0 && isUnlocked()) handler.postDelayed(lockLater, minutes * 60_000L)
    }

    fun lock() {
        handler.removeCallbacks(lockLater)
        CloudSync.beforeLock()
        uniffi.keycove_mobile.lock()
        refresh()
    }

    /** Runs slow vault work (key derivation, files) off the main thread. */
    suspend fun <T> work(block: () -> T): T = withContext(Dispatchers.Default) { block() }
}
