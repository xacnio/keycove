package dev.xacnio.keycove

import android.os.Bundle
import android.view.WindowManager
import androidx.activity.compose.setContent
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.ui.EditLoginScreen
import dev.xacnio.keycove.ui.ItemDetailScreen
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.SettingsScreen
import dev.xacnio.keycove.ui.SetupFlow
import dev.xacnio.keycove.ui.UnlockScreen
import dev.xacnio.keycove.ui.VaultHome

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

/** The open vault: a small stack of screens, kept across rotation. */
@Composable
private fun Vault() {
    val context = LocalContext.current
    var stack by rememberSaveable { mutableStateOf(listOf("home")) }
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose { }
    }
    val autofillOn = remember(resumed) { Features.autofillOn(context) || Features.accessibilityOn(context) }
    fun push(screen: String) {
        stack = stack + screen
    }
    fun pop() {
        stack = stack.dropLast(1).ifEmpty { listOf("home") }
    }
    val top = stack.last()
    when {
        top.startsWith("detail:") -> {
            val id = top.removePrefix("detail:")
            ItemDetailScreen(id, onBack = ::pop, onEdit = { push("edit:$id") })
        }
        top.startsWith("edit:") -> EditLoginScreen(top.removePrefix("edit:").ifEmpty { null }) { saved ->
            pop()
            if (saved != null && stack.last() == "home") push("detail:$saved")
        }
        top == "settings" -> SettingsScreen(onBack = ::pop)
        else -> VaultHome(
            autofillOn = autofillOn,
            onOpen = { push("detail:${it.id}") },
            onAdd = { push("edit:") },
            onSettings = { push("settings") },
        )
    }
}

