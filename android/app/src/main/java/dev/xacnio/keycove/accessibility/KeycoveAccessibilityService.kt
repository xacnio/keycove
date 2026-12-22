// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.accessibility

import dev.xacnio.keycove.Look
import androidx.compose.ui.graphics.toArgb
import android.graphics.drawable.GradientDrawable
import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.Intent
import android.content.res.Configuration
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.DisplayMetrics
import android.util.Log
import android.util.TypedValue
import android.view.Display
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.animation.PathInterpolator
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import android.widget.ImageView
import android.widget.TextView
import android.widget.Toast
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.autofill.AppLinking
import dev.xacnio.keycove.autofill.ExcludedApps
import dev.xacnio.keycove.autofill.FillCheck
import dev.xacnio.keycove.autofill.pageOf
import dev.xacnio.keycove.autofill.placeName
import dev.xacnio.keycove.autofill.placeOf
import dev.xacnio.keycove.ui.Clipboard
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.findLogins
import android.text.InputType
import dev.xacnio.keycove.Problems
import uniffi.keycove_mobile.items
import java.util.Locale
import kotlin.math.abs
import uniffi.keycove_mobile.formFieldKind

/**
 * Floating fill button for sign-in fields in any app or browser, where the autofill service can't
 * reach. An accessibility overlay, so no "display over other apps" permission is needed.
 */
