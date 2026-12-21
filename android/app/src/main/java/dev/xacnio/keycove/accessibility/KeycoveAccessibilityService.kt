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
import dev.xacnio.keycove.autofill.LoginHints
import dev.xacnio.keycove.autofill.pageOf
import dev.xacnio.keycove.autofill.placeOf
import dev.xacnio.keycove.ui.Clipboard
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.findLogins
import android.text.InputType
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.items
import java.util.Locale
import kotlin.math.abs
import uniffi.keycove_mobile.formFieldKind

/**
 * The floating Keycove button. When a text field of a sign-in form gets the focus in any app or
 * browser, a tab appears on the right edge of the screen (it can be dragged up and down). A tap
 * opens a small list beside it with the logins for that app or site (the browser's address bar
 * tells which site): in a username field it types the username, in a password field the
 * password, with the login just picked on top, and in a one-time code field the code.
 * "All logins" opens a bottom sheet with every login and a search; a locked vault is unlocked
 * in that sheet first. The tab shows how many logins the vault has for the form; with none it
 * is a plus, and a tap (or the list's "Add login for <site>") opens a quick sheet for a new
 * one ([AddLoginActivity]), typed into the form once saved. A long press on the tab offers
 * "Don't show in this app" (Settings › Autofill › Excluded apps); in an excluded app it never shows.
 *
 * Works where the autofill service cannot (browsers without autofill support, apps that turn it
 * off). The button is an accessibility overlay, so no "display over other apps" permission is
 * needed.
 */
