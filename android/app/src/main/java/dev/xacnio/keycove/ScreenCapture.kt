// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.app.Activity
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.view.WindowManager
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.openCaptureAllowance
import uniffi.keycove_mobile.revokeCaptureAllowances
import uniffi.keycove_mobile.sealCaptureAllowance
import java.lang.ref.WeakReference

/**
 * FLAG_SECURE and the user's temporary or permanent opt-out (`keycove_core::vault::screen_capture`).
 * The allowance is sealed by the unlocked vault, so editing prefs can't disable protection; anything
 * missing, changed or expired leaves it on. Opt-out needs Android 13 for
 * `setRecentsScreenshotEnabled(false)`: below that FLAG_SECURE is the only way to blank recents.
 */
object ScreenCapture {
    sealed interface Status {
        data object On : Status
        data class Timed(val untilMs: Long) : Status
        data object UntilLock : Status
        data object Permanent : Status
    }

    enum class Choice { On, Minutes15, Hour, UntilLock, Permanent }

    private const val PREF = "capture_allowance"

    val supported: Boolean get() = Build.VERSION.SDK_INT >= 33

    private val handler = Handler(Looper.getMainLooper())
    private val expiry = Runnable { refresh() }

    private val _status = MutableStateFlow<Status>(Status.On)
    val status: StateFlow<Status> = _status

    private var untilLock = false

    private val windows = mutableListOf<WeakReference<Activity>>()

    val allowed: Boolean get() = _status.value != Status.On

    /** Applies the current choice and follows changes. */
    fun attach(activity: FragmentActivity) {
        synchronized(windows) {
            windows.removeAll { it.get().let { shown -> shown == null || shown === activity } }
            windows += WeakReference(activity)
        }
        activity.lifecycle.addObserver(
            LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_DESTROY) synchronized(windows) { windows.removeAll { it.get().let { shown -> shown == null || shown === activity } } }
            },
        )
        // An allowance that expired while away is gone before the screen shows.
        refresh()
        apply(activity)
    }

    fun refresh() {
        handler.removeCallbacks(expiry)
        val next = read()
        if (next is Status.Timed) {
            handler.postDelayed(expiry, (next.untilMs - System.currentTimeMillis()).coerceIn(1_000L, 60_000L))
        }
        val changed = next != _status.value
        _status.value = next
        if (changed) applyAll()
    }

    private fun read(): Status {
        if (!isUnlocked()) {
            untilLock = false
            return Status.On
        }
        if (!supported) return Status.On
        if (untilLock) return Status.UntilLock
        val prefs = Profiles.vaultPrefs()
        val stored = prefs.getString(PREF, null) ?: return Status.On
        val bytes = runCatching { Base64.decode(stored, Base64.NO_WRAP) }.getOrNull()
        val allowance = bytes?.let { runCatching { openCaptureAllowance(it) }.getOrNull() }
        if (allowance == null) {
            // Expired, voided, changed or invalid: protection back on.
            prefs.edit().remove(PREF).apply()
            return Status.On
        }
        return when (allowance.mode) {
            "permanent" -> Status.Permanent
            else -> allowance.untilMs?.let { Status.Timed(it) } ?: Status.On
        }
    }

    /** Confirm Off choices first. Throws [uniffi.keycove_mobile.KeycoveException] if refused. */
    fun choose(choice: Choice) {
        val prefs = Profiles.vaultPrefs()
        when (choice) {
            Choice.On, Choice.UntilLock -> {
                revokeCaptureAllowances()
                prefs.edit().remove(PREF).commit()
                untilLock = choice == Choice.UntilLock
            }
            Choice.Minutes15, Choice.Hour, Choice.Permanent -> {
                val until = when (choice) {
                    Choice.Minutes15 -> System.currentTimeMillis() + 15 * 60_000L
                    Choice.Hour -> System.currentTimeMillis() + 60 * 60_000L
                    else -> null
                }
                val sealed = sealCaptureAllowance(if (until == null) "permanent" else "timed", until)
                prefs.edit().putString(PREF, Base64.encodeToString(sealed, Base64.NO_WRAP)).commit()
                untilLock = false
            }
        }
        refresh()
    }

    fun locked() {
        untilLock = false
        handler.removeCallbacks(expiry)
        val changed = _status.value != Status.On
        _status.value = Status.On
        if (changed) applyAll()
    }

    private fun applyAll() {
        val shown = synchronized(windows) {
            windows.removeAll { it.get() == null }
            windows.mapNotNull { it.get() }
        }
        shown.forEach { activity -> activity.runOnUiThread { apply(activity) } }
    }

    /** Debug builds stay capturable. */
    private fun apply(activity: Activity) {
        if (BuildConfig.DEBUG || activity.isDestroyed) return
        val window = activity.window ?: return
        if (supported) activity.setRecentsScreenshotEnabled(false)
        if (allowed && supported) {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
    }
}
