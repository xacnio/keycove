// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
import dev.xacnio.keycove.autofill.FillCheck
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

/** Process-wide vault shared by screens and services. Lock rules: the library's `shouldLock`. */
object Session {
    private lateinit var prefs: SharedPreferences
    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val idleCheck = Runnable { checkIdle() }
    private val leaveCheck = Runnable { checkLeft() }

    /** [SystemClock.elapsedRealtime], so deep sleep counts. */
    @Volatile private var lastUse = SystemClock.elapsedRealtime()
    @Volatile private var leftAt: Long? = null

    /** Extra time before leaving counts, while a screen opened for a result is up. */
    @Volatile private var leaveGrace = 0L
    private const val RESULT_GRACE_MS = 5 * 60_000L

    /** Deep sleep so far. It only happens with the screen off, so it tells of a screen-off never delivered. */
    @Volatile private var slept = asleep()
    private const val SLEEP_SLACK_MS = 2_000L

    private fun asleep() = SystemClock.elapsedRealtime() - SystemClock.uptimeMillis()

    /** Set while a screen opened for a result (picker, sign-in) is up: that is not leaving the app yet. */
    @Volatile
    var awaitingResult = false

    private val _state = MutableStateFlow(VaultState.None)
    val state: StateFlow<VaultState> = _state

    /** Not trashed or archived. Lists and counts query the library (`listItems`, `homeCounts`). */
    private val _items = MutableStateFlow<List<Item>>(emptyList())
    val itemList: StateFlow<List<Item>> = _items

    /** Bumped on every reload so the lists query again. */
    private val _revision = MutableStateFlow(0)
    val revision: StateFlow<Int> = _revision

    /** By id (`due`, `soon`, `later`). Computed off the main thread: it opens secrets. */
    private val _renewals = MutableStateFlow<Map<String, String>>(emptyMap())
    val renewalStates: StateFlow<Map<String, String>> = _renewals

    /** The unlocked vault is older than this phone last saw. Shown once. */
    private val _olderVault = MutableStateFlow<RollbackNotice?>(null)
    val olderVault: StateFlow<RollbackNotice?> = _olderVault

    fun dismissOlderVault() {
        _olderVault.value = null
    }

    val defaults: SettingsDefaults by lazy { settingsDefaults() }

    /** Each profile's own: whoever opens one vault doesn't loosen another's lock. */
    private fun lockPrefs(): SharedPreferences = Profiles.vaultPrefs()

    /** 0 locks only with the screen or by hand. */
    var lockMinutes: Int
        get() = lockPrefs().getInt(MINUTES_KEY, defaults.autoLockMinutes.toInt())
        set(value) {
            lockPrefs().edit().putInt(MINUTES_KEY, value).apply()
            touch()
        }

    var lockWithScreen: Boolean
        get() = lockPrefs().getBoolean(SCREEN_KEY, true)
        set(value) = lockPrefs().edit().putBoolean(SCREEN_KEY, value).apply()

    /** 0 locks at once, [NEVER_ON_LEAVE] defers to the other rules. Same key as on iOS. */
    var lockOnLeaveSeconds: Int
        get() = lockPrefs().let { lockOnLeaveSecondsOf(if (it.contains(LEAVE_KEY)) it.getInt(LEAVE_KEY, 0) else null, null) }
        set(value) = lockPrefs().edit().putInt(LEAVE_KEY, value).apply()

    /** Once: the other profiles start from the rules they all shared before. */
    private fun splitProfileRules() {
        if (prefs.getBoolean(SPLIT, false)) return
        for (profile in Profiles.list.value) {
            if (profile.id == Profiles.FIRST) continue
            val own = Profiles.vaultPrefs(profile.id)
            val edit = own.edit()
            for (key in listOf(MINUTES_KEY, LEAVE_KEY)) {
                if (prefs.contains(key) && !own.contains(key)) edit.putInt(key, prefs.getInt(key, 0))
            }
            for (key in listOf(SCREEN_KEY, WatchSync.PREF)) {
                if (prefs.contains(key) && !own.contains(key)) edit.putBoolean(key, prefs.getBoolean(key, true))
            }
            edit.apply()
        }
        prefs.edit().putBoolean(SPLIT, true).apply()
    }

    const val NEVER_ON_LEAVE = -1
    private const val LEAVE_KEY = "lock_on_leave_seconds"
    private const val MINUTES_KEY = "lock_minutes"
    private const val SCREEN_KEY = "lock_with_screen"
    private const val SPLIT = "profile_rules_split"

