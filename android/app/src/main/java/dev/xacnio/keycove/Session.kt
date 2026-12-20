package dev.xacnio.keycove

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.SharedPreferences
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ProcessLifecycleOwner
import dev.xacnio.keycove.autofill.ExcludedApps
import dev.xacnio.keycove.autofill.LoginHints
import dev.xacnio.keycove.autofill.NeverSave
import dev.xacnio.keycove.sync.CloudSync
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.RollbackNotice
import uniffi.keycove_mobile.takeRollbackNotice
import uniffi.keycove_mobile.hasVault
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.items
import uniffi.keycove_mobile.renewals
import uniffi.keycove_mobile.stopSiteIcons
import kotlin.concurrent.thread
import uniffi.keycove_mobile.SettingsDefaults
import uniffi.keycove_mobile.settingsDefaults
import uniffi.keycove_mobile.LockEvent
import uniffi.keycove_mobile.LockPolicy
import uniffi.keycove_mobile.lockOnLeaveSecondsOf
import uniffi.keycove_mobile.shouldLock

enum class VaultState { None, Locked, Unlocked }

/**
 * The vault as the whole app sees it: the screens, the autofill service and the accessibility
 * service share one unlocked vault (it lives in the Rust library for the process). Locks after
 * a while without use, a while after leaving the app, and when the screen turns off: when is the
 * library's lock policy (`shouldLock`), the same on every device.
 */
object Session {
    private lateinit var prefs: SharedPreferences
    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val idleCheck = Runnable { checkIdle() }
    private val leaveCheck = Runnable { checkLeft() }

    /** When the vault was last used, and when the app was left ([SystemClock.elapsedRealtime], deep sleep included). */
    private var lastUse = SystemClock.elapsedRealtime()
    private var leftAt: Long? = null

    /**
     * Set while a screen Keycove opened for a result (a file picker, a sign-in) is up: going there
     * is not leaving the app. Cleared when the app shows again.
     */
    @Volatile
    var awaitingResult = false

    private val _state = MutableStateFlow(VaultState.None)
    val state: StateFlow<VaultState> = _state

    /**
     * The everyday items: not trashed and not archived, for the screens that look items up (a
     * site's logins, the pickers, the tools). The lists and their counts ask the library itself
     * (`listItems`, `homeCounts`), which leaves the same items out.
     */
    private val _items = MutableStateFlow<List<Item>>(emptyList())
    val itemList: StateFlow<List<Item>> = _items

    /** Goes up whenever the vault's items were read again: the lists ask the library again then. */
    private val _revision = MutableStateFlow(0)
    val revision: StateFlow<Int> = _revision

    /**
     * Where each item's renewal reminder stands, by id (`due`, `soon`, `later`), for the badge on
     * list rows. Read on a background thread after each reload: working it out opens secrets.
     */
    private val _renewals = MutableStateFlow<Map<String, String>>(emptyMap())
    val renewalStates: StateFlow<Map<String, String>> = _renewals

    /** The vault just unlocked is an older copy than this phone last saw (shown once, then cleared). */
    private val _olderVault = MutableStateFlow<RollbackNotice?>(null)
    val olderVault: StateFlow<RollbackNotice?> = _olderVault

    fun dismissOlderVault() {
        _olderVault.value = null
    }

    /** The settings' defaults and choices, the library's (the same on every device). */
    val defaults: SettingsDefaults by lazy { settingsDefaults() }

    /** Minutes without use before locking; 0 locks only with the screen or by hand. */
    var lockMinutes: Int
        get() = prefs.getInt("lock_minutes", defaults.autoLockMinutes.toInt())
        set(value) {
            prefs.edit().putInt("lock_minutes", value).apply()
            touch()
        }

    /** Locks as soon as the screen turns off (on its own here: it never meant "on leaving"). */
    var lockWithScreen: Boolean
        get() = prefs.getBoolean("lock_with_screen", true)
        set(value) = prefs.edit().putBoolean("lock_with_screen", value).apply()

    /**
     * Seconds after leaving the app before the vault locks: 0 at once, [NEVER_ON_LEAVE] only by the
     * other rules. The iPhone's setting and key; unset, the library's default (a minute).
     */
    var lockOnLeaveSeconds: Int
        get() = lockOnLeaveSecondsOf(if (prefs.contains(LEAVE_KEY)) prefs.getInt(LEAVE_KEY, 0) else null, null)
        set(value) = prefs.edit().putInt(LEAVE_KEY, value).apply()

