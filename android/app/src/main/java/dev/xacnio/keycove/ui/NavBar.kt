package dev.xacnio.keycove.ui

import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.HazeStyle
import dev.chrisbanes.haze.HazeTint
import dev.chrisbanes.haze.hazeEffect
import dev.chrisbanes.haze.hazeSource
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.home.AddItemSheet
import dev.xacnio.keycove.ui.home.glyphIcon

/** The tab of the floating bar that is lit. */
internal enum class NavTab { Vault, Search, Generator, Settings }

/** Extra room at the bottom of a scrolling page for the floating bar over it; none without the bar. */
internal val LocalBarRoom = staticCompositionLocalOf { 0.dp }

/**
 * Room a list under the floating bar leaves at its bottom, so its last rows can scroll out from
 * under the bar (and the system's navigation bar below it).
 */
@Composable
internal fun listBottomRoom(): Dp = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + 96.dp

/**
 * Over the bottom of home and the category lists: the Undo bar, and the floating bar — the vault,
 * search, a new item in the middle, the password generator and the settings. The bar hides while
 * the keyboard is up, and blurs what scrolls under it from [haze] (the list marks itself with
 * `hazeSource`). It slides away while [showBar] is off (while choosing many).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BoxScope.ListOverlay(
    snackbar: SnackbarHostState,
    haze: HazeState,
    selected: NavTab,
    onVault: () -> Unit,
    onSearch: () -> Unit,
    onAdd: () -> Unit,
    onNavigate: (String) -> Unit,
    showBar: Boolean = true,
) {
    SnackbarHost(
        snackbar,
        Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = if (showBar) 84.dp else 16.dp),
    ) { data ->
        // The same glass pill as the toasts, its action (undo) at the end.
        GlassPill(data.visuals.message, if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) haze else null) {
            data.visuals.actionLabel?.let { label ->
                androidx.compose.material3.TextButton(onClick = { data.performAction() }) {
                    Text(label, color = Palette.AccentText, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
    AnimatedVisibility(
        visible = showBar && !WindowInsets.isImeVisible,
        modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 16.dp),
        enter = fadeIn() + slideInVertically { it / 2 },
        exit = fadeOut() + slideOutVertically { it / 2 },
    ) {
        NavBar(haze, selected, onVault, onSearch, onAdd, onNavigate)
    }
}

/**
 * A screen that is one of the floating bar's own tabs (the generator, the settings), with the bar
 * over its bottom so it stays while moving between them. `onNavigate` takes the bar's routes
 * (`tab:home`, `tab:search`, `tab:generator`, `tab:settings`) and `new:<kind>`.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TabScreen(tab: NavTab, onNavigate: (String) -> Unit, showBar: Boolean = true, content: @Composable () -> Unit) {
    var adding by rememberSaveable { mutableStateOf(false) }
    val haze = remember { HazeState() }
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().hazeSource(haze)) {
            CompositionLocalProvider(LocalBarRoom provides if (showBar) 88.dp else 0.dp) { content() }
        }
        AnimatedVisibility(
            visible = showBar && !WindowInsets.isImeVisible,
            modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 16.dp),
            enter = fadeIn() + slideInVertically { it / 2 },
            exit = fadeOut() + slideOutVertically { it / 2 },
        ) {
            NavBar(haze, tab, { onNavigate("tab:home") }, { onNavigate("tab:search") }, { adding = true }, onNavigate)
        }
    }
    if (adding) {
        AddItemSheet(
            null,
            onPick = { kind ->
                adding = false
                onNavigate("new:$kind")
            },
            onClosed = { adding = false },
        )
    }
}

/**
 * The floating bar itself: a capsule centered over the bottom, as wide as its tabs, with a light top
 * sheen and edge. From Android 12 it is frosted glass over what scrolls under it (blurred from
 * [haze]); before that, Android can't blur behind a view, so it stays a translucent raised surface.
 */
@Composable
private fun NavBar(
    haze: HazeState,
    selected: NavTab,
    onVault: () -> Unit,
    onSearch: () -> Unit,
    onAdd: () -> Unit,
    onNavigate: (String) -> Unit,
) {
    val view = LocalView.current
    fun tap(action: () -> Unit) {
        view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        action()
    }
    val shape = CircleShape
    Row(
        Modifier
            .shadow(16.dp, shape, clip = false)
            .clip(shape)
            .then(
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    Modifier.hazeEffect(haze, glass) { inputScale = dev.chrisbanes.haze.HazeInputScale.Fixed(0.5f) }
                } else {
                    Modifier.background(Palette.Raised.copy(alpha = 0.86f))
                },
            )
            .background(Brush.verticalGradient(listOf(if (Palette.light) Color.White.copy(alpha = 0.5f) else Color.White.copy(alpha = 0.07f), Color.Transparent)))
            .border(1.dp, Palette.ink(0.10f), shape)
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        NavItem(Icons.Outlined.GridView, stringResource(R.string.nav_home), selected == NavTab.Vault) { tap(onVault) }
        NavItem(Icons.Outlined.Search, stringResource(R.string.nav_search), selected == NavTab.Search) { tap(onSearch) }
        Box(
            Modifier
                .padding(horizontal = 6.dp)
                .size(48.dp)
                .shadow(8.dp, CircleShape)
                .clip(CircleShape)
                .background(Palette.Accent)
                .clickable(role = Role.Button) { tap(onAdd) },
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Outlined.Add, contentDescription = stringResource(R.string.home_new_item), tint = Color.White)
        }
        NavItem(glyphIcon("Sparkle"), stringResource(R.string.nav_generator), selected == NavTab.Generator) {
            tap { onNavigate("tab:generator") }
        }
        NavItem(Icons.Outlined.Settings, stringResource(R.string.settings), selected == NavTab.Settings) {
            tap { onNavigate("tab:settings") }
        }
    }
}

/** The bar's frosted glass: the page blurred, under a thin veil of the raised surface. */
private val glass
    @Composable get() = floatingGlass

@Composable
private fun NavItem(icon: ImageVector, label: String, selected: Boolean, onClick: () -> Unit) {
    val tint = if (selected) Palette.AccentText else Palette.Dim
    Column(
        Modifier
            .width(58.dp)
            .height(48.dp)
            .clip(CircleShape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.18f) else Color.Transparent)
            .selectable(selected = selected, role = Role.Tab, onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(22.dp))
        Spacer(Modifier.height(2.dp))
        Text(
            label,
            color = tint,
            style = MaterialTheme.typography.labelSmall,
            fontSize = 10.sp,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