    private fun policy() = LockPolicy(lockMinutes.coerceAtLeast(0).toUInt(), lockOnLeaveSeconds, lockWithScreen)

    /** 10–90. */
    var clipboardSeconds: Int
        get() = prefs.getInt("clipboard_seconds", defaults.clipboardSeconds.toInt())
        set(value) = prefs.edit().putInt("clipboard_seconds", value).apply()

    /** Blanks pushed after clearing to evict the secret from keyboard histories (Samsung keeps 38). */
    var clipboardHistoryEntries: Int
        get() = prefs.getInt("clipboard_history_entries", CLIPBOARD_HISTORY_DEFAULT)
        set(value) = prefs.edit().putInt("clipboard_history_entries", value).apply()

    const val CLIPBOARD_HISTORY_DEFAULT = 25
    val CLIPBOARD_HISTORY_CHOICES = listOf(0, 25, 40, 60)

    /** 10–60. */
    var revealSeconds: Int
        get() = prefs.getInt("reveal_seconds", defaults.revealSeconds.toInt())
        set(value) = prefs.edit().putInt("reveal_seconds", value).apply()

    /** Fetches only from the login's own site, never an icon service. */
    var fetchSiteIcons: Boolean
        get() = prefs.getBoolean("fetch_site_icons", false)
        set(value) {
            prefs.edit().putBoolean("fetch_site_icons", value).apply()
            if (value) siteIconsSoon() else stopSiteIcons()
        }

