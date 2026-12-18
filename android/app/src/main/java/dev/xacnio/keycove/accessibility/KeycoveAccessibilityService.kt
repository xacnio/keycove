package dev.xacnio.keycove.accessibility

import dev.xacnio.keycove.Look
import androidx.compose.ui.graphics.toArgb
import android.graphics.drawable.GradientDrawable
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
import android.view.animation.PathInterpolator
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Toast
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.autofill.domainOf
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

/**
 * The floating Keycove button. When a text field of a sign-in form gets the focus in any app or
 * browser, a tab appears on the right edge of the screen (it can be dragged up and down). A tap
 * opens a small list beside it with the logins for that app or site (the browser's address bar
 * tells which site): in a username field it types the username, in a password field the
 * password, with the login just picked on top, and in a one-time code field the code.
 * "All logins" opens a bottom sheet with every login and a search; a locked vault is unlocked
 * in that sheet first.
 *
 * Works where the autofill service cannot (browsers without autofill support, apps that turn it
 * off). The button is an accessibility overlay, so no "display over other apps" permission is
 * needed.
 */
class KeycoveAccessibilityService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val check = Runnable { evaluate() }
    private var bubble: View? = null
    private var bubbleParams: WindowManager.LayoutParams? = null
    private var list: View? = null
    private var listMorph: Morph? = null
    private var listClosedAt = 0L
    private var target: Target? = null
    private var field: AccessibilityNodeInfo? = null
    private var homePackages: Set<String> = emptySet()
    private var lastEditable: AccessibilityNodeInfo? = null
    /** The login last typed from the list, offered first for the next field of the same form. */
    private var lastPick: Pick? = null
    private var offered: Pick? = null

    /** Where the button was shown: the app, and the site when it is a browser. */
    data class Target(val packageName: String, val domain: String?)

    /** What the focused field takes. */
    private enum class Want { Username, Password, Code }

    private class Pick(val target: Target, val itemId: String, val at: Long)

    /** A login picked in [PickerActivity], to type into the form once it is back in front. */
    private class Pending(val target: Target, val itemId: String, val at: Long)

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
            // Keycove itself in front (its sheet) hides the tab; a plan to fill waits in pending.
            hideBubble()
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
        var domain = urlBar?.text?.toString()?.let(::domainOf)
        if (Browsers.isBrowser(app) && domain == null) {
            hideBubble()
            return
        }
        // An in-app browser (a WebView, not a browser we know): the field has no URL bar, but the
        // app usually shows the host in its own toolbar. Read it from there — never from the page
        // itself (a link on the page would be the wrong site), so the list matches the real site
        // instead of the host app. Autofill already gets this through the framework's webDomain.
        if (domain == null && !Browsers.isBrowser(app) && inWebView(focused)) {
            domain = chromeHost(root)
        }
        // A login also starts with its username alone (Google, Microsoft: the password comes on
        // the next page), so a field that says it is one counts, as does a site with a login saved.
        if (Features.bubbleOnlyLogins && !focused.isPassword && !hasPassword(root) &&
            !looksLikeUsername(focused) && !hasSavedLogin(Target(app, domain))
        ) {
            hideBubble()
            return
        }
        debug { "show for $app $domain" }
        val at = Target(app, domain)
        if (target != at) hideList()
        field = focused
        showBubble(at)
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

    /** The text field with the input focus: by the framework, in the tree, or from the last event. */
    private fun focusedField(root: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable }?.let { return it }
        editables(root).firstOrNull { it.isFocused }?.let { return it }
        val last = lastEditable ?: return null
        return last.takeIf { it.refresh() && it.isFocused && it.isEditable && it.packageName == root.packageName }
    }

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
     * won't pass [domainOf], which keeps links and headings on the page from being mistaken for it.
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
                    .firstNotNullOfOrNull(::domainOf)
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
        return USERNAME_WORDS.any { it in described } && NOT_USERNAME_WORDS.none { it in described }
    }

    /** Whether the vault (when open) has a login for [at]; asked once a minute per form. */
    private fun hasSavedLogin(at: Target): Boolean {
        if (!isUnlocked()) return false
        val now = SystemClock.elapsedRealtime()
        savedLogins?.let { (target, found, time) -> if (target == at && now - time < 60_000) return found }
        val found = runCatching { findLogins(at.domain, at.packageName.takeIf { at.domain == null }).isNotEmpty() }.getOrDefault(false)
        savedLogins = Triple(at, found, now)
        return found
    }

    private var savedLogins: Triple<Target, Boolean, Long>? = null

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

    // ---- The edge tab ----

    @SuppressLint("ClickableViewAccessibility", "InflateParams")
    /** The tab in the accent's colours: the right end of the panel header's gradient (EdgeList). */
    private fun tabBackground(): GradientDrawable {
        val start = androidx.compose.ui.graphics.lerp(Look.accent, Look.accentEnd, 0.85f).toArgb()
        val radius = 32 * resources.displayMetrics.density
        return GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, intArrayOf(start, Look.accentEnd.toArgb())).apply {
            cornerRadii = floatArrayOf(radius, radius, 0f, 0f, 0f, 0f, radius, radius)
            setStroke(resources.displayMetrics.density.toInt().coerceAtLeast(1), 0x40FFFFFF)
        }
    }

    private fun showBubble(at: Target) {
        target = at
        if (bubble != null) return
        val manager = getSystemService(WindowManager::class.java)
        val view = LayoutInflater.from(this).inflate(R.layout.bubble, null)
        view.background = tabBackground()
        val density = resources.displayMetrics.density
        // The window gets the tab's size itself: an inflated root without a parent loses it.
        val tabHeight = (TAB_HEIGHT * density).toInt()
        val params = WindowManager.LayoutParams(
            (TAB_WIDTH * density).toInt(),
            tabHeight,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.END
            x = 0
            y = Session.prefs().getInt("edge_y", (200 * density).toInt()).coerceIn(0, maxY(tabHeight))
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
                    touched.animate().translationX(-4 * density).setDuration(80).start()
                }
                MotionEvent.ACTION_MOVE -> {
                    val moved = event.rawY - downY
                    if (!dragged && abs(moved) > slop) {
                        dragged = true
                        hideList()
                    }
                    if (dragged) {
                        params.y = (startY + moved).toInt().coerceIn(0, maxY(tabHeight))
                        manager.updateViewLayout(touched, params)
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    touched.animate().translationX(0f).setDuration(120).start()
                    if (dragged) {
                        Session.prefs().edit().putInt("edge_y", params.y).apply()
                    } else if (event.action == MotionEvent.ACTION_UP) {
                        tapped()
                    }
                }
            }
            true
        }
        try {
            manager.addView(view, params)
            view.translationX = 40 * density
            view.animate().translationX(0f).setDuration(180).start()
            bubble = view
            bubbleParams = params
        } catch (failed: Exception) {
            Log.w("Keycove", "could not show the button", failed)
        }
    }

    private fun maxY(height: Int) = (resources.displayMetrics.heightPixels - height).coerceAtLeast(0)

    private fun hideBubble() {
        hideList()
        val view = bubble ?: return
        bubble = null
        bubbleParams = null
        try {
            getSystemService(WindowManager::class.java).removeView(view)
        } catch (_: Exception) {
        }
    }

    private fun tapped() {
        // The same tap already closed the list (it was outside of it).
        if (SystemClock.elapsedRealtime() - listClosedAt < 300) return
        if (list != null) {
            hideList()
            return
        }
        val at = target ?: return
        if (!isUnlocked()) {
            hideBubble()
            startActivity(PickerActivity.intent(this, at.packageName, at.domain, unlockOnly = true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        showList()
    }

    private fun openAll() {
        val at = target ?: return
        hideBubble()
        startActivity(PickerActivity.intent(this, at.packageName, at.domain).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    // ---- The list by the tab ----

    private fun wantOf(node: AccessibilityNodeInfo): Want {
        if (node.isPassword) return Want.Password
        val described = listOfNotNull(node.hintText, node.viewIdResourceName, node.contentDescription, node.text.takeIf { node.isShowingHintText })
            .joinToString(" ")
            .lowercase(Locale.ROOT)
        val code = CODE_WORDS.any { it in described } ||
            (("code" in described || "kod" in described) && NOT_CODE_WORDS.none { it in described })
        return if (code) Want.Code else Want.Username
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
        val all = runCatching { items() }.getOrDefault(emptyList()).filter { it.kind == "login" && (want != Want.Code || it.hasTotp) }
        val matches = runCatching { findLogins(at.domain, at.packageName.takeIf { at.domain == null }) }.getOrDefault(emptyList())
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
        val place = at.domain ?: dev.xacnio.keycove.autofill.appLabel(this, at.packageName)
        val builder = EdgeList(this)
        val tabHeight = builder.dp(TAB_HEIGHT)
        val view = builder.build(
            heading, place, rows, getString(R.string.edge_none), tabHeight,
            onPick = { pickItem(it, want) },
            onAll = ::openAll,
            onClose = ::hideList,
        )
        view.measure(View.MeasureSpec.makeMeasureSpec(builder.width, View.MeasureSpec.EXACTLY), View.MeasureSpec.UNSPECIFIED)
        val height = view.measuredHeight
        val screen = resources.displayMetrics.heightPixels
        val params = WindowManager.LayoutParams(
            builder.width,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            // On the right edge, its header where the tab is: the tab opens into it.
            gravity = Gravity.TOP or Gravity.END
            x = 0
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
            bubble?.alpha = 1f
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
        private var reopen: Reopen? = null

        private const val TAB_WIDTH = 46
        private const val TAB_HEIGHT = 64

        private val CODE_WORDS = listOf(
            "otp", "2fa", "totp", "mfa", "one-time", "one time", "onetime", "verification", "verify",
            "authenticator", "doğrulama", "dogrulama", "tek kullanımlık", "güvenlik kodu",
        )
        private val USERNAME_WORDS = listOf(
            "email", "e-mail", "e_mail", "mail", "user", "login", "log in", "log_in", "signin", "sign in", "sign_in",
            "identifier", "account", "kullanıcı", "kullanici", "e-posta", "eposta", "oturum", "giriş", "giris",
        )
        private val NOT_USERNAME_WORDS = listOf("search", "arama", "query", "newsletter", "bülten", "subscribe", "abone")
        private val NOT_CODE_WORDS = listOf("promo", "coupon", "kupon", "zip", "postal", "posta", "country", "ülke", "referral", "invite", "davet", "discount", "indirim")

        /** Called by [PickerActivity] once the vault is unlocked: open the list again by the form. */
        fun listWhenBack(packageName: String, domain: String?) {
            reopen = Reopen(Target(packageName, domain), SystemClock.elapsedRealtime())
        }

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
