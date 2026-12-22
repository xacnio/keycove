// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.os.Bundle
import android.view.WindowManager
import android.os.Build
import android.view.MotionEvent
import android.view.Window
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.Palette
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.LaunchedEffect
import android.content.Intent
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.ui.CategoryListScreen
import dev.xacnio.keycove.ui.EditItemScreen
import dev.xacnio.keycove.ui.NewSiteLoginScreen
import dev.xacnio.keycove.ui.home.SiteScreen
import dev.xacnio.keycove.ui.item.NewFilesScreen
import dev.xacnio.keycove.ui.ItemDetailScreen
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.NavTab
import dev.xacnio.keycove.ui.BiometricQuestion
import dev.xacnio.keycove.ui.OlderVaultDialog
import dev.xacnio.keycove.ui.OnboardScreen
import dev.xacnio.keycove.ui.Onboarding
import dev.xacnio.keycove.ui.SettingsScreen
import dev.xacnio.keycove.ui.SetupFlow
import dev.xacnio.keycove.ui.TabScreen
import dev.xacnio.keycove.ui.UnlockScreen
import dev.xacnio.keycove.ui.VaultConflictDialog
import dev.xacnio.keycove.ui.VaultHome
import dev.xacnio.keycove.ui.home.TrashScreen
import dev.xacnio.keycove.ui.home.ArchiveScreen
import dev.xacnio.keycove.ui.tools.AuditScreen
import dev.xacnio.keycove.ui.tools.EmailsScreen
import dev.xacnio.keycove.ui.tools.GeneratorScreen
import dev.xacnio.keycove.ui.tools.SectionScreen

/**
 * Edge-to-edge window kept out of screenshots and the recents preview (not in debug builds).
 * [ScreenCapture] can allow screenshots; the preview stays hidden. Call before super.onCreate.
 */
fun FragmentActivity.keycoveWindow() {
    enableEdgeToEdge(
        statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
    )
    if (!BuildConfig.DEBUG) window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
    ScreenCapture.attach(this)
    refuseCoveredTouches()
}

/** Another app's window over ours could show something else than what the tap does. */
private fun FragmentActivity.refuseCoveredTouches() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        window.setHideOverlayWindows(true)
        return
    }
    val inner = window.callback ?: return
    val covered = MotionEvent.FLAG_WINDOW_IS_OBSCURED or
        (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED else 0)
    window.callback = object : Window.Callback by inner {
        override fun dispatchTouchEvent(event: MotionEvent): Boolean {
            if (event.flags and covered == 0) return inner.dispatchTouchEvent(event)
            if (event.actionMasked == MotionEvent.ACTION_DOWN) {
                Toast.makeText(this@refuseCoveredTouches, R.string.touch_covered, Toast.LENGTH_LONG).show()
            }
            return true
        }
    }
}

class MainActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        // Debug: `keycove-demo://store?lang=..&screen=..` opens the store screenshot demo (StoreDemo).
        val storeLink = StoreDemo.link(intent)?.takeIf { savedInstanceState == null || StoreDemo.restart }
        StoreDemo.restart = false
        if (storeLink != null) StoreDemo.start(this, storeLink) else if (StoreDemo.active) StoreDemo.applyLocale(this)
        // A demo link starts with fresh screens, not the ones saved before it.
        super.onCreate(if (storeLink != null) null else savedInstanceState)
        // Debug: `--es demo conflict` shows the vault conflict screen.
        if (BuildConfig.DEBUG && intent?.getStringExtra("demo") == "conflict") dev.xacnio.keycove.sync.CloudSync.demoConflict()
        setContent {
            KeycoveTheme {
                dev.xacnio.keycove.ui.OverlayHost {
                    Root(this@MainActivity)
                    // Over every screen, the lock screen too: the permission and installer screens can lock the vault.
                    CompositionLocalProvider(dev.xacnio.keycove.ui.LocalOverLock provides true) { dev.xacnio.keycove.ui.UpdateDialog() }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (StoreDemo.link(intent) != null) {
            setIntent(intent)
            StoreDemo.restart = true
            recreate()
        }
    }

    // A screen opened for a result (picker, sign-in) is not leaving the app.
    @Deprecated("Called by the activity result launchers")
    override fun startActivityForResult(intent: Intent, requestCode: Int, options: Bundle?) {
        if (requestCode >= 0) Session.awaitingResult = true
        @Suppress("DEPRECATION")
        super.startActivityForResult(intent, requestCode, options)
    }

    @Deprecated("Called by the activity result launchers")
    override fun startIntentSenderForResult(
        intent: android.content.IntentSender, requestCode: Int, fillInIntent: Intent?, flagsMask: Int, flagsValues: Int, extraFlags: Int, options: Bundle?,
    ) {
        if (requestCode >= 0) Session.awaitingResult = true
        @Suppress("DEPRECATION")
        super.startIntentSenderForResult(intent, requestCode, fillInIntent, flagsMask, flagsValues, extraFlags, options)
    }

    override fun onUserInteraction() {
        super.onUserInteraction()
        Session.touch()
    }

    override fun onResume() {
        // Whatever was opened for a result is over, also one that only paused this screen.
        Session.awaitingResult = false
        super.onResume()
        Session.refresh()
    }

    override fun onDestroy() {
        // Closed (swiped from Recents or Back on the root): lock now, even if autofill keeps the process.
        if (isFinishing && !isChangingConfigurations && Session.state.value == VaultState.Unlocked) Session.lock()
        super.onDestroy()
    }
}

@Composable
private fun Root(activity: FragmentActivity) {
    val state by Session.state.collectAsState()
    val profile by Profiles.active.collectAsState()
    val switching by Profiles.switching.collectAsState()
    // While a switch waits for the old vault to be left, show nothing of it.
    if (switching) {
        Backdrop {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator(color = Palette.Accent) }
        }
        return
    }
    // Each profile starts with fresh screens.
    key(profile?.id) {
        when (state) {
            VaultState.None -> SetupFlow()
            VaultState.Locked -> UnlockScreen(
                biometricAvailable = remember(state) { Biometric.canUnlock(activity) },
                onBiometric = { onFallback -> Biometric.unlock(activity, onUnlocked = {}, onFallback = onFallback) },
            )
            VaultState.Unlocked -> Vault()
        }
    }
}

/**
 * Routes: `home`, `list:<category>`, `detail:<id>`, `edit:<id>`, `new:<kind>`, `newfav:<kind>`,
 * `trash`, `archive`, `settings`, `audit`, `audit:<filter>`, `section`, `generator`, `onboard`,
 * `tab:<home|search|generator|settings>` (swaps the root).
 */
@Composable
private fun Vault() {
    val context = LocalContext.current
    var stack by rememberSaveable {
        mutableStateOf(StoreDemo.takeStack() ?: if (Onboarding.pending) listOf("home", "onboard") else listOf("home"))
    }
    val screens = rememberSaveableStateHolder()
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose { }
    }
    val autofillOn = remember(resumed) { Features.autofillOn(context) || Features.accessibilityOn(context) }
    // true slides in from the right, false back, null swaps a tab in place.
    var forward by remember { mutableStateOf<Boolean?>(true) }
    var searchPending by rememberSaveable { mutableStateOf(false) }
    // Floating bar tabs replace the stack root.
    fun tab(name: String) {
        val next = listOf(if (name == "search") "home" else name)
        if (name == "search") searchPending = true
        if (next == stack) return
        forward = null
        val gone = stack.filter { it !in next }
        stack = next
        gone.forEach { screens.removeState(it) }
    }
    fun push(screen: String) {
        if (screen.startsWith("tab:")) return tab(screen.removePrefix("tab:"))
        forward = true
        // Open a login inside its site's grid so Back lands on the site's other accounts.
        if (screen.startsWith("detail:")) {
            val id = screen.removePrefix("detail:")
            val item = Session.itemList.value.firstOrNull { it.id == id }
            val site = item?.site?.takeIf { item.kind == "login" && it.isNotBlank() }
            if (site != null && stack.last() != "site:$site") {
                stack = stack + "site:$site" + screen
                return
            }
        }
        stack = stack + screen
    }
    fun pop() {
        if (stack.size == 1) return tab("home")
        forward = false
        val left = stack.last()
        stack = stack.dropLast(1).ifEmpty { listOf("home") }
        if (left !in stack) screens.removeState(left)
    }
    val shortcut by Shortcuts.pending.collectAsState()
    LaunchedEffect(shortcut) {
        val route = shortcut ?: return@LaunchedEffect
        Shortcuts.consume()
        push(route)
    }
    // Before the screen, so a screen's own back handling wins.
    BackHandler(enabled = stack != listOf("home")) { pop() }
    val top = stack.last()
    AnimatedContent(
        targetState = top,
        transitionSpec = {
            val move = tween<androidx.compose.ui.unit.IntOffset>(320, easing = FastOutSlowInEasing)
            if (forward == null) {
                fadeIn(tween(180)).togetherWith(fadeOut(tween(180)))
            } else if (forward == true) {
                // Slide only: fading draws the whole screen offscreen each frame.
                slideInHorizontally(move) { it }.togetherWith(slideOutHorizontally(move) { -it / 4 })
            } else {
                slideInHorizontally(move) { -it / 4 }.togetherWith(slideOutHorizontally(move) { it })
                    .apply { targetContentZIndex = -1f }
            }
        },
        label = "screens",
    ) { route ->
        screens.SaveableStateProvider(route) {
            Screen(route, autofillOn, ::push, ::pop, searchPending) { searchPending = false }
        }
    }
    VaultConflictDialog()
    OlderVaultDialog()
    BiometricQuestion()
}

