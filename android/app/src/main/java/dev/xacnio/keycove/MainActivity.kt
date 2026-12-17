package dev.xacnio.keycove

import android.os.Bundle
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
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
import dev.xacnio.keycove.ui.item.NewFilesScreen
import dev.xacnio.keycove.ui.ItemDetailScreen
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.SettingsScreen
import dev.xacnio.keycove.ui.SetupFlow
import dev.xacnio.keycove.ui.UnlockScreen
import dev.xacnio.keycove.ui.VaultConflictDialog
import dev.xacnio.keycove.ui.VaultHome
import dev.xacnio.keycove.ui.home.TrashScreen
import dev.xacnio.keycove.ui.tools.AuditScreen
import dev.xacnio.keycove.ui.tools.EmailsScreen
import dev.xacnio.keycove.ui.tools.GeneratorScreen
import dev.xacnio.keycove.ui.tools.SectionScreen

/**
 * Dark edge-to-edge window, kept out of screenshots and the recent-apps preview (debug builds
 * excepted, for testing). Call before super.onCreate.
 */
fun FragmentActivity.keycoveWindow() {
    enableEdgeToEdge(
        statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
    )
    if (!BuildConfig.DEBUG) window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
}

class MainActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        // Debug builds: `--es demo conflict` shows the vault conflict without Drive (for testing).
        if (BuildConfig.DEBUG && intent?.getStringExtra("demo") == "conflict") dev.xacnio.keycove.sync.CloudSync.demoConflict()
        setContent { KeycoveTheme { Root(this) } }
    }

    override fun onUserInteraction() {
        super.onUserInteraction()
        Session.touch()
    }

    override fun onResume() {
        super.onResume()
        Session.refresh()
    }
}

@Composable
private fun Root(activity: FragmentActivity) {
    val state by Session.state.collectAsState()
    when (state) {
        VaultState.None -> SetupFlow()
        VaultState.Locked -> UnlockScreen(
            biometricAvailable = remember(state) { Biometric.canUnlock(activity) },
            onBiometric = { onFallback -> Biometric.unlock(activity, onUnlocked = {}, onFallback = onFallback) },
        )
        VaultState.Unlocked -> Vault()
    }
}

/**
 * The open vault: a small stack of screens, kept across rotation. Routes: `home`,
 * `list:<category>`, `detail:<id>`, `edit:<id>`, `new:<kind>`, `trash`, `settings`, `audit`, `section`, `generator`.
 * System back pops.
 */
@Composable
private fun Vault() {
    val context = LocalContext.current
    var stack by rememberSaveable { mutableStateOf(listOf("home")) }
    // Screens under the top keep their state (search, category, scroll) while another is open.
    val screens = rememberSaveableStateHolder()
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose { }
    }
    val autofillOn = remember(resumed) { Features.autofillOn(context) || Features.accessibilityOn(context) }
    // Which way the last move went: a new screen slides in from the right, back slides it away.
    var forward by remember { mutableStateOf(true) }
    fun push(screen: String) {
        forward = true
        stack = stack + screen
    }
    fun pop() {
        forward = false
        val left = stack.last()
        stack = stack.dropLast(1).ifEmpty { listOf("home") }
        // A screen that is gone for good starts fresh next time.
        if (left !in stack) screens.removeState(left)
    }
    // Composed before the screen, so a screen's own back handling (a sheet, a dialog) comes first.
    BackHandler(enabled = stack.size > 1) { pop() }
    val top = stack.last()
    AnimatedContent(
        targetState = top,
        transitionSpec = {
            val move = tween<androidx.compose.ui.unit.IntOffset>(320, easing = FastOutSlowInEasing)
            val fade = tween<Float>(220)
            if (forward) {
                (slideInHorizontally(move) { it } + fadeIn(fade, initialAlpha = 0.6f))
                    .togetherWith(slideOutHorizontally(move) { -it / 4 } + fadeOut(fade, targetAlpha = 0.6f))
            } else {
                // Going back, the leaving screen stays on top and slides away to the right.
                (slideInHorizontally(move) { -it / 4 } + fadeIn(fade, initialAlpha = 0.6f))
                    .togetherWith(slideOutHorizontally(move) { it } + fadeOut(fade, targetAlpha = 0.6f))
                    .apply { targetContentZIndex = -1f }
            }
        },
        label = "screens",
    ) { route ->
        screens.SaveableStateProvider(route) { Screen(route, autofillOn, ::push, ::pop) }
    }
    VaultConflictDialog()
}

@Composable
private fun Screen(top: String, autofillOn: Boolean, push: (String) -> Unit, pop: () -> Unit) {
    val open = { id: String -> push("detail:$id") }
    when {
        top.startsWith("detail:") -> {
            val id = top.removePrefix("detail:")
            ItemDetailScreen(id, onBack = pop, onEdit = { push("edit:$id") })
        }
        top.startsWith("edit:") -> EditItemScreen(top.removePrefix("edit:").ifEmpty { null }, null) { pop() }
        top == "new:document" -> NewFilesScreen { added ->
            pop()
            if (added != null) open(added)
        }
        top.startsWith("new:") -> EditItemScreen(null, top.removePrefix("new:").ifEmpty { "login" }) { saved ->
            pop()
            // A new item opens on its own page, as the desktop selects it.
            if (saved != null) open(saved)
        }
        top.startsWith("list:") -> CategoryListScreen(
            top.removePrefix("list:"),
            onOpen = { open(it.id) },
            onAdd = { kind -> push("new:$kind") },
            onBack = pop,
            onNavigate = push,
        )
        top == "trash" -> TrashScreen(onBack = pop, onOpen = open)
        top == "settings" -> SettingsScreen(onBack = pop, onOpen = push)
        top == "audit" -> AuditScreen(onBack = pop, onOpen = open)
        top == "emails" -> EmailsScreen(onBack = pop, onOpen = open)
        top == "section" -> SectionScreen(onBack = pop, onOpen = open)
        top == "generator" -> GeneratorScreen(onBack = pop)
        else -> VaultHome(
            autofillOn = autofillOn,
            onOpen = { open(it.id) },
            onAdd = { kind -> push("new:$kind") },
            onSettings = { push("settings") },
            onNavigate = push,
        )
    }
}