class KeycoveAccessibilityService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val check = Runnable {
        checkAt = 0L
        evaluate()
    }
    /** When the waiting [check] runs (uptime), 0 when none waits. */
    private var checkAt = 0L
    private var bubble: View? = null
    private var bubbleParams: WindowManager.LayoutParams? = null
    /** The tab sliding out of the screen, removed once it is out; shown again meanwhile, it slides back in. */
    private var leaving: View? = null
    private var leavingParams: WindowManager.LayoutParams? = null
    /** A finger is on the tab (pressed in by 4dp until it lifts). */
    private var tabPressed = false
    /** How many logins the tab says the vault has for the form; null: not known (locked). */
    private var tabCount: Int? = null
    /** Until when the tab stays away: one of Keycove's own screens is on its way to the front. */
    private var quietUntil = 0L
    private var list: View? = null
    /** The small menu a long press on the tab opens ("Don't show in this app"). */
    private var menu: View? = null
    private var menuClosedAt = 0L
    private var listMorph: Morph? = null
    private var listClosedAt = 0L
    private var target: Target? = null
    private var field: AccessibilityNodeInfo? = null
    private var homePackages: Set<String> = emptySet()
    private var lastEditable: AccessibilityNodeInfo? = null
    private var lastEditableAt = 0L
    /** The login last typed from the list, offered first for the next field of the same form. */
    private var lastPick: Pick? = null
    private var offered: Pick? = null

    /** Where the button was shown: the app, and the site when it is a browser. */
    data class Target(
        val packageName: String,
        /** The page as the library matches logins ([pageOf]): `scheme://host` when the URL bar shows the scheme. */
        val page: String?,
    ) {
        /** The site as the list names it (`example.com`). */
        val place: String? get() = page?.let { placeOf(it) }
    }

    /** What the focused field takes. */
    private enum class Want { Username, Password, Code }

    private class Pick(val target: Target, val itemId: String, val at: Long)

    /**
     * A login picked in [PickerActivity] or [QuickPickActivity], to type into the form once it is
     * back in front. [copyUnfilled]: a form it can't type into gets the password on the clipboard.
     */
    private class Pending(val target: Target, val itemId: String, val at: Long, val copyUnfilled: Boolean = false)

    /** The vault was unlocked in [PickerActivity]: open the list again by the form. */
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
        // Window changes (the keyboard closing, an app going to the background, a dialog over the
        // form) come with no package at all: they too ask again whether the tab belongs there.
        val source = event.packageName?.toString()
        // Keycove's own screens coming to the front send the tab away (evaluate); the rest of its
        // own events are its overlays and sheets changing.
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
        // A window change sees its new state in a check already on its way: it doesn't put off a
        // field's quick one (the keyboard coming up right after the focus).
        if (event.eventType == AccessibilityEvent.TYPE_WINDOWS_CHANGED && checkAt > now) return
        handler.removeCallbacks(check)
        checkAt = now + delay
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
            // Keycove itself in front (its sheet) hides the tab; a plan to fill waits in pending.
            hideBubble()
            return
        }
        pending?.let { waiting ->
            if (SystemClock.elapsedRealtime() - waiting.at > 20_000) {
                pending = null
            } else if (waiting.target.packageName == app) {
                pending = null
                fill(root, waiting.target, waiting.itemId, waiting.copyUnfilled)
                return
            }
        }
        if (!Features.bubble) {
            hideBubble()
            return
        }
        // The person turned the button off for this app (works while locked, by the hints): no
        // tab, no count, no "add login" either.
        if (ExcludedApps.isExcluded(app, ExcludedApps.Part.Bubble)) {
            hideBubble()
            return
        }
        if (SystemClock.elapsedRealtime() < quietUntil) {
            // Keycove's own screen is about to cover the form.
            hideBubble()
            return
        }
        val focused = focusedField(root, imeShown())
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
        var page = urlBar?.text?.toString()?.let(::pageOf)
        if (Browsers.isBrowser(app) && page == null) {
            hideBubble()
            return
        }
        // An in-app browser (a WebView, not a browser we know): the field has no URL bar, but the
        // app usually shows the host in its own toolbar. Read it from there — never from the page
        // itself (a link on the page would be the wrong site), so the list matches the real site
        // instead of the host app. Autofill already gets this through the framework's webDomain.
        if (page == null && !Browsers.isBrowser(app) && inWebView(focused)) {
            page = chromeHost(root)
        }
        // A login also starts with its username alone (Google, Microsoft: the password comes on
        // the next page), so a field that says it is one counts, as does a site with a login saved.
        // A saved login for the app alone is not enough for a field that is clearly something else
        // (a chat's message box in an app whose login is saved, a search box, a note).
        if (Features.bubbleOnlyLogins && !focused.isPassword && !hasPassword(root) &&
            !looksLikeUsername(focused) && !(couldBeSignIn(focused) && hasSavedLogin(Target(app, page)))
        ) {
            hideBubble()
            return
        }
        debug { "show for $app $page" }
        val at = Target(app, page)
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
        // Moved on to the password after picking the username: offer that login's password.
        val pick = lastPick
        if (list == null && focused.isPassword && pick != null && pick !== offered && pick.target == at && now - pick.at < 5 * 60_000) {
            offered = pick
            showList()
        }
    }

    private inline fun debug(message: () -> String) {
        if (dev.xacnio.keycove.BuildConfig.DEBUG) Log.d("Keycove", message())
    }

    /**
     * The text field with the input focus: by the framework, in the tree, or from the last event.
     * The last event's field counts only while the keyboard is up ([ime]) or just after it was
     * reported: a field that kept its focus flag after the keyboard went is not being typed in.
     */
    private fun focusedField(root: AccessibilityNodeInfo, ime: Boolean = true): AccessibilityNodeInfo? {
        root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable }?.let { return it }
        editables(root).firstOrNull { it.isFocused }?.let { return it }
        val last = lastEditable ?: return null
        if (!ime && SystemClock.elapsedRealtime() - lastEditableAt > 1500) return null
        return last.takeIf { it.refresh() && it.isFocused && it.isEditable && it.packageName == root.packageName }
    }

    /** Whether a keyboard is on screen; true when the windows can't be read (as before asking). */
    private fun imeShown(): Boolean = try {
        windows.any { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }
    } catch (_: Exception) {
        true
    }

    /**
     * How many logins the vault has for [at] (only those with a code for a code field), as the
     * list would show them; null while locked. Kept until the vault's items change or a minute passes.
     */
    private fun countFor(at: Target, codes: Boolean): Int? {
        if (!isUnlocked()) return null
        val revision = Session.revision.value
        val now = SystemClock.elapsedRealtime()
        counted?.let { if (it.target == at && it.codes == codes && it.revision == revision && now - it.at < 60_000) return it.count }
        val count = runCatching { findLogins(at.page, at.packageName).count { !codes || it.hasTotp } }.getOrNull() ?: return null
        counted = Counted(at, codes, revision, now, count)
        return count
    }

    private class Counted(val target: Target, val codes: Boolean, val revision: Int, val at: Long, val count: Int)

    private var counted: Counted? = null

    private fun hasPassword(root: AccessibilityNodeInfo): Boolean = editables(root).any { it.isPassword }

    /** Whether [node] sits inside a WebView (an in-app web page). */
    private fun inWebView(node: AccessibilityNodeInfo?): Boolean {
        var current = node
        var depth = 0
        while (current != null && depth < 50) {
            if (current.className?.contains("WebView") == true) return true
            current = current.parent
            depth++
        }
        return false
    }

    /**
     * The host the app shows in its own chrome around a WebView — a non-editable label whose text
     * is a bare domain (`example.com`), skipping the page's own content. A page title with spaces
     * won't pass [pageOf], which keeps links and headings on the page from being mistaken for it.
     */
    private fun chromeHost(root: AccessibilityNodeInfo): String? {
        val queue = ArrayDeque<AccessibilityNodeInfo>()
        queue.add(root)
        var visited = 0
        while (queue.isNotEmpty() && visited < 1500) {
            val node = queue.removeFirst()
            visited++
            // The page lives inside the WebView: its text is not the app's address label.
            if (node.className?.contains("WebView") == true) continue
            if (!node.isEditable && node.isVisibleToUser) {
                listOfNotNull(node.text?.toString(), node.contentDescription?.toString())
                    .firstNotNullOfOrNull(::pageOf)
                    ?.let { return it }
            }
            for (index in 0 until node.childCount) node.getChild(index)?.let(queue::add)
        }
        return null
    }

    /** An email or username field, by its type or by what it says it is (its hint, id, label). */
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

    /**
     * Whether [node] could be a sign-in box that says nothing about itself: one line of plain
     * text, a phone number or a number. Not a multi-line box, a message or chat box, a search,
     * a subject, a name or an address, nor one whose words name it as something else.
     */
    private fun couldBeSignIn(node: AccessibilityNodeInfo): Boolean {
        val type = node.inputType
        if (node.isMultiLine || type and InputType.TYPE_TEXT_FLAG_MULTI_LINE != 0 || type and InputType.TYPE_TEXT_FLAG_IME_MULTI_LINE != 0) return false
        val textClass = type and InputType.TYPE_MASK_CLASS
        if (textClass == InputType.TYPE_CLASS_TEXT) {
            val notSignIn = setOf(
                InputType.TYPE_TEXT_VARIATION_SHORT_MESSAGE,
                InputType.TYPE_TEXT_VARIATION_LONG_MESSAGE,
                InputType.TYPE_TEXT_VARIATION_EMAIL_SUBJECT,
                InputType.TYPE_TEXT_VARIATION_FILTER,
                InputType.TYPE_TEXT_VARIATION_PERSON_NAME,
                InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS,
                InputType.TYPE_TEXT_VARIATION_URI,
            )
            if (type and InputType.TYPE_MASK_VARIATION in notSignIn) return false
        } else if (textClass != InputType.TYPE_CLASS_PHONE && textClass != InputType.TYPE_CLASS_NUMBER && textClass != 0) {
            return false
        }
        val described = listOfNotNull(node.hintText, node.viewIdResourceName, node.contentDescription, node.text.takeIf { node.isShowingHintText })
            .joinToString(" ")
            .lowercase(Locale.ROOT)
        return NOT_SIGN_IN_WORDS.none { it in described }
    }

    /**
     * Whether the vault has a login for [at]; asked once a minute per form. Locked, by the hints
     * kept for that ([LoginHints]): none yet counts as no.
     */
    private fun hasSavedLogin(at: Target): Boolean {
        val open = isUnlocked()
        val now = SystemClock.elapsedRealtime()
        val cached = if (open) savedLogins else hintedLogins
        cached?.let { (target, found, time) -> if (target == at && now - time < 60_000) return found }
        val found = if (open) {
            runCatching { findLogins(at.page, at.packageName).isNotEmpty() }.getOrDefault(false)
        } else {
            LoginHints.hinted(listOfNotNull(at.page), at.packageName) == true
        }
        if (open) savedLogins = Triple(at, found, now) else hintedLogins = Triple(at, found, now)
        return found
    }

    private var savedLogins: Triple<Target, Boolean, Long>? = null
    /** [savedLogins] while locked, by the hints: kept apart so unlocking asks the vault. */
    private var hintedLogins: Triple<Target, Boolean, Long>? = null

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

    /**
     * Notes the app in front (and its site, in a browser) for the Quick Settings tile
     * ([QuickPickActivity]): the shade and Keycove's own screens leave it as it was, the home
     * screen clears it.
     */
    private fun noteFront(root: AccessibilityNodeInfo, app: String) {
        if (app in homePackages) {
            front = null
            return
        }
        if (ignored(app)) return
        val page = Browsers.urlBars[app]
            ?.firstNotNullOfOrNull { id -> root.findAccessibilityNodeInfosByViewId("$app:id/$id").firstOrNull() }
            ?.text?.toString()?.let(::pageOf)
        // A browser whose address can't be read now keeps the site it showed a moment ago.
        val kept = front?.takeIf { it.packageName == app && page == null && Browsers.isBrowser(app) }
        front = kept ?: Target(app, page)
    }

    private fun fill(root: AccessibilityNodeInfo, at: Target, itemId: String, copyUnfilled: Boolean = false) {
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
        // Typed into an app: the login remembers it.
        if (filled) AppLinking.remember(this, itemId, at.packageName, at.page)
        login.totp?.let {
            Clipboard.copy(this, "Code", it, secret = true)
            Toast.makeText(this, R.string.code_copied, Toast.LENGTH_SHORT).show()
        }
        if (!filled && copyUnfilled && login.password.isNotEmpty()) {
            // No field to type into (the tile was used away from a form): ready to paste instead.
            Clipboard.copy(this, "Password", login.password, secret = true)
            Toast.makeText(this, R.string.password_copied, Toast.LENGTH_SHORT).show()
        } else if (!filled) {
            Toast.makeText(this, R.string.could_not_fill, Toast.LENGTH_SHORT).show()
        }
        hideBubble()
    }

    private fun setText(node: AccessibilityNodeInfo, text: String): Boolean {
        node.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
        val arguments = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
        return node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments)
    }

    // ---- The edge tab ----

    /** The tab in the accent's colours: the right end of the panel header's gradient (EdgeList). */
    private fun tabBackground(): GradientDrawable {
        val start = androidx.compose.ui.graphics.lerp(Look.accent, Look.accentEnd, 0.85f).toArgb()
        val radius = 32 * resources.displayMetrics.density
        return GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, intArrayOf(start, Look.accentEnd.toArgb())).apply {
            cornerRadii = floatArrayOf(radius, radius, 0f, 0f, 0f, 0f, radius, radius)
            setStroke(resources.displayMetrics.density.toInt().coerceAtLeast(1), 0x40FFFFFF)
        }
    }

    /**
     * The window of the tab or its list: flat against the physical right edge of the screen.
     * Without this, the system keeps a window out of the navigation bar (on the right in
     * landscape with buttons) and the camera cutout, and the tab floats inside the screen.
     */
    private fun overlayParams(width: Int, height: Int, flags: Int) = WindowManager.LayoutParams(
        width,
        height,
        WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
        flags or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        PixelFormat.TRANSLUCENT,
    ).apply {
        // The right edge whatever the language's direction: the tab's shape is drawn for it.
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
            // Still sliding out: it slides back in instead of a second tab.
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
        view.background = tabBackground()
        val density = resources.displayMetrics.density
        // The window gets the tab's size itself: an inflated root without a parent loses it.
        val tabHeight = (TAB_HEIGHT * density).toInt()
        val tabWidth = (TAB_WIDTH * density).toInt()
        val params = overlayParams(tabWidth, tabHeight, 0).apply {
            y = Session.prefs().getInt("edge_y", (200 * density).toInt()).coerceIn(0, maxY(tabHeight))
        }
        view.findViewById<TextView>(R.id.tab_count)?.apply {
            // In dp, not sp: a large font size would not fit the 16dp pill on the logo's corner.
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
        // Held without moving: the menu opens, and the lift is neither a tap nor a drag.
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
                    // Back flat against the edge, whatever comes next.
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
        // For screen readers, whose double tap and hold don't come as touches.
        view.setOnLongClickListener {
            showMenu()
            true
        }
        try {
            manager.addView(view, params)
            // In from beyond the edge.
            view.translationX = tabWidth.toFloat()
            view.animate().translationX(0f).setDuration(180).setInterpolator(PathInterpolator(0.2f, 0f, 0f, 1f)).start()
            bubble = view
            bubbleParams = params
            tabCount = null
            tabIcon = null
        } catch (failed: Exception) {
            Log.w("Keycove", "could not show the button", failed)
        }
    }

    /** Back flat against the edge, unless a finger holds it pressed in. */
    private fun settle(view: View) {
        if (tabPressed || view !== bubble) return
        if (view.translationX != 0f) view.animate().translationX(0f).setDuration(120).start()
    }

    /** What the drawn tab shows: [tabCount]'s badge, and its icon ([R.drawable.ic_logo] or the plus). */
    private var tabIcon: Int? = null

    /**
     * The tab's count: a badge on the logo when the vault has logins for the form, a plus (a tap
     * adds one) when it has none, the plain logo when it can't tell (locked).
     */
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

    /** The real height of the screen as it is turned now (the navigation bar and cutout included). */
    private fun screenHeight(): Int {
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        val display = getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY)
        @Suppress("DEPRECATION")
        display?.getRealMetrics(metrics)
        return metrics.heightPixels.takeIf { it > 0 } ?: resources.displayMetrics.heightPixels
    }

    private fun maxY(height: Int) = (screenHeight() - height).coerceAtLeast(0)

    /** Turned: the tab moves back onto the screen, at the height it was dragged to as far as it fits. */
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

    /** Slides the tab out past the screen edge, then takes it away ([animate] false: at once). */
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
        // Ends only when not called back (shown again meanwhile): withEndAction skips a cancel.
        view.animate().translationX(width.toFloat()).setDuration(160).setInterpolator(PathInterpolator(0.4f, 0f, 1f, 1f))
            .withEndAction { if (leaving === view) remove() }
            .start()
    }

    private fun tapped() {
        // The same tap already closed the list or the menu (it was outside of it).
        val now = SystemClock.elapsedRealtime()
        if (now - listClosedAt < 300 || now - menuClosedAt < 300) return
        if (list != null) {
            hideList()
            return
        }
        val at = target ?: return
        if (tabCount == 0) {
            // No login here: the list would only offer to add one.
            openAdd()
            return
        }
        if (!isUnlocked()) {
            hideBubble()
            quiet()
            startActivity(PickerActivity.intent(this, at.packageName, at.page, unlockOnly = true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        showList()
    }

    /**
     * The tab's long-press menu, beside it on its left: "Don't show in this app", which turns the
     * button off for the app in front (Settings › Autofill › Excluded apps). A touch outside closes it.
     */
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
            addView(label)
        }
        val tabHeight = dp(TAB_HEIGHT)
        val params = overlayParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH,
        ).apply {
            // Left of the tab (the window's gravity is the right edge), level with its middle.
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
            Log.w("Keycove", "could not show the menu", failed)
        }
    }

    private fun hideMenu() {
        val view = menu ?: return
        menu = null
        menuClosedAt = SystemClock.elapsedRealtime()
        view.animate().cancel()
        runCatching { getSystemService(WindowManager::class.java).removeView(view) }
    }

    /**
     * "Don't show in this app": the button goes for [at]'s app. Unlocked, at once; locked, the
     * vault is unlocked first (in [PickerActivity]), which then turns it off.
     */
    private fun hideForApp(at: Target) {
        hideMenu()
        if (!isUnlocked()) {
            hideBubble()
            quiet()
            startActivity(PickerActivity.intent(this, at.packageName, at.page, excludeBubble = true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        if (ExcludedApps.exclude(at.packageName, ExcludedApps.Part.Bubble)) {
            hideBubble()
            Toast.makeText(this, getString(R.string.excluded_hidden_toast, dev.xacnio.keycove.autofill.appLabel(this, at.packageName)), Toast.LENGTH_SHORT).show()
        }
    }

    /** One of Keycove's screens is opening over the form: the tab stays away until it is in front. */
    private fun quiet() {
        quietUntil = SystemClock.elapsedRealtime() + 1000
    }

    private fun openAll() {
        val at = target ?: return
        hideBubble()
        quiet()
        startActivity(PickerActivity.intent(this, at.packageName, at.page).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** "Add login for <site>": a bottom sheet over the app, the username already typed into the form filled in. */
    private fun openAdd() {
        val at = target ?: return
        val username = typedUsername()
        hideBubble()
        quiet()
        startActivity(AddLoginActivity.intent(this, at.packageName, at.page, username).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /**
     * What the form's username field already holds: the focused field when it takes a username,
     * else the field before the password. Never a password, a code, or a hint shown in an empty field.
     */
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

    // ---- The list by the tab ----

    private fun wantOf(node: AccessibilityNodeInfo): Want {
        if (node.isPassword) return Want.Password
        val described = listOfNotNull(node.hintText, node.viewIdResourceName, node.contentDescription, node.text.takeIf { node.isShowingHintText })
            .joinToString(" ")
            .lowercase(Locale.ROOT)
        // The library's word lists, the same as autofill's.
        return if (formFieldKind(described) == "code") Want.Code else Want.Username
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun showList() {
        val at = target ?: return
        val tab = bubbleParams ?: return
        val node = field ?: return
        if (!isUnlocked()) return
        hideList()
        Session.touch()
        val want = wantOf(node)
        // Archived logins stay out of the fill list, as they do in autofill.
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
        // Every match, not a handful: the panel scrolls when there are many.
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
        val place = at.place ?: dev.xacnio.keycove.autofill.appLabel(this, at.packageName)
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
        view.measure(View.MeasureSpec.makeMeasureSpec(builder.width, View.MeasureSpec.EXACTLY), View.MeasureSpec.UNSPECIFIED)
        val height = view.measuredHeight
        val screen = screenHeight()
        // On the right edge, its header where the tab is: the tab opens into it.
        val params = overlayParams(builder.width, WindowManager.LayoutParams.WRAP_CONTENT, WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH).apply {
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
        // The panel grows out of the tab and shrinks back into it: a rounded rectangle from the
        // tab's bounds to the panel's, rounded at every step.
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
            // Start once the new window is on screen: started earlier, its first frames are lost
            // and the panel jumps out half open.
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
            Log.w("Keycove", "could not show the list", failed)
        }
    }

    /**
     * The panel's shape between the tab (0) and the open panel (1): its outline, which clips
     * it, is a rounded rectangle whose right side runs past the screen edge, so only the left
     * corners show rounded. The list fades in over the second half; the tab under it shows
     * only near 0, where the panel has its shape, so the two hand over without a seam.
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

    /** Shrinks the panel back into the tab, which then takes its place. */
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

    /** Types the focused field's part of [item]: its username, password or current code. */
    private fun pickItem(item: Item, want: Want) {
        val at = target ?: return
        hideList()
        val login = try {
            credentials(item.id, true)
        } catch (failed: KeycoveException) {
            Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
            return
        }
        Session.touch()
        val node = field?.takeIf { it.refresh() } ?: rootInActiveWindow?.let(::focusedField)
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
        val pick = Pick(at, item.id, SystemClock.elapsedRealtime())
        lastPick = pick
        // Picked for an app: the login remembers it.
        AppLinking.remember(this, item.id, at.packageName, at.page)
        // Offered already for this field: the next password field gets it on its own.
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
        /** The app last in front, other than Keycove, the shade and the home screen ([noteFront]). */
        private var front: Target? = null
        private var reopen: Reopen? = null

        private const val TAB_WIDTH = 46
        private const val TAB_HEIGHT = 64

        /** Called by [PickerActivity] once the vault is unlocked: open the list again by the form. */
        fun listWhenBack(packageName: String, page: String?) {
            reopen = Reopen(Target(packageName, page), SystemClock.elapsedRealtime())
        }

        /** Called by [AddLoginActivity] once a login was added: the tab counts again. */
        fun loginAdded() {
            instance?.counted = null
        }

        /** Whether the service is on: Keycove can see the app in front and type into it. */
        val running: Boolean get() = instance != null

        /** The app in front when the shade was pulled down (null: the home screen, or the service is off). */
        fun inFront(): Target? = if (instance != null) front else null

        /** Called by [PickerActivity] and [QuickPickActivity]: type this login into the form once it is back. */
        fun fillWhenBack(packageName: String, page: String?, itemId: String, copyUnfilled: Boolean = false) {
            pending = Pending(Target(packageName, page), itemId, SystemClock.elapsedRealtime(), copyUnfilled)
            instance?.let { service ->
                service.handler.removeCallbacks(service.check)
                service.checkAt = SystemClock.uptimeMillis() + 350
                service.handler.postAtTime(service.check, service.checkAt)
            }
        }
    }
}

/** Words naming a box that takes no sign-in: messages, chats, comments, searches, notes. */
private val NOT_SIGN_IN_WORDS = listOf(
    "message", "mesaj", "chat", "sohbet", "comment", "yorum", "reply", "yanıt", "yanit", "caption", "açıklama",
    "compose", "entry", "status", "durum", "note", "not ekle", "search", "arama", "query", "subject", "konu",
    "emoji", "sticker", "gif", "translate", "çevir",
)