    const val NEVER_ON_LEAVE = -1
    private const val LEAVE_KEY = "lock_on_leave_seconds"

    private fun policy() = LockPolicy(lockMinutes.coerceAtLeast(0).toUInt(), lockOnLeaveSeconds, lockWithScreen)

    /** Seconds before a copied secret is cleared from the clipboard (as on the desktop: 10–90). */
    var clipboardSeconds: Int
        get() = prefs.getInt("clipboard_seconds", defaults.clipboardSeconds.toInt())
        set(value) = prefs.edit().putInt("clipboard_seconds", value).apply()

    /**
     * After clearing a secret, how many blank entries push it out of keyboards' clipboard histories
     * (Samsung Keyboard keeps sensitive copies too, up to 38). 0: off. One of [CLIPBOARD_HISTORY_CHOICES].
     */
    var clipboardHistoryEntries: Int
        get() = prefs.getInt("clipboard_history_entries", CLIPBOARD_HISTORY_DEFAULT)
        set(value) = prefs.edit().putInt("clipboard_history_entries", value).apply()

    const val CLIPBOARD_HISTORY_DEFAULT = 25
    val CLIPBOARD_HISTORY_CHOICES = listOf(0, 25, 40, 60)

    /** Seconds before a revealed password is hidden again (10–60). */
    var revealSeconds: Int
        get() = prefs.getInt("reveal_seconds", defaults.revealSeconds.toInt())
        set(value) = prefs.edit().putInt("reveal_seconds", value).apply()

    /**
     * "Download missing icons from sites", as on the desktop (off until turned on): logins without
     * an icon get one from their own site, never from an icon service.
     */
    var fetchSiteIcons: Boolean
        get() = prefs.getBoolean("fetch_site_icons", false)
        set(value) {
            prefs.edit().putBoolean("fetch_site_icons", value).apply()
            if (value) siteIconsSoon() else stopSiteIcons()
        }

