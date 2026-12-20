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
 * Screenshot protection (FLAG_SECURE) and the person's choice to turn it off for a while, until
 * the vault locks, or for good (`keycove_core::vault::screen_capture`).
 *
 * The allowance is sealed by the unlocked vault and kept, as bytes, in the profile's own prefs:
 * rewriting the prefs can't turn the protection off, and anything missing, changed, voided or run
 * out leaves it on. "Until the vault locks" lives only here, in memory. Before unlocking the
 * protection is always on. Turning it off keeps the recent-apps preview hidden
 * (`setRecentsScreenshotEnabled(false)`), which needs Android 13: below that the choice isn't
 * offered, as FLAG_SECURE is the only reliable way to keep the preview blank there.
 */
object ScreenCapture {
    /** Where the protection stands. */
    sealed interface Status {
        data object On : Status
        data class Timed(val untilMs: Long) : Status
        data object UntilLock : Status
        data object Permanent : Status
    }

    /** The choices of the settings row. */
    enum class Choice { On, Minutes15, Hour, UntilLock, Permanent }

    private const val PREF = "capture_allowance"

    /** Whether the phone can let screenshots through while still keeping the recents preview blank. */
    val supported: Boolean get() = Build.VERSION.SDK_INT >= 33

    private val handler = Handler(Looper.getMainLooper())
    private val expiry = Runnable { refresh() }

    private val _status = MutableStateFlow<Status>(Status.On)
    val status: StateFlow<Status> = _status

    /** "Off until the vault locks", chosen since the last unlock. */
    private var untilLock = false

    /** Every Keycove screen that called [dev.xacnio.keycove.keycoveWindow]. */
    private val windows = mutableListOf<WeakReference<Activity>>()

    /** Whether captures are allowed now. */
    val allowed: Boolean get() = _status.value != Status.On

    /** Protects [activity]'s window as the choice stands (checked again now) and follows changes. */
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
        // Opens the record again: an allowance that ran out while away is gone before the screen shows.
        refresh()
        apply(activity)
    }

    /** Reads the stored allowance again (on unlock, on return, when one runs out) and applies it everywhere. */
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
            // Locked, whichever way: "until the vault locks" is over.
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
            // Run out, voided, changed or not one at all: the protection is back on for good.
            prefs.edit().remove(PREF).apply()
            return Status.On
        }
        return when (allowance.mode) {
            "permanent" -> Status.Permanent
            else -> allowance.untilMs?.let { Status.Timed(it) } ?: Status.On
        }
    }

    /**
     * Sets the choice (the vault must be open; ask the person to confirm an Off one first).
     * Throws [uniffi.keycove_mobile.KeycoveException] when the library refuses.
     */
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

    /** The vault locked (or another profile opens): protected until the next unlock. */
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

    /** FLAG_SECURE on, or off with the recents preview still hidden (Android 13+). Debug builds stay capturable, for testing. */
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