class KeycoveAccessibilityService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val check = Runnable {
        checkAt = 0L
        evaluate()
    }
    /** Uptime of the pending [check]; 0 when none. */
    private var checkAt = 0L
    /** When the waiting check was first asked for. */
    private var checkSince = 0L
    private var bubble: View? = null
    private var bubbleParams: WindowManager.LayoutParams? = null
    /** Removed once fully out; if shown again meanwhile it slides back in. */
    private var leaving: View? = null
    private var leavingParams: WindowManager.LayoutParams? = null
    /** Pressed in by 4dp until released. */
    private var tabPressed = false
    /** Null while locked. */
    private var tabCount: Int? = null
    /** One of Keycove's own screens is coming to the front. */
    private var quietUntil = 0L
    private var list: View? = null
    private var menu: View? = null
    private var menuClosedAt = 0L
    private var listMorph: Morph? = null
    private var listClosedAt = 0L
    private var target: Target? = null
    private var field: AccessibilityNodeInfo? = null
    private var homePackages: Set<String> = emptySet()
    private var lastEditable: AccessibilityNodeInfo? = null
    private var lastEditableAt = 0L
    /** Offered first for the next field of the same form. */
    private var lastPick: Pick? = null
    private var offered: Pick? = null

    data class Target(
        val packageName: String,
        /** `scheme://host` when the URL bar shows the scheme ([pageOf]). */
        val page: String?,
        /** A web page in an app: whose it is can't be read. */
        val webPage: Boolean = false,
        /** The field is in a page embedded in the one shown. */
        val nested: Boolean = false,
    ) {
        val place: String? get() = page?.let { placeOf(it) }

        /** Whether what was chosen for this place may go to [now]. */
        fun still(now: Target): Boolean {
            val samePage = now.page == page ||
                (page != null && now.page?.startsWith("https://") == true && placeOf(now.page) == placeOf(page))
            return now.packageName == packageName && samePage && (webPage || !now.webPage) && (nested || !now.nested)
        }

        fun into(intent: Intent): Intent = intent
            .putExtra("package", packageName)
            .putExtra("page", page)
            .putExtra("web_page", webPage)
            .putExtra("nested", nested)

        companion object {
            fun of(intent: Intent) = Target(
                intent.getStringExtra("package").orEmpty(),
                intent.getStringExtra("page"),
                intent.getBooleanExtra("web_page", false),
                intent.getBooleanExtra("nested", false),
            )
        }
    }

    enum class Want { Username, Password, Code }

    private class Pick(val target: Target, val itemId: String, val at: Long)

    /**
     * [copyUnfilled]: if no field can take it, the password goes to the clipboard. [want]: only this,
     * into the focused field; null fills the form.
     */
    private class Pending(val target: Target, val itemId: String, val at: Long, val copyUnfilled: Boolean, val want: Want?)

    /** The vault was unlocked in [PickerActivity]: reopen the list by the form. */
    private class Reopen(val target: Target, val at: Long)

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        homePackages = packageManager
            .queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0)
            .map { it.activityInfo.packageName }
            .toSet()
    }

    override fun onDestroy() {
        hideBubble(animate = false)
        if (instance === this) instance = null
        super.onDestroy()
    }

    override fun onInterrupt() = hideBubble(animate = false)

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        // Window changes (keyboard closing, app backgrounded, dialog) carry no package: re-evaluate too.
        val source = event.packageName?.toString()
        // Our own window-state change hides the tab; other own events are our overlays.
        if (source == packageName && event.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) return
        if (source != null && source != packageName &&
            (event.eventType == AccessibilityEvent.TYPE_VIEW_FOCUSED || event.eventType == AccessibilityEvent.TYPE_VIEW_CLICKED)
        ) {
            // Web pages report their fields here; findFocus finds only the page itself.
            event.source?.takeIf { it.isEditable }?.let {
                lastEditable = it
                lastEditableAt = SystemClock.elapsedRealtime()
            }
        }
        val delay = when (event.eventType) {
            AccessibilityEvent.TYPE_VIEW_FOCUSED, AccessibilityEvent.TYPE_VIEW_CLICKED -> 60L
            AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> 120L
            else -> 300L
        }
        val now = SystemClock.uptimeMillis()
        // A window change doesn't postpone a field's quick check (keyboard right after focus).
        if (event.eventType == AccessibilityEvent.TYPE_WINDOWS_CHANGED && checkAt > now) return
        // Nor does a page that changes all the time hold the check off for good.
        if (checkAt <= now) checkSince = now
        handler.removeCallbacks(check)
        checkAt = minOf(now + delay, maxOf(checkSince + 1_000L, now))
        handler.postAtTime(check, checkAt)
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
        if (root != null && app != null) noteFront(root, app)
        if (root == null || app == null || ignored(app)) {
            // A pending fill waits in [pending].
            hideBubble()
            return
        }
        pending?.let { waiting ->
            if (waiting.target.packageName == app) {
                resume(root, app, waiting)
                return
            }
            if (SystemClock.elapsedRealtime() - waiting.at > 20_000) pending = null
        }
        if (!Features.bubble) {
            hideBubble()
            return
        }
        // Excluded app (works while locked via the hints): no tab at all.
        if (ExcludedApps.isExcluded(app, ExcludedApps.Part.Bubble)) {
            hideBubble()
            return
        }
        if (SystemClock.elapsedRealtime() < quietUntil) {
            hideBubble()
            return
        }
        val focused = focusedField(root, imeShown())
        debug { "evaluate $app focused=${focused?.className} editable=${focused?.isEditable} password=${focused?.isPassword}" }
        if (focused == null || !focused.isEditable) {
            hideBubble()
            return
        }
        val urlBar = addressBar(root, app)
        if (urlBar != null && (urlBar == focused || focused.viewIdResourceName?.let { name -> Browsers.urlBars[app].orEmpty().any { name.endsWith(":id/$it") } } == true)) {
            // Typing an address, not a form.
            hideBubble()
            return
        }
        val at = placeIn(root, app, focused)
        if (Browsers.isBrowser(app) && at.page == null) {
            hideBubble()
            return
        }
        if (Features.bubbleOnlyLogins && !isLoginField(root, focused)) {
            hideBubble()
            return
        }
        debug { "show for $at" }
        if (target != at) {
            hideList()
            hideMenu()
        }
        field = focused
        showBubble(at)
        showCount(countFor(at, wantOf(focused) == Want.Code))
        val now = SystemClock.elapsedRealtime()
        reopen?.let { waiting ->
            reopen = null
            if (waiting.target.packageName == app && now - waiting.at < 30_000) {
                showList()
                return
            }
        }
        // Moved on to the password after picking the username.
        val pick = lastPick
        if (list == null && focused.isPassword && pick != null && pick !== offered && pick.target == at && now - pick.at < 5 * 60_000) {
            offered = pick
            showList()
        }
    }

    private inline fun debug(message: () -> String) {
        if (dev.xacnio.keycove.BuildConfig.DEBUG) Log.d("Keycove", message())
    }

    /** The last event's field counts only while the keyboard is up: a stale focus flag isn't typing. */
    private fun focusedField(root: AccessibilityNodeInfo, ime: Boolean = true): AccessibilityNodeInfo? {
        root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable }?.let { return it }
        editables(root).firstOrNull { it.isFocused }?.let { return it }
        val last = lastEditable ?: return null
        if (!ime && SystemClock.elapsedRealtime() - lastEditableAt > 1500) return null
        return last.takeIf { it.refresh() && it.isFocused && it.isEditable && it.packageName == root.packageName }
    }

    /** True when the windows can't be read. */
    private fun imeShown(): Boolean = try {
        windows.any { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }
    } catch (_: Exception) {
        true
    }

    /** Codes only for a code field; null while locked. Cached until items change or a minute passes. */
    private fun countFor(at: Target, codes: Boolean): Int? {
        if (!Session.open()) return null
        val revision = Session.revision.value
        val now = SystemClock.elapsedRealtime()
        counted?.let { if (it.target == at && it.codes == codes && it.revision == revision && now - it.at < 60_000) return it.count }
        val count = runCatching { findLogins(at.page, at.packageName).count { !codes || it.hasTotp } }.getOrNull() ?: return null
        counted = Counted(at, codes, revision, now, count)
        return count
    }

    private class Counted(val target: Target, val codes: Boolean, val revision: Int, val at: Long, val count: Int)

    private var counted: Counted? = null

    /**
     * Decided by the form's shape, as Bitwarden's overlay does: a password field, the field right
     * before the first password field (its username), or a one-line field whose type or id/hint
     * says username (username-first pages). Whether a login is saved for the app never counts, so
     * post and chat boxes stay clear.
     */
    private fun isLoginField(root: AccessibilityNodeInfo, focused: AccessibilityNodeInfo): Boolean {
        if (focused.isPassword) return true
        val fields = editables(root)
        val password = fields.indexOfFirst { it.isPassword }
        if (password > 0 && fields[password - 1] == focused) return true
        val type = focused.inputType
        val multiLine = focused.isMultiLine || type and (InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_IME_MULTI_LINE) != 0
        return !multiLine && looksLikeUsername(focused)
    }

    private fun addressBar(root: AccessibilityNodeInfo, app: String): AccessibilityNodeInfo? =
        Browsers.urlBars[app]?.firstNotNullOfOrNull { id -> root.findAccessibilityNodeInfosByViewId("$app:id/$id").firstOrNull() }

    /**
     * The web documents around [node], innermost first. A web view and the page in it both say
     * "WebView" and count as one; an embedded page has other nodes in between.
     */
    private fun documentsAround(node: AccessibilityNodeInfo?): List<AccessibilityNodeInfo> {
        val found = mutableListOf<AccessibilityNodeInfo>()
        var current = node
        var inside = false
        var depth = 0
        while (current != null && depth < 200) {
            val web = current.className?.contains("WebView") == true
            if (web && !inside) found += current
            inside = web
            current = current.parent
            depth++
        }
        return found
    }

    /**
     * Where [field] is. Only a browser's address bar names a page: a label in an app that looks like
     * an address can say anything.
     */
    private fun placeIn(root: AccessibilityNodeInfo, app: String, field: AccessibilityNodeInfo?): Target {
        val page = addressBar(root, app)?.text?.toString()?.let(::pageOf)
        val documents = documentsAround(field)
        return Target(app, page, webPage = page == null && documents.isNotEmpty(), nested = documents.size > 1)
    }

    /** The field a fill goes by. */
    private fun mainField(root: AccessibilityNodeInfo): AccessibilityNodeInfo? =
        focusedField(root) ?: editables(root).let { fields -> fields.firstOrNull { it.isPassword } ?: fields.firstOrNull() }

    /** By input type, or hint/id/label. */
    private fun looksLikeUsername(node: AccessibilityNodeInfo): Boolean {
        val variation = node.inputType and InputType.TYPE_MASK_VARIATION
        if (node.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT &&
            (variation == InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS || variation == InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS)
        ) {
            return true
        }
        val described = listOfNotNull(node.hintText, node.viewIdResourceName, node.contentDescription, node.text.takeIf { node.isShowingHintText })
            .joinToString(" ")
            .lowercase(Locale.ROOT)
        return formFieldKind(described) == "username"
    }

    /** In screen order, depth-limited. */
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

    /** For [QuickPickActivity]. The shade and our own screens keep it, the home screen clears it. */
    private fun noteFront(root: AccessibilityNodeInfo, app: String) {
        if (app in homePackages) {
            front = null
            return
        }
        if (ignored(app)) return
        val now = placeIn(root, app, mainField(root))
        // A browser whose address can't be read right now keeps the last site; it's read again to fill.
        val kept = front?.takeIf { it.packageName == app && now.page == null && Browsers.isBrowser(app) }
        front = kept ?: now
    }

    /** Back at the app: fills only if it still shows the place the login was chosen for. */
    private fun resume(root: AccessibilityNodeInfo, app: String, waiting: Pending) {
        val main = mainField(root)
        val now = placeIn(root, app, main)
        if (now.page == null && waiting.target.page != null) {
            if (SystemClock.elapsedRealtime() - waiting.at < 10_000) {
                handler.removeCallbacks(check)
                checkAt = SystemClock.uptimeMillis() + 400
                handler.postAtTime(check, checkAt)
            } else {
                pending = null
                Toast.makeText(this, R.string.could_not_fill, Toast.LENGTH_SHORT).show()
            }
            return
        }
        pending = null
        if (SystemClock.elapsedRealtime() - waiting.at > 20_000) return
        if (!waiting.target.still(now)) {
            hideBubble()
            Toast.makeText(this, R.string.fill_page_changed, Toast.LENGTH_LONG).show()
            return
        }
        if (waiting.want != null) type(waiting.itemId, waiting.want, main, now) else fill(root, now, waiting.itemId, waiting.copyUnfilled)
    }

    private fun fill(root: AccessibilityNodeInfo, at: Target, itemId: String, copyUnfilled: Boolean = false) {
        if (!Session.open()) return
        val login = try {
            credentials(itemId, true)
        } catch (failed: KeycoveException) {
            Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
            return
        }
        Session.touch()
        val focused = focusedField(root)
        // Only the page the main field is in: a frame beside it may be someone else's.
        val page = documentsAround(mainField(root)).firstOrNull()
        val fields = editables(root).filter { documentsAround(it).firstOrNull() == page }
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
            // Unplaced field: password if it is one, else username.
            filled = setText(focused, if (focused.isPassword) login.password else login.username)
        }
        if (filled) link(itemId, at)
        login.totp?.let {
            Clipboard.copy(this, "Code", it, secret = true)
            Toast.makeText(this, R.string.code_copied, Toast.LENGTH_SHORT).show()
        }
        if (!filled && copyUnfilled && login.password.isNotEmpty()) {
            // No field (tile used away from a form): copy instead.
            Clipboard.copy(this, "Password", login.password, secret = true)
            Toast.makeText(this, R.string.password_copied, Toast.LENGTH_SHORT).show()
        } else if (!filled) {
            Toast.makeText(this, R.string.could_not_fill, Toast.LENGTH_SHORT).show()
        }
        hideBubble()
    }

    /** Never from a web page in an app: it isn't the app that asked. */
    private fun link(itemId: String, at: Target) {
        if (!at.webPage) AppLinking.remember(this, itemId, at.packageName, at.page)
    }

    private fun setText(node: AccessibilityNodeInfo, text: String): Boolean {
        node.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
        val arguments = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
        return node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments)
    }

    /** Right end of the panel header gradient (EdgeList). */
    private fun tabBackground(): GradientDrawable {
        val start = androidx.compose.ui.graphics.lerp(Look.accent, Look.accentEnd, 0.85f).toArgb()
        val radius = 32 * resources.displayMetrics.density
        return GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, intArrayOf(start, Look.accentEnd.toArgb())).apply {
            cornerRadii = floatArrayOf(radius, radius, 0f, 0f, 0f, 0f, radius, radius)
            setStroke(resources.displayMetrics.density.toInt().coerceAtLeast(1), 0x40FFFFFF)
        }
    }

    /** Flush with the physical right edge; otherwise the system avoids the nav bar and cutout. */
    private fun overlayParams(width: Int, height: Int, flags: Int) = WindowManager.LayoutParams(
        width,
        height,
        WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
        flags or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        PixelFormat.TRANSLUCENT,
    ).apply {
        // Right regardless of layout direction: the tab is drawn for it.
        gravity = Gravity.TOP or Gravity.RIGHT
        x = 0
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            fitInsetsTypes = 0
            fitInsetsSides = 0
            layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
    }

    @SuppressLint("ClickableViewAccessibility", "InflateParams")
    private fun showBubble(at: Target) {
        target = at
        bubble?.let {
            settle(it)
            return
        }
        val manager = getSystemService(WindowManager::class.java)
        leaving?.let { view ->
            leaving = null
            bubble = view
            bubbleParams = leavingParams
            leavingParams = null
            view.animate().cancel()
            view.alpha = 1f
            bubbleParams?.let { params ->
                params.y = params.y.coerceIn(0, maxY(params.height))
                runCatching { manager.updateViewLayout(view, params) }
            }
            view.animate().translationX(0f).setDuration(180).setInterpolator(PathInterpolator(0.2f, 0f, 0f, 1f)).start()
            return
        }
        val view = LayoutInflater.from(this).inflate(R.layout.bubble, null)
        view.filterTouchesWhenObscured = true
        view.background = tabBackground()
        val density = resources.displayMetrics.density
        // Set the size on the window: an inflated root without a parent loses it.
        val tabHeight = (TAB_HEIGHT * density).toInt()
        val tabWidth = (TAB_WIDTH * density).toInt()
        val params = overlayParams(tabWidth, tabHeight, 0).apply {
            y = Session.prefs().getInt("edge_y", (200 * density).toInt()).coerceIn(0, maxY(tabHeight))
        }
        view.findViewById<TextView>(R.id.tab_count)?.apply {
            // dp, not sp: large fonts wouldn't fit the 16dp badge.
            setTextSize(TypedValue.COMPLEX_UNIT_DIP, 10f)
            setTextColor(0xFF14141F.toInt())
            background = GradientDrawable().apply {
                setColor(0xFFFFFFFF.toInt())
                cornerRadius = 8 * density
                setStroke(density.toInt().coerceAtLeast(1), Look.accentEnd.toArgb())
            }
        }
        val slop = ViewConfiguration.get(this).scaledTouchSlop
        var downY = 0f
        var startY = 0
        var dragged = false
        // Held still: opens the menu; the lift is neither tap nor drag.
        var held = false
        val hold = Runnable {
            if (dragged || bubble !== view) return@Runnable
            held = true
            view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            showMenu()
        }
        tabPressed = false
        view.setOnTouchListener { touched, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    downY = event.rawY
                    startY = params.y
                    dragged = false
                    held = false
                    tabPressed = true
                    touched.animate().translationX(-4 * density).setDuration(80).start()
                    handler.removeCallbacks(hold)
                    handler.postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
                }
                MotionEvent.ACTION_MOVE -> {
                    val moved = event.rawY - downY
                    if (!held && !dragged && abs(moved) > slop) {
                        dragged = true
                        handler.removeCallbacks(hold)
                        hideList()
                        hideMenu()
                    }
                    if (dragged) {
                        params.y = (startY + moved).toInt().coerceIn(0, maxY(tabHeight))
                        runCatching { manager.updateViewLayout(touched, params) }
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    tabPressed = false
                    handler.removeCallbacks(hold)
                    touched.animate().translationX(0f).setDuration(120).start()
                    if (dragged) {
                        Session.prefs().edit().putInt("edge_y", params.y).apply()
                    } else if (event.action == MotionEvent.ACTION_UP && !held) {
                        tapped()
                    }
                }
            }
            true
        }
        // Screen readers' double-tap-and-hold doesn't arrive as touches.
        view.setOnLongClickListener {
            showMenu()
            true
        }
        try {
            manager.addView(view, params)
            view.translationX = tabWidth.toFloat()
            view.animate().translationX(0f).setDuration(180).setInterpolator(PathInterpolator(0.2f, 0f, 0f, 1f)).start()
            bubble = view
            bubbleParams = params
            tabCount = null
            tabIcon = null
        } catch (failed: Exception) {
            Problems.note("accessibility", "button", failed)
        }
    }

    private fun settle(view: View) {
        if (tabPressed || view !== bubble) return
        if (view.translationX != 0f) view.animate().translationX(0f).setDuration(120).start()
    }

    private var tabIcon: Int? = null

    /** Badge with a count, a plus when none, the plain logo when locked. */
    private fun showCount(count: Int?) {
        tabCount = count
        val view = bubble ?: return
        val icon = if (count == 0) R.drawable.ic_edge_add else R.drawable.ic_logo
        if (tabIcon != icon) {
            view.findViewById<ImageView>(R.id.tab_icon)?.setImageResource(icon)
            tabIcon = icon
        }
        view.findViewById<TextView>(R.id.tab_count)?.apply {
            if (count != null && count > 0) {
                text = if (count > 9) "9+" else count.toString()
                visibility = View.VISIBLE
            } else {
                visibility = View.GONE
            }
        }
        view.contentDescription = when {
            count == null -> getString(R.string.bubble_description)
            count == 0 -> getString(R.string.edge_tab_add)
            else -> resources.getQuantityString(R.plurals.edge_tab_logins, count, count)
        }
    }

    /** Includes the nav bar and cutout. */
    private fun screenHeight(): Int {
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        val display = getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY)
        @Suppress("DEPRECATION")
        display?.getRealMetrics(metrics)
        return metrics.heightPixels.takeIf { it > 0 } ?: resources.displayMetrics.heightPixels
    }

    private fun maxY(height: Int) = (screenHeight() - height).coerceAtLeast(0)

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        hideList()
        // The display reports its new size a moment later.
        handler.postDelayed({
            val view = bubble ?: return@postDelayed
            val params = bubbleParams ?: return@postDelayed
            val density = resources.displayMetrics.density
            params.y = Session.prefs().getInt("edge_y", (200 * density).toInt()).coerceIn(0, maxY(params.height))
            runCatching { getSystemService(WindowManager::class.java).updateViewLayout(view, params) }
            settle(view)
        }, 150)
    }

    /** [animate] false removes it at once. */
    private fun hideBubble(animate: Boolean = true) {
        hideList()
        hideMenu()
        val manager = getSystemService(WindowManager::class.java)
        if (!animate) {
            leaving?.let { gone ->
                leaving = null
                leavingParams = null
                gone.animate().cancel()
                runCatching { manager.removeView(gone) }
            }
        }
        val view = bubble ?: return
        bubble = null
        tabPressed = false
        val params = bubbleParams
        bubbleParams = null
        val remove = {
            if (leaving === view) {
                leaving = null
                leavingParams = null
            }
            try {
                manager.removeView(view)
            } catch (_: Exception) {
            }
        }
        if (!animate || !view.isAttachedToWindow) {
            view.animate().cancel()
            remove()
            return
        }
        leaving = view
        leavingParams = params
        view.animate().cancel()
        val width = view.width.takeIf { it > 0 } ?: (TAB_WIDTH * resources.displayMetrics.density).toInt()
        // withEndAction skips a cancel, so this ends only if not shown again.
        view.animate().translationX(width.toFloat()).setDuration(160).setInterpolator(PathInterpolator(0.4f, 0f, 1f, 1f))
            .withEndAction { if (leaving === view) remove() }
            .start()
    }

    private fun tapped() {
        // The same tap already closed the list or menu (it was outside it).
        val now = SystemClock.elapsedRealtime()
        if (now - listClosedAt < 300 || now - menuClosedAt < 300) return
        if (list != null) {
            hideList()
            return
        }
        val at = target ?: return
        if (tabCount == 0) {
            openAdd()
            return
        }
        if (!Session.open()) {
            hideBubble()
            quiet()
            startActivity(PickerActivity.intent(this, at, unlockOnly = true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        showList()
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun showMenu() {
        val at = target ?: return
        val tab = bubbleParams ?: return
        hideList()
        hideMenu()
        val density = resources.displayMetrics.density
        fun dp(value: Int) = (value * density).toInt()
        val label = TextView(this).apply {
            text = getString(R.string.excluded_hide_here)
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            runCatching { typeface = androidx.core.content.res.ResourcesCompat.getFont(this@KeycoveAccessibilityService, R.font.geist_medium) }
            setPadding(dp(18), dp(14), dp(18), dp(14))
            background = android.graphics.drawable.RippleDrawable(
                android.content.res.ColorStateList.valueOf(0x33FFFFFF),
                null,
                GradientDrawable().apply {
                    setColor(0xFFFFFFFF.toInt())
                    cornerRadius = dp(16).toFloat()
                },
            )
            isClickable = true
            setOnClickListener { hideForApp(at) }
        }
        val view = android.widget.FrameLayout(this).apply {
            background = GradientDrawable().apply {
                setColor(0xFF161621.toInt())
                cornerRadius = dp(16).toFloat()
                setStroke(dp(1), 0x2EFFFFFF)
            }
            elevation = dp(6).toFloat()
            filterTouchesWhenObscured = true
            addView(label)
        }
        val tabHeight = dp(TAB_HEIGHT)
        val params = overlayParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH,
        ).apply {
            // Window gravity is the right edge, so x is the offset from it.
            x = dp(TAB_WIDTH + 8)
            y = (tab.y + tabHeight / 2 - dp(24)).coerceIn(0, maxY(dp(48)))
        }
        view.setOnTouchListener { _, event ->
            if (event.action == MotionEvent.ACTION_OUTSIDE) {
                hideMenu()
                true
            } else {
                false
            }
        }
        try {
            getSystemService(WindowManager::class.java).addView(view, params)
            menu = view
            view.alpha = 0f
            view.translationX = dp(12).toFloat()
            view.animate().alpha(1f).translationX(0f).setDuration(160).setInterpolator(PathInterpolator(0.2f, 0f, 0f, 1f)).start()
        } catch (failed: Exception) {
            Problems.note("accessibility", "menu", failed)
        }
    }

    private fun hideMenu() {
        val view = menu ?: return
        menu = null
        menuClosedAt = SystemClock.elapsedRealtime()
        view.animate().cancel()
        runCatching { getSystemService(WindowManager::class.java).removeView(view) }
    }

    /** Locked, [PickerActivity] unlocks first and then excludes the app. */
    private fun hideForApp(at: Target) {
        hideMenu()
        if (!Session.open()) {
            hideBubble()
            quiet()
            startActivity(PickerActivity.intent(this, at, excludeBubble = true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        if (ExcludedApps.exclude(at.packageName, ExcludedApps.Part.Bubble)) {
            hideBubble()
            Toast.makeText(this, getString(R.string.excluded_hidden_toast, dev.xacnio.keycove.autofill.appLabel(this, at.packageName)), Toast.LENGTH_SHORT).show()
        }
    }

    private fun quiet() {
        quietUntil = SystemClock.elapsedRealtime() + 1000
    }

    private fun openAll() {
        val at = target ?: return
        hideBubble()
        quiet()
        startActivity(PickerActivity.intent(this, at).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun openAdd() {
        val at = target ?: return
        val username = typedUsername()
        hideBubble()
        quiet()
        startActivity(AddLoginActivity.intent(this, at, username).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** Focused username field, else the one before the password. Never a password, code or hint. */
    private fun typedUsername(): String? {
        val root = try {
            rootInActiveWindow
        } catch (_: Exception) {
            null
        } ?: return null
        fun textOf(node: AccessibilityNodeInfo?): String? {
            if (node == null || !node.isEditable || node.isPassword || node.isShowingHintText) return null
            val text = node.text?.toString()?.trim().orEmpty()
            return text.takeIf { it.isNotEmpty() && it != node.hintText?.toString()?.trim() }
        }
        val focused = field?.takeIf { it.refresh() } ?: focusedField(root)
        if (focused != null && !focused.isPassword && wantOf(focused) == Want.Username) textOf(focused)?.let { return it }
        val fields = editables(root)
        val password = fields.firstOrNull { it.isPassword } ?: return null
        return textOf(fields.getOrNull(fields.indexOf(password) - 1))
    }

    private fun wantOf(node: AccessibilityNodeInfo): Want {
        if (node.isPassword) return Want.Password
        val described = listOfNotNull(node.hintText, node.viewIdResourceName, node.contentDescription, node.text.takeIf { node.isShowingHintText })
            .joinToString(" ")
            .lowercase(Locale.ROOT)
        // The library's word lists, shared with autofill.
        return if (formFieldKind(described) == "code") Want.Code else Want.Username
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun showList() {
        val at = target ?: return
        val tab = bubbleParams ?: return
        val node = field ?: return
        if (!Session.open()) return
        hideList()
        Session.touch()
        val want = wantOf(node)
        // Archived logins are never offered, as in autofill.
        val all = runCatching { items() }.getOrDefault(emptyList()).filter { it.kind == "login" && !it.archived && (want != Want.Code || it.hasTotp) }
        val matches = runCatching { findLogins(at.page, at.packageName) }.getOrDefault(emptyList())
            .filter { want != Want.Code || it.hasTotp }
        val recent = matches.isEmpty()
        val shown = (if (recent) all.sortedByDescending { it.usedAt }.take(4) else matches).toMutableList()
        val pick = lastPick?.takeIf { it.target == at && SystemClock.elapsedRealtime() - it.at < 10 * 60_000 }
        val picked = pick?.let { p -> shown.firstOrNull { it.id == p.itemId } ?: all.firstOrNull { it.id == p.itemId } }
        if (picked != null) {
            shown.removeAll { it.id == picked.id }
            shown.add(0, picked)
        }
        val rows = shown.take(50).map { item ->
            val secret = when (want) {
                Want.Username -> null
                Want.Password -> "••••••••"
                Want.Code -> "••• •••"
            }
            EdgeList.Row(
                item,
                listOfNotNull(secret, item.subtitle.takeIf { it.isNotBlank() }).joinToString("  ·  "),
                getString(R.string.edge_just_picked).takeIf { item.id == picked?.id },
            )
        }
        val heading = getString(
            when {
                want == Want.Password -> R.string.edge_password
                want == Want.Code -> R.string.edge_code
                recent && rows.isNotEmpty() -> R.string.edge_recent
                else -> R.string.edge_username
            },
        )
        val place = placeName(this, at.packageName, at.place)
        val builder = EdgeList(this)
        val tabHeight = builder.dp(TAB_HEIGHT)
        val view = builder.build(
            heading, place, rows, getString(R.string.edge_none), tabHeight,
            onPick = { pickItem(it, want) },
            onAll = ::openAll,
            onClose = ::hideList,
            addLabel = getString(R.string.edge_add_login, at.page?.let(::siteName) ?: place),
            onAdd = ::openAdd,
        )
        view.filterTouchesWhenObscured = true
        view.measure(View.MeasureSpec.makeMeasureSpec(builder.width, View.MeasureSpec.EXACTLY), View.MeasureSpec.UNSPECIFIED)
        val height = view.measuredHeight
        val screen = screenHeight()
        val params = overlayParams(builder.width, WindowManager.LayoutParams.WRAP_CONTENT, WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH).apply {
            // It names logins: kept out of screenshots like our screens. Not the tab, or no app could be captured.
            if (!dev.xacnio.keycove.BuildConfig.DEBUG && !dev.xacnio.keycove.ScreenCapture.allowed) {
                flags = flags or WindowManager.LayoutParams.FLAG_SECURE
            }
            y = tab.y.coerceAtMost(screen - height - builder.dp(16)).coerceAtLeast(builder.dp(32))
        }
        view.setOnTouchListener { _, event ->
            if (event.action == MotionEvent.ACTION_OUTSIDE) {
                hideList()
                true
            } else {
                false
            }
        }
        val tabTop = (tab.y - params.y).coerceIn(0, (height - tabHeight).coerceAtLeast(0))
        val morph = Morph(
            view,
            from = android.graphics.RectF((builder.width - builder.tabWidth).toFloat(), tabTop.toFloat(), builder.width.toFloat(), (tabTop + tabHeight).toFloat()),
            to = android.graphics.RectF(0f, 0f, builder.width.toFloat(), height.toFloat()),
            fromRadius = builder.tabRadius,
            toRadius = builder.panelRadius,
            tab = { bubble },
        )
        try {
            getSystemService(WindowManager::class.java).addView(view, params)
            view.visibility = View.INVISIBLE
            list = view
            listMorph = morph
            // Start once the window is on screen, or the first frames are lost and the panel jumps half open.
            view.viewTreeObserver.addOnPreDrawListener(object : android.view.ViewTreeObserver.OnPreDrawListener {
                override fun onPreDraw(): Boolean {
                    view.viewTreeObserver.removeOnPreDrawListener(this)
                    view.postOnAnimationDelayed({
                        if (list !== view || !view.isAttachedToWindow) return@postOnAnimationDelayed
                        morph.at(0f)
                        view.visibility = View.VISIBLE
                        morph.run(to = 1f, duration = 320, PathInterpolator(0.2f, 0f, 0f, 1f))
                    }, 32)
                    return true
                }
            })
        } catch (failed: Exception) {
            Problems.note("accessibility", "list", failed)
        }
    }

    /**
     * 0 = tab, 1 = open panel. The clip's right side runs past the screen edge so only the left
     * corners round. The list fades in over the second half; the tab shows only near 0, so no seam.
     */
    private class Morph(
        private val view: View,
        private val from: android.graphics.RectF,
        private val to: android.graphics.RectF,
        private val fromRadius: Float,
        private val toRadius: Float,
        private val tab: () -> View?,
    ) {
        private var fraction = 0f
        private var animator: android.animation.ValueAnimator? = null
        private val body: View? = view.findViewWithTag(EdgeList.BODY)

        init {
            view.clipToOutline = true
            view.outlineProvider = object : android.view.ViewOutlineProvider() {
                override fun getOutline(target: View, outline: android.graphics.Outline) {
                    val f = fraction
                    val radius = lerp(fromRadius, toRadius, f)
                    outline.setRoundRect(
                        lerp(from.left, to.left, f).toInt(),
                        lerp(from.top, to.top, f).toInt(),
                        (lerp(from.right, to.right, f) + radius).toInt(),
                        lerp(from.bottom, to.bottom, f).toInt(),
                        radius,
                    )
                }
            }
        }

        fun at(value: Float) {
            fraction = value
            body?.alpha = ((value - 0.45f) / 0.55f).coerceIn(0f, 1f)
            tab()?.alpha = (1f - value / 0.1f).coerceIn(0f, 1f)
            view.invalidateOutline()
        }

        fun run(to: Float, duration: Long, interpolator: android.animation.TimeInterpolator, then: (() -> Unit)? = null) {
            animator?.cancel()
            animator = android.animation.ValueAnimator.ofFloat(fraction, to).apply {
                this.duration = duration
                this.interpolator = interpolator
                addUpdateListener { at(it.animatedValue as Float) }
                if (then != null) {
                    addListener(object : android.animation.AnimatorListenerAdapter() {
                        override fun onAnimationEnd(animation: android.animation.Animator) = then()
                    })
                }
                start()
            }
        }

        private fun lerp(a: Float, b: Float, f: Float) = a + (b - a) * f
    }

    private fun hideList() {
        val view = list ?: return
        val morph = listMorph
        list = null
        listMorph = null
        listClosedAt = SystemClock.elapsedRealtime()
        val manager = getSystemService(WindowManager::class.java)
        val done = {
            bubble?.let {
                it.alpha = 1f
                settle(it)
            }
            try {
                manager.removeView(view)
            } catch (_: Exception) {
            }
        }
        if (morph == null || !view.isAttachedToWindow || view.visibility != View.VISIBLE) {
            done()
            return
        }
        val duration = 260L
        morph.run(to = 0f, duration = duration, PathInterpolator(0.4f, 0f, 0.2f, 1f)) {
            view.visibility = View.INVISIBLE
            view.post { done() }
        }
    }

    private fun pickItem(item: Item, want: Want) {
        val at = target ?: return
        hideList()
        val question = FillCheck.question(this, item, at.packageName, at.page, want == Want.Code, at.webPage, at.nested)
        // A page that can't be named asks each time, so a username alone goes without.
        if (question != null && (want != Want.Username || (question.why != FillCheck.Why.WebPage && question.why != FillCheck.Why.Frame))) {
            hideBubble()
            quiet()
            startActivity(PickerActivity.intent(this, at, itemId = item.id, want = want).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        // The page may have moved on while the list was open.
        val root = rootInActiveWindow
        // Only the kind of field the list was opened for: another one could show the password.
        val node = (field?.takeIf { it.refresh() } ?: root?.let(::focusedField))?.takeIf { wantOf(it) == want }
        if (root == null || node == null) {
            Toast.makeText(this, R.string.could_not_fill, Toast.LENGTH_SHORT).show()
            return
        }
        if (!at.still(placeIn(root, root.packageName?.toString().orEmpty(), node))) {
            Toast.makeText(this, R.string.fill_page_changed, Toast.LENGTH_LONG).show()
            return
        }
        type(item.id, want, node, at)
    }

    /** One value into one field. */
    private fun type(itemId: String, want: Want, node: AccessibilityNodeInfo?, at: Target) {
        if (!Session.open()) return
        val login = try {
            credentials(itemId, true)
        } catch (failed: KeycoveException) {
            Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
            return
        }
        Session.touch()
        val value = when (want) {
            Want.Username -> login.username
            Want.Password -> login.password
            Want.Code -> login.totp.orEmpty()
        }
        if (value.isEmpty()) {
            Toast.makeText(this, if (want == Want.Username) R.string.edge_no_username else R.string.could_not_fill, Toast.LENGTH_SHORT).show()
            return
        }
        if (node == null || !setText(node, value)) {
            Toast.makeText(this, R.string.could_not_fill, Toast.LENGTH_SHORT).show()
            return
        }
        val pick = Pick(at, itemId, SystemClock.elapsedRealtime())
        lastPick = pick
        link(itemId, at)
        // Already offered for this field: the next password field gets it automatically.
        if (want != Want.Username) offered = pick
        if (want == Want.Password) {
            login.totp?.let {
                Clipboard.copy(this, "Code", it, secret = true)
                Toast.makeText(this, R.string.code_copied, Toast.LENGTH_SHORT).show()
            }
        }
    }

    companion object {
        private var instance: KeycoveAccessibilityService? = null
        private var pending: Pending? = null
        /** Excludes Keycove, the shade and the home screen ([noteFront]). */
        private var front: Target? = null
        private var reopen: Reopen? = null

        private const val TAB_WIDTH = 46
        private const val TAB_HEIGHT = 64

        fun listWhenBack(target: Target) {
            reopen = Reopen(target, SystemClock.elapsedRealtime())
        }

        fun loginAdded() {
            instance?.counted = null
        }

        val running: Boolean get() = instance != null

        /** Null on the home screen or when the service is off. */
        fun inFront(): Target? = if (instance != null) front else null

        fun fillWhenBack(target: Target, itemId: String, copyUnfilled: Boolean = false, want: Want? = null) {
            pending = Pending(target, itemId, SystemClock.elapsedRealtime(), copyUnfilled, want)
            instance?.let { service ->
                service.handler.removeCallbacks(service.check)
                service.checkAt = SystemClock.uptimeMillis() + 350
                service.handler.postAtTime(service.check, service.checkAt)
            }
        }
    }
}