@Composable
private fun Screen(
    top: String,
    autofillOn: Boolean,
    push: (String) -> Unit,
    pop: () -> Unit,
    searchPending: Boolean,
    onSearchShown: () -> Unit,
) {
    val open = { id: String -> push("detail:$id") }
    when {
        top.startsWith("detail:") -> {
            val id = top.removePrefix("detail:")
            ItemDetailScreen(id, onBack = pop, onEdit = { push("edit:$id") }, onTag = { tag -> push("list:tag:$tag") })
        }
        top.startsWith("edit:") -> EditItemScreen(top.removePrefix("edit:").ifEmpty { null }, null) { pop() }
        // `new:<kind>|<tag>` from a tag list adds the tag; `newfav:<kind>` starts as a favorite.
        top.startsWith("new:") || top.startsWith("newfav:") -> {
            val favorite = top.startsWith("newfav:")
            val kind = top.substringAfter(':').substringBefore('|').ifEmpty { "login" }
            val tag = top.substringAfter('|', "").ifEmpty { null }
            if (kind == "document") {
                NewFilesScreen(tag, favorite) { added ->
                    pop()
                    if (added != null) open(added)
                }
            } else {
                EditItemScreen(null, kind, tag, favorite) { saved ->
                    pop()
                    if (saved != null) open(saved)
                }
            }
        }
        top.startsWith("site:") -> {
            val site = top.removePrefix("site:")
            SiteScreen(site, onOpen = { open(it.id) }, onAdd = { push("newsite:$site") }, onBack = pop)
        }
        top.startsWith("newsite:") -> NewSiteLoginScreen(top.removePrefix("newsite:")) { saved ->
            pop()
            if (saved != null) open(saved)
        }
        top.startsWith("list:") -> CategoryListScreen(
            top.removePrefix("list:"),
            onOpen = { open(it.id) },
            onAdd = { kind, tag, favorite -> push((if (favorite) "newfav:" else "new:") + kind + tag?.let { "|$it" }.orEmpty()) },
            onBack = pop,
            onNavigate = push,
        )
        top == "trash" -> TrashScreen(onBack = pop, onOpen = open)
        top == "archive" -> ArchiveScreen(onBack = pop, onOpen = { open(it.id) })
        top == "settings" -> SettingsScreen(onBack = pop, onOpen = push, tabBar = true)
        top.startsWith("settings:") -> SettingsScreen(onBack = pop, onOpen = push, start = top.removePrefix("settings:"))
        top == "audit" -> AuditScreen(onBack = pop, onOpen = open)
        top == Shortcuts.RENEWALS -> AuditScreen(onBack = pop, onOpen = open, startOnRenewals = true)
        top.startsWith("audit:") -> AuditScreen(onBack = pop, onOpen = open, startFilter = top.removePrefix("audit:"))
        top == "emails" -> EmailsScreen(onBack = pop, onOpen = open)
        top == "section" -> SectionScreen(onBack = pop, onOpen = open)
        top == "onboard" -> OnboardScreen(onClose = pop)
        top == "generator" -> TabScreen(NavTab.Generator, push) { GeneratorScreen(onBack = null) }
        else -> VaultHome(
            autofillOn = autofillOn,
            onOpen = { open(it.id) },
            onAdd = { kind -> push("new:$kind") },
            onSettings = { push("settings") },
            onNavigate = push,
            searchPending = searchPending,
            onSearchShown = onSearchShown,
        )
    }
}