    fun init(context: Context) {
        app = context.applicationContext
        prefs = context.getSharedPreferences("keycove", Context.MODE_PRIVATE)
        splitProfileRules()
        val screenOff = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (StoreDemo.active) return
                if (isUnlocked() && shouldLock(policy(), LockEvent.ScreenOff)) lock()
            }
        }
        Look.init(context)
        CloudSync.init(context)
        WatchSync.init(context)
        ContextCompat.registerReceiver(context, screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF), ContextCompat.RECEIVER_NOT_EXPORTED)
        // Process lifecycle debounces, so rotating isn't leaving.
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

    /** [StoreDemo] only: its own prefs, so the real ones are never read or written. */
    fun useStoreDemoPrefs(demo: SharedPreferences) {
        if (BuildConfig.DEBUG) prefs = demo
    }

    fun refresh() {
        // Just opened: nothing counted before holds.
        if (_state.value != VaultState.Unlocked && isUnlocked()) used()
        _state.value = when {
            isUnlocked() -> VaultState.Unlocked
            hasVault() -> VaultState.Locked
            else -> VaultState.None
        }
        LockTileService.refresh(app)
        if (_state.value == VaultState.Unlocked) {
            takeRollbackNotice()?.let { _olderVault.value = it }
            // The store demo's sample vault stays out of profiles, Keystore and sync.
            if (StoreDemo.active) {
                reload()
                ScreenCapture.refresh()
                return
            }
            // Lets the other profiles' sync keep this vault alongside.
            runCatching { Profiles.noteVault() }
            reload()
            touch()
            CloudSync.soon()
            ScreenCapture.refresh()
        } else {
            ScreenCapture.locked()
            Biometric.locked()
            _items.value = emptyList()
            _revision.value++
            _renewals.value = emptyMap()
            if (_state.value == VaultState.None) {
                WatchSync.clear()
                LoginHints.clear()
                FillCheck.clear()
                ExcludedApps.clear()
            }
        }
    }

    fun profileChanged() {
        Look.load()
        CloudSync.profileChanged()
        Renewals.profileChanged()
        // The watch still has the other vault's codes.
        WatchSync.clear()
        refresh()
    }

    /** [quiet] after a sync merged, so no new sync is scheduled. */
    fun reload(quiet: Boolean = false) {
        if (!quiet) CloudSync.soon()
        val every = try {
            items()
        } catch (_: KeycoveException) {
            emptyList()
        }
        _items.value = every.filterNot { it.archived }
        _revision.value++
        // No hints, watch, reminders or network for the store demo's sample vault.
        if (StoreDemo.active) {
            renewalsSoon(every)
            LoginAppIcons.soon(app)
            return
        }
        // A sync may have merged another device's list; also refreshes the locked-state hints.
        NeverSave.refresh()
        ExcludedApps.refresh()
        // For autofill's "Unlock Keycove" while locked.
        LoginHints.refresh()
        renewalsSoon(every)
        Renewals.soon()
        WatchSync.changed()
        siteIconsSoon()
        LoginAppIcons.soon(app)
    }

    /** The library runs one round at a time; the list reloads when icons arrive. */
    fun siteIconsSoon() {
        if (!fetchSiteIcons || !isUnlocked() || StoreDemo.active) return
        thread(name = "keycove-site-icons", isDaemon = true) {
            val given = try {
                uniffi.keycove_mobile.fetchSiteIcons()
            } catch (_: Exception) {
                0u
            }
            if (given > 0u) handler.post { if (isUnlocked()) reload() }
        }
    }

    /** Skipped while no item has a reminder. */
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

    /** Marks as used without touching the modified time. Synced like autofill use. */
    fun recordUse(id: String) {
        try {
            uniffi.keycove_mobile.recordUse(id)
            reload(quiet = true)
        } catch (_: KeycoveException) {
        }
    }

    private fun used() {
        lastUse = SystemClock.elapsedRealtime()
        slept = asleep()
        leftAt = null
    }

    /**
     * Whether a limit has passed without its timer or broadcast: they come late after deep sleep, or
     * while Android holds back a process in the background.
     */
    private fun overdue(): Boolean {
        if (StoreDemo.active) return false
        val rules = policy()
        val now = SystemClock.elapsedRealtime()
        if (shouldLock(rules, LockEvent.Idle(((now - lastUse) / 1000).toULong()))) return true
        if (asleep() - slept > SLEEP_SLACK_MS && shouldLock(rules, LockEvent.ScreenOff)) return true
        return awayMs()?.let { it >= 0 && shouldLock(rules, LockEvent.Left((it / 1000).toULong())) } ?: false
    }

    /** Null while in front; negative within [leaveGrace]. */
    private fun awayMs(): Long? = leftAt?.let { SystemClock.elapsedRealtime() - it - leaveGrace }

    /** The vault is open and may stay so. Changes nothing; any thread. */
    fun stillOpen(): Boolean = isUnlocked() && !overdue()

    /** For services, which run without a screen of ours: locks first if a limit has passed. Main thread. */
    fun open(): Boolean {
        if (!isUnlocked()) return false
        if (overdue()) lock(leaving = true)
        return isUnlocked()
    }

    fun touch() {
        // Use after a limit passed doesn't start it over.
        if (_state.value == VaultState.Unlocked && isUnlocked() && overdue()) return lock(leaving = true)
        lastUse = SystemClock.elapsedRealtime()
        handler.removeCallbacks(idleCheck)
        if (StoreDemo.active) return
        val minutes = lockMinutes
        if (minutes > 0 && isUnlocked()) handler.postDelayed(idleCheck, minutes * 60_000L)
    }

    /** Timers can run late after deep sleep but never early, so re-check and re-arm. */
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

    private fun left() {
        handler.removeCallbacks(leaveCheck)
        if (!isUnlocked() || StoreDemo.active) return
        leftAt = SystemClock.elapsedRealtime()
        leaveGrace = if (awaitingResult) RESULT_GRACE_MS else 0L
        checkLeft()
    }

    private fun checkLeft() {
        handler.removeCallbacks(leaveCheck)
        val away = awayMs() ?: return
        if (!isUnlocked()) return
        if (away < 0) {
            handler.postDelayed(leaveCheck, -away)
        } else if (shouldLock(policy(), LockEvent.Left((away / 1000).toULong()))) {
            lock(leaving = true)
        } else {
            val seconds = lockOnLeaveSeconds
            if (seconds > 0) handler.postDelayed(leaveCheck, (seconds * 1000L - away).coerceAtLeast(1_000L))
        }
    }

    private fun returned() {
        awaitingResult = false
        handler.removeCallbacks(leaveCheck)
        // Also a screen-off this process never heard of.
        if (isUnlocked() && overdue()) return lock(leaving = true)
        leftAt = null
        checkIdle()
        if (isUnlocked()) dev.xacnio.keycove.ui.tools.SectionLock.check()
    }

    /**
     * [leaving]: locked for being away, not by hand or with the screen. A copied secret then stays
     * until its own timer: it was likely copied to be pasted there.
     */
    fun lock(leaving: Boolean = false) {
        handler.removeCallbacks(idleCheck)
        handler.removeCallbacks(leaveCheck)
        leftAt = null
        awaitingResult = false
        if (!leaving) dev.xacnio.keycove.ui.Clipboard.clearPending(app)
        CloudSync.beforeLock()
        uniffi.keycove_mobile.lock()
        dev.xacnio.keycove.ui.home.SiteExpansion.clear()
        dev.xacnio.keycove.ui.home.Category.listSorts.clear()
        dev.xacnio.keycove.ui.Overlays.vaultLocked()
        refresh()
    }

    suspend fun <T> work(block: () -> T): T = withContext(Dispatchers.Default) { block() }
}
