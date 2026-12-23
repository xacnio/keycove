// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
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
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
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

internal enum class NavTab { Vault, Search, Generator, Settings }

/** Bottom padding for the floating bar; 0 without it. */
internal val LocalBarRoom = staticCompositionLocalOf { 0.dp }

/** Lets the last rows scroll clear of the bar and the system nav bar. */
@Composable
internal fun listBottomRoom(): Dp = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + 96.dp

/** Slides the bar off the bottom edge: with the keyboard up, [showBar] off, or [scroll] going down. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BoxScope.FloatingBar(showBar: Boolean, scroll: BarScroll, content: @Composable () -> Unit) {
    LaunchedEffect(showBar) { scroll.show() }
    // Past the system bar and the shadow too.
    val below = with(LocalDensity.current) { (navigationBarRoom() + 40.dp).roundToPx() }
    AnimatedVisibility(
        visible = showBar && scroll.shown && !WindowInsets.isImeVisible,
        modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 16.dp),
        enter = slideInVertically(tween(260)) { it + below },
        exit = slideOutVertically(tween(260)) { it + below },
    ) {
        content()
    }
}

/** Undo bar and floating bar. */
@Composable
internal fun BoxScope.ListOverlay(
    snackbar: SnackbarHostState,
    haze: HazeState,
    selected: NavTab,
    onVault: () -> Unit,
    onSearch: () -> Unit,
    onAdd: () -> Unit,
    onNavigate: (String) -> Unit,
    scroll: BarScroll,
    showBar: Boolean = true,
) {
    val undoRoom by animateDpAsState(if (showBar && scroll.shown) 84.dp else 16.dp, tween(260), label = "undo bar")
    SnackbarHost(
        snackbar,
        Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = undoRoom),
    ) { data ->
        GlassPill(data.visuals.message, if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) haze else null) {
            data.visuals.actionLabel?.let { label ->
                androidx.compose.material3.TextButton(onClick = { data.performAction() }) {
                    Text(label, color = Palette.AccentText, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
    FloatingBar(showBar, scroll) {
        NavBar(haze, selected, onVault, onSearch, onAdd, onNavigate)
    }
}

/** Tab screen with the bar kept over it. `onNavigate` takes `tab:*` routes and `new:<kind>`. */
@Composable
internal fun TabScreen(tab: NavTab, onNavigate: (String) -> Unit, showBar: Boolean = true, content: @Composable () -> Unit) {
    var adding by rememberSaveable { mutableStateOf(false) }
    val haze = remember { HazeState() }
    val scroll = rememberBarScroll()
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().hazeSource(haze).nestedScroll(scroll)) {
            CompositionLocalProvider(LocalBarRoom provides if (showBar) 88.dp else 0.dp, LocalBarScroll provides scroll) { content() }
        }
        FloatingBar(showBar, scroll) {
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

/** Frosted over [haze] from Android 12; translucent before (no blur behind views). */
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