    fun init(context: Context) {
        app = context.applicationContext
        prefs = context.getSharedPreferences("keycove", Context.MODE_PRIVATE)
        val screenOff = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (isUnlocked() && shouldLock(policy(), LockEvent.ScreenOff)) lock()
            }
        }
        Look.init(context)
        CloudSync.init(context)
        WatchSync.init(context)
        ContextCompat.registerReceiver(context, screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF), ContextCompat.RECEIVER_NOT_EXPORTED)
        // Every Keycove screen gone (the system waits a moment, so rotating isn't leaving), and back.
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            LifecycleEventObserver { _, event ->
                when (event) {
                    Lifecycle.Event.ON_STOP -> left()
                    Lifecycle.Event.ON_START -> returned()
                    else -> {}
                }
            },
        )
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
        LockTileService.refresh(app)
        if (_state.value == VaultState.Unlocked) {
            takeRollbackNotice()?.let { _olderVault.value = it }
            // Its id in the profile list, so the other profiles' sync keeps it alongside.
            runCatching { Profiles.noteVault() }
            reload()
            touch()
            Biometric.enroll(app)
            CloudSync.soon()
            // Screenshots let through again if the person turned the protection off (checked anew each time).
            ScreenCapture.refresh()
        } else {
            ScreenCapture.locked()
            _items.value = emptyList()
            _revision.value++
            _renewals.value = emptyMap()
            // The vault removed from this phone: off the watch too.
            if (_state.value == VaultState.None) {
                WatchSync.clear()
                LoginHints.clear()
                ExcludedApps.clear()
            }
        }
    }

    /**
     * After a profile switch (the vault locked, the library pointed at the new profile's folder):
     * that profile's look and sync, and its unlock screen or setup.
     */
    fun profileChanged() {
        Look.load()
        CloudSync.profileChanged()
        Renewals.profileChanged()
        refresh()
    }

    /** The list again, after an item changed (here: sync it soon; [quiet] after a sync merged). */
    fun reload(quiet: Boolean = false) {
        if (!quiet) CloudSync.soon()
        val every = try {
            items()
        } catch (_: KeycoveException) {
            emptyList()
        }
        _items.value = every.filterNot { it.archived }
        _revision.value++
        // The never-save list (a sync may have merged another device's), and its hints for while locked.
        NeverSave.refresh()
        // The apps Keycove stays out of, and their hints for while locked.
        ExcludedApps.refresh()
        // Where the vault has logins, for autofill's "Unlock Keycove" while locked.
        LoginHints.refresh()
        renewalsSoon(every)
        Renewals.soon()
        WatchSync.changed()
        siteIconsSoon()
        // Logins of installed apps take the app's icon (local, no setting needed).
        LoginAppIcons.soon(app)
    }

    /**
     * With [fetchSiteIcons] on, asks the sites of logins without an icon for one, on a background
     * thread (the library runs one round at a time); the list is read again when icons arrived.
     */
    fun siteIconsSoon() {
        if (!fetchSiteIcons || !isUnlocked()) return
        thread(name = "keycove-site-icons", isDaemon = true) {
            val given = try {
                uniffi.keycove_mobile.fetchSiteIcons()
            } catch (_: Exception) {
                0u
            }
            if (given > 0u) handler.post { if (isUnlocked()) reload() }
        }
    }

    /** Reads where the reminders stand, off the main thread; skipped while no item has one. */
    private fun renewalsSoon(every: List<Item>) {
        if (every.none { it.renewEveryDays != null && !it.archived }) {
            _renewals.value = emptyMap()
            return
        }
        thread(name = "keycove-renewals", isDaemon = true) {
            val states = try {
                renewals().associate { it.item.id to it.renewal.state }
            } catch (_: Exception) {
                return@thread
            }
            handler.post { if (isUnlocked()) _renewals.value = states }
        }
    }

    /**
     * An item's value was copied: it counts as used ("Recently used") without changing when it was
     * last changed. Synced with the next sync, as autofill's use is.
     */
    fun recordUse(id: String) {
        try {
            uniffi.keycove_mobile.recordUse(id)
            reload(quiet = true)
        } catch (_: KeycoveException) {
        }
    }

    /** Counts as use: the idle lock starts again. */
    fun touch() {
        lastUse = SystemClock.elapsedRealtime()
        handler.removeCallbacks(idleCheck)
        val minutes = lockMinutes
        if (minutes > 0 && isUnlocked()) handler.postDelayed(idleCheck, minutes * 60_000L)
    }

    /** Locks when unused for long enough; otherwise looks again when it would be (a timer can run late after deep sleep, never early). */
    private fun checkIdle() {
        handler.removeCallbacks(idleCheck)
        if (!isUnlocked()) return
        val unused = SystemClock.elapsedRealtime() - lastUse
        if (shouldLock(policy(), LockEvent.Idle((unused / 1000).toULong()))) {
            lock()
        } else if (lockMinutes > 0) {
            handler.postDelayed(idleCheck, (lockMinutes * 60_000L - unused).coerceAtLeast(1_000L))
        }
    }

    /** The app went to the background: locks now, or once away for the chosen time. */
    private fun left() {
        handler.removeCallbacks(leaveCheck)
        if (!isUnlocked() || awaitingResult) return
        leftAt = SystemClock.elapsedRealtime()
        checkLeft()
    }

    private fun checkLeft() {
        handler.removeCallbacks(leaveCheck)
        val at = leftAt ?: return
        if (!isUnlocked()) return
        val away = SystemClock.elapsedRealtime() - at
        if (shouldLock(policy(), LockEvent.Left((away / 1000).toULong()))) {
            leftAt = null
            lock()
        } else {
            val seconds = lockOnLeaveSeconds
            if (seconds > 0) handler.postDelayed(leaveCheck, (seconds * 1000L - away).coerceAtLeast(1_000L))
        }
    }

    /** A Keycove screen shows again: locks if it was away (or unused) too long, else carries on. */
    private fun returned() {
        awaitingResult = false
        handler.removeCallbacks(leaveCheck)
        val at = leftAt
        leftAt = null
        if (at != null && isUnlocked()) {
            val away = SystemClock.elapsedRealtime() - at
            if (shouldLock(policy(), LockEvent.Left((away / 1000).toULong()))) {
                lock()
                return
            }
        }
        checkIdle()
    }

    fun lock() {
        handler.removeCallbacks(idleCheck)
        handler.removeCallbacks(leaveCheck)
        leftAt = null
        CloudSync.beforeLock()
        uniffi.keycove_mobile.lock()
        // The lists' open site groups last as long as the vault is open.
        dev.xacnio.keycove.ui.home.SiteExpansion.clear()
        dev.xacnio.keycove.ui.home.Category.listSorts.clear()
        refresh()
    }

    /** Runs slow vault work (key derivation, files) off the main thread. */
    suspend fun <T> work(block: () -> T): T = withContext(Dispatchers.Default) { block() }
}
