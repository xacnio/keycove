package app.keycove.accessibility

import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.Gravity
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Toast
import app.keycove.Features
import app.keycove.R
import app.keycove.Session
import app.keycove.autofill.domainOf
import app.keycove.ui.Clipboard
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import kotlin.math.abs

/**
 * The floating Keycove button. When a text field of a sign-in form gets the focus in any app or
 * browser, a small button appears at the top right of the screen; tapping it opens Keycove with
 * the logins for that app or site (the browser's address bar tells which site), and the picked
 * one is typed into the form.
 *
 * Works where the autofill service cannot (browsers without autofill support, apps that turn it
 * off). The button is an accessibility overlay, so no "display over other apps" permission is
 * needed.
 */
class KeycoveAccessibilityService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val check = Runnable { evaluate() }
    private var bubble: View? = null
    private var target: Target? = null
    private var homePackages: Set<String> = emptySet()
    private var lastEditable: AccessibilityNodeInfo? = null

    /** Where the button was shown: the app, and the site when it is a browser. */
    data class Target(val packageName: String, val domain: String?)

    /** A login picked in [PickerActivity], to type into the form once it is back in front. */
    private class Pending(val target: Target, val itemId: String, val at: Long)

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        homePackages = packageManager
            .queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0)
            .map { it.activityInfo.packageName }
            .toSet()
    }

    override fun onDestroy() {
        hideBubble()
        if (instance === this) instance = null
        super.onDestroy()
    }

    override fun onInterrupt() = hideBubble()

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        val source = event.packageName?.toString() ?: return
        if (source == packageName) return
        if (event.eventType == AccessibilityEvent.TYPE_VIEW_FOCUSED || event.eventType == AccessibilityEvent.TYPE_VIEW_CLICKED) {
            // Web pages report their fields here; findFocus finds only the page itself.
            event.source?.takeIf { it.isEditable }?.let { lastEditable = it }
        }
        val delay = when (event.eventType) {
            AccessibilityEvent.TYPE_VIEW_FOCUSED, AccessibilityEvent.TYPE_VIEW_CLICKED -> 60L
            AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> 120L
            else -> 300L
        }
        handler.removeCallbacks(check)
        handler.postDelayed(check, delay)
    }

    private fun ignored(packageName: String) =
        packageName == this.packageName || packageName == "com.android.systemui" || packageName == "android" || packageName in homePackages

    private fun evaluate() {
        val root = try {
            rootInActiveWindow
        } catch (_: Exception) {
            null
        }
        val app = root?.packageName?.toString()
        if (root == null || app == null || ignored(app)) {
            // Keycove itself in front (picking a login) keeps the plan to fill.
            if (app != packageName) hideBubble()
            return
        }
        pending?.let { waiting ->
            if (SystemClock.elapsedRealtime() - waiting.at > 20_000) {
                pending = null
            } else if (waiting.target.packageName == app) {
                pending = null
                fill(root, waiting.itemId)
                return
            }
        }
        if (!Features.bubble) {
            hideBubble()
            return
        }
        val focused = focusedField(root)
        debug { "evaluate $app focused=${focused?.className} editable=${focused?.isEditable} password=${focused?.isPassword}" }
        if (focused == null || !focused.isEditable) {
            hideBubble()
            return
        }
        val urlBarIds = Browsers.urlBars[app]
        val urlBar = urlBarIds?.firstNotNullOfOrNull { id -> root.findAccessibilityNodeInfosByViewId("$app:id/$id").firstOrNull() }
        if (urlBar != null && (urlBar == focused || focused.viewIdResourceName?.let { name -> urlBarIds.any { name.endsWith(":id/$it") } } == true)) {
            // Typing an address, not a form.
            hideBubble()
            return
        }
        if (Features.bubbleOnlyLogins && !focused.isPassword && !hasPassword(root)) {
            hideBubble()
            return
        }
        val domain = urlBar?.text?.toString()?.let(::domainOf)
        if (Browsers.isBrowser(app) && domain == null) {
            hideBubble()
            return
        }
        debug { "show for $app $domain" }
        showBubble(Target(app, domain))
    }

    private inline fun debug(message: () -> String) {
        if (app.keycove.BuildConfig.DEBUG) Log.d("Keycove", message())
    }

    /** The text field with the input focus: by the framework, in the tree, or from the last event. */
    private fun focusedField(root: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable }?.let { return it }
        editables(root).firstOrNull { it.isFocused }?.let { return it }
        val last = lastEditable ?: return null
        return last.takeIf { it.refresh() && it.isFocused && it.isEditable && it.packageName == root.packageName }
    }

    private fun hasPassword(root: AccessibilityNodeInfo): Boolean = editables(root).any { it.isPassword }

    /** The editable fields of the window in screen order, at most a few hundred nodes deep. */
    private fun editables(root: AccessibilityNodeInfo): List<AccessibilityNodeInfo> {
        val found = mutableListOf<AccessibilityNodeInfo>()
        val queue = ArrayDeque<AccessibilityNodeInfo>()
        queue.add(root)
        var visited = 0
        while (queue.isNotEmpty() && visited < 1500) {
            val node = queue.removeFirst()
            visited++
            if (node.isEditable && node.isVisibleToUser) found += node
            for (index in 0 until node.childCount) node.getChild(index)?.let(queue::add)
        }
        return found
    }

    // ---- Filling ----

    private fun fill(root: AccessibilityNodeInfo, itemId: String) {
        val login = try {
            credentials(itemId, true)
        } catch (failed: KeycoveException) {
            Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
            return
        }
        Session.touch()
        val fields = editables(root)
        val focused = focusedField(root)
        val password = fields.firstOrNull { it.isPassword }
        val username = when {
            focused != null && !focused.isPassword -> focused
            password != null -> fields.getOrNull(fields.indexOf(password) - 1)?.takeIf { !it.isPassword }
            else -> null
        }
        var filled = false
        if (username != null && login.username.isNotEmpty()) filled = setText(username, login.username) or filled
        if (password != null && login.password.isNotEmpty()) filled = setText(password, login.password) or filled
        if (!filled && focused != null) {
            // A field Keycove could not place: it gets the password if it is one, else the username.
            filled = setText(focused, if (focused.isPassword) login.password else login.username)
        }
        login.totp?.let {
            Clipboard.copy(this, "Code", it, secret = true)
            Toast.makeText(this, R.string.code_copied, Toast.LENGTH_SHORT).show()
        }
        if (!filled) Toast.makeText(this, R.string.could_not_fill, Toast.LENGTH_SHORT).show()
        hideBubble()
    }

    private fun setText(node: AccessibilityNodeInfo, text: String): Boolean {
        node.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
        val arguments = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
        return node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments)
    }

    // ---- The button ----

    @SuppressLint("ClickableViewAccessibility", "InflateParams")
    private fun showBubble(at: Target) {
        target = at
        if (bubble != null) return
        val manager = getSystemService(WindowManager::class.java)
        val view = LayoutInflater.from(this).inflate(R.layout.bubble, null)
        val density = resources.displayMetrics.density
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.END
            x = (12 * density).toInt()
            y = Session.prefs().getInt("bubble_y", (112 * density).toInt())
        }
        val slop = ViewConfiguration.get(this).scaledTouchSlop
        var downY = 0f
        var startY = 0
        var dragged = false
        view.setOnTouchListener { touched, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    downY = event.rawY
                    startY = params.y
                    dragged = false
                    touched.animate().scaleX(0.9f).scaleY(0.9f).setDuration(80).start()
                }
                MotionEvent.ACTION_MOVE -> {
                    val moved = event.rawY - downY
                    if (abs(moved) > slop) dragged = true
                    if (dragged) {
                        params.y = (startY + moved).toInt().coerceAtLeast(0)
                        manager.updateViewLayout(touched, params)
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    touched.animate().scaleX(1f).scaleY(1f).setDuration(120).start()
                    if (dragged) {
                        Session.prefs().edit().putInt("bubble_y", params.y).apply()
                    } else if (event.action == MotionEvent.ACTION_UP) {
                        open()
                    }
                }
            }
            true
        }
        try {
            manager.addView(view, params)
            view.alpha = 0f
            view.scaleX = 0.6f
            view.scaleY = 0.6f
            view.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(160).start()
            bubble = view
        } catch (failed: Exception) {
            Log.w("Keycove", "could not show the button", failed)
        }
    }

    private fun hideBubble() {
        val view = bubble ?: return
        bubble = null
        try {
            getSystemService(WindowManager::class.java).removeView(view)
        } catch (_: Exception) {
        }
    }

    private fun open() {
        val at = target ?: return
        hideBubble()
        startActivity(PickerActivity.intent(this, at.packageName, at.domain).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    companion object {
        private var instance: KeycoveAccessibilityService? = null
        private var pending: Pending? = null

        /** Called by [PickerActivity]: type this login into the form once it is back. */
        fun fillWhenBack(packageName: String, domain: String?, itemId: String) {
            pending = Pending(Target(packageName, domain), itemId, SystemClock.elapsedRealtime())
            instance?.let { service ->
                service.handler.removeCallbacks(service.check)
                service.handler.postDelayed(service.check, 350)
            }
        }
    }
}
