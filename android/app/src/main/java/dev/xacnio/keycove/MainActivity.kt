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
import dev.xacnio.keycove.ui.NewSiteLoginScreen
import dev.xacnio.keycove.ui.home.SiteScreen
import dev.xacnio.keycove.ui.item.NewFilesScreen
import dev.xacnio.keycove.ui.ItemDetailScreen
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.NavTab
import dev.xacnio.keycove.ui.SettingsScreen
import dev.xacnio.keycove.ui.SetupFlow
import dev.xacnio.keycove.ui.TabScreen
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
 * `tab:<home|search|generator|settings>` swaps the root (the floating bar). System back pops.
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
    // Which way the last move went: a new screen slides in from the right, back slides it away, and a
    // tab of the floating bar swaps in place (null).
    var forward by remember { mutableStateOf<Boolean?>(true) }
    // Set by the floating bar's Search away from home; home puts the cursor in its search field and clears it.
    var searchPending by rememberSaveable { mutableStateOf(false) }
    // The floating bar's own screens (home, the generator, the settings) are tabs: each is the root of
    // the stack, swapped in place with no back arrow, and what opens from it goes over it.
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
        // A login belongs to a site: open it inside its site's grid, so Back lands on the site's
        // other accounts (as the desktop does) instead of jumping straight out to the list it came
        // from. Skip it when that grid is already the screen underneath.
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
        // Back from another tab's own screen goes home.
        if (stack.size == 1) return tab("home")
        forward = false
        val left = stack.last()
        stack = stack.dropLast(1).ifEmpty { listOf("home") }
        // A screen that is gone for good starts fresh next time.
        if (left !in stack) screens.removeState(left)
    }
    // Composed before the screen, so a screen's own back handling (a sheet, a dialog) comes first.
    BackHandler(enabled = stack != listOf("home")) { pop() }
    val top = stack.last()
    AnimatedContent(
        targetState = top,
        transitionSpec = {
            val move = tween<androidx.compose.ui.unit.IntOffset>(320, easing = FastOutSlowInEasing)
            if (forward == null) {
                fadeIn(tween(180)).togetherWith(fadeOut(tween(180)))
            } else if (forward == true) {
                // Slides only: fading a whole screen draws it offscreen in every frame.
                slideInHorizontally(move) { it }.togetherWith(slideOutHorizontally(move) { -it / 4 })
            } else {
                // Going back, the leaving screen stays on top and slides away to the right.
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
            onAdd = { kind -> push("new:$kind") },
            onBack = pop,
            onNavigate = push,
        )
        top == "trash" -> TrashScreen(onBack = pop, onOpen = open)
        top == "settings" -> SettingsScreen(onBack = pop, onOpen = push, tabBar = true)
        top.startsWith("settings:") -> SettingsScreen(onBack = pop, onOpen = push, start = top.removePrefix("settings:"))
        top == "audit" -> AuditScreen(onBack = pop, onOpen = open)
        top == "emails" -> EmailsScreen(onBack = pop, onOpen = open)
        top == "section" -> SectionScreen(onBack = pop, onOpen = open)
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
