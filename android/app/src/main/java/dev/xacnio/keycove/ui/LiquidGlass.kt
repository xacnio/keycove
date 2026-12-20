package dev.xacnio.keycove.ui

import android.os.Build
import android.view.View
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogProperties
import dev.chrisbanes.haze.HazeInputScale
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.HazeStyle
import dev.chrisbanes.haze.HazeTint
import dev.chrisbanes.haze.hazeEffect
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.delay

/*
 * Liquid glass for what floats over the screens: dialogs, menus and toasts. All of them are drawn
 * in the app's own window by [OverlayHost], over the screen blurred with Haze, so it works on every
 * phone from Android 12 on (the system's blur behind windows is off on many, Samsung's among them).
 * The screen is only recorded for the blur while something floats, so it costs nothing otherwise.
 */

/** The edge of a pane of glass: light on the dark theme, a faint dark line on the light one. */
private val glassEdge: Brush
    get() = if (Palette.light) {
        Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.08f), Color.Black.copy(alpha = 0.12f)))
    } else {
        Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.20f), Color.White.copy(alpha = 0.06f)))
    }

/**
 * What floats over the screens of the main window ([OverlayHost]): dialogs and menus are drawn in
 * the window itself, over a blur of the screen made by Haze, so the glass works on every phone
 * (Samsung's, for one, doesn't let apps blur behind their own dialog windows). The blur is only
 * made while something is up. Screens without a host (autofill, passkeys) get Material's own.
 */
object Overlays {
    internal val dialogs = mutableStateListOf<DialogEntry>()
    internal val menus = mutableStateListOf<MenuEntry>()
}

/** The view of the window an [OverlayHost] draws in; null outside one. */
private val LocalOverlayView = staticCompositionLocalOf<View?> { null }

/** Whether this is drawn in the window of an [OverlayHost] (not in a bottom sheet's or a dialog's own window). */
@Composable
private fun overlayHosted(): Boolean = LocalOverlayView.current.let { it != null && it === LocalView.current }

/** A dialog as its caller last drew it; the host shows [content]. */
internal class DialogEntry {
    var onDismiss by mutableStateOf({})
    var properties by mutableStateOf(DialogProperties())
    var content by mutableStateOf<@Composable () -> Unit>({})
}

/** A menu as its caller last drew it, under (or over) [anchor], its parent's place in the window. */
internal class MenuEntry {
    var onDismiss by mutableStateOf({})
    var anchor by mutableStateOf(Rect.Zero)
    var offset by mutableStateOf(DpOffset(0.dp, 0.dp))
    var shape by mutableStateOf<Shape>(RoundedCornerShape(14.dp))
    var content by mutableStateOf<@Composable ColumnScope.() -> Unit>({})
}

/**
 * Material's AlertDialog, as a pane of liquid glass over the blurred screen. The same parameters
 * as the ones Keycove uses, so a file takes it with
 * `import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog`.
 */
@Composable
fun GlassAlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    dismissButton: (@Composable () -> Unit)? = null,
    icon: (@Composable () -> Unit)? = null,
    title: (@Composable () -> Unit)? = null,
    text: (@Composable () -> Unit)? = null,
    containerColor: Color = Palette.Surface,
    properties: DialogProperties = DialogProperties(),
) {
    if (!overlayHosted()) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = onDismissRequest,
            confirmButton = confirmButton,
            modifier = modifier,
            dismissButton = dismissButton,
            icon = icon,
            title = title,
            text = text,
            containerColor = containerColor,
            properties = properties,
        )
        return
    }
    val entry = remember { DialogEntry() }
    SideEffect {
        entry.onDismiss = onDismissRequest
        entry.properties = properties
        entry.content = { DialogBody(icon, title, text, confirmButton, dismissButton) }
    }
    DisposableEffect(entry) {
        Overlays.dialogs.add(entry)
        onDispose { Overlays.dialogs.remove(entry) }
    }
}

/** A dialog's insides, laid out as Material's AlertDialog lays them. */
@Composable
private fun DialogBody(
    icon: (@Composable () -> Unit)?,
    title: (@Composable () -> Unit)?,
    text: (@Composable () -> Unit)?,
    confirmButton: @Composable () -> Unit,
    dismissButton: (@Composable () -> Unit)?,
) {
    Column(Modifier.padding(24.dp)) {
        if (icon != null) {
            CompositionLocalProvider(LocalContentColor provides Palette.AccentText) {
                Box(Modifier.align(Alignment.CenterHorizontally).padding(bottom = 16.dp)) { icon() }
            }
        }
        if (title != null) {
            CompositionLocalProvider(LocalContentColor provides Palette.Text) {
                ProvideTextStyle(MaterialTheme.typography.headlineSmall) {
                    Box(
                        Modifier
                            .padding(bottom = 16.dp)
                            .align(if (icon == null) Alignment.Start else Alignment.CenterHorizontally),
                    ) { title() }
                }
            }
        }
        if (text != null) {
            CompositionLocalProvider(LocalContentColor provides Palette.Dim) {
                ProvideTextStyle(MaterialTheme.typography.bodyMedium) {
                    Box(Modifier.weight(1f, fill = false).padding(bottom = 24.dp)) { text() }
                }
            }
        }
        Row(
            Modifier.align(Alignment.End),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            dismissButton?.invoke()
            confirmButton()
        }
    }
}

/**
 * Material's DropdownMenu as a pane of liquid glass: the screen under it blurred. Taken with
 * `import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu`.
 */
@Composable
fun GlassDropdownMenu(
    expanded: Boolean,
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    offset: DpOffset = DpOffset(0.dp, 0.dp),
    containerColor: Color = Palette.Raised,
    shape: Shape = RoundedCornerShape(14.dp),
    content: @Composable ColumnScope.() -> Unit,
) {
    if (!overlayHosted()) {
        androidx.compose.material3.DropdownMenu(
            expanded = expanded,
            onDismissRequest = onDismissRequest,
            modifier = modifier,
            offset = offset,
            shape = shape,
            containerColor = containerColor,
            content = content,
        )
        return
    }
    val entry = remember { MenuEntry() }
    // Where the parent (what was tapped) is: an empty layout of no size, as Material's popup places one.
    Layout(
        content = {},
        modifier = Modifier.onGloballyPositioned { coordinates ->
            coordinates.parentLayoutCoordinates?.let { entry.anchor = it.boundsInRoot() }
        },
    ) { _, _ -> layout(0, 0) {} }
    SideEffect {
        entry.onDismiss = onDismissRequest
        entry.offset = offset
        entry.shape = shape
        entry.content = content
    }
    if (expanded) {
        DisposableEffect(entry) {
            Overlays.menus.add(entry)
            onDispose { Overlays.menus.remove(entry) }
        }
    }
}

/** The veil over the screen under a dialog: the screen blurred, a little darkened (lightened on the light theme). */
private val veilGlass: HazeStyle
    @Composable get() = HazeStyle(
        backgroundColor = Palette.Background,
        tints = listOf(HazeTint(if (Palette.light) Color.White.copy(alpha = 0.35f) else Color.Black.copy(alpha = 0.40f))),
        blurRadius = 12.dp,
        noiseFactor = 0f,
    )

/** A dialog's or a menu's pane: the screen under it blurred more, under a veil of the surface. */
private val paneGlass: HazeStyle
    @Composable get() = HazeStyle(
        backgroundColor = Palette.Background,
        tints = listOf(HazeTint(if (Palette.light) Color.White.copy(alpha = 0.62f) else Palette.Surface.copy(alpha = 0.62f))),
        blurRadius = 28.dp,
        noiseFactor = 0.03f,
    )

/** One dialog over a veil; a tap on the veil or Back closes it, as its properties allow. */
@Composable
private fun DialogLayer(entry: DialogEntry, haze: HazeState?) {
    val properties = entry.properties
    BackHandler(enabled = properties.dismissOnBackPress) { entry.onDismiss() }
    val shown = remember { MutableTransitionState(false).apply { targetState = true } }
    val nothing = remember { MutableInteractionSource() }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        AnimatedVisibility(shown, enter = fadeIn(tween(160)), exit = fadeOut()) {
            Box(
                Modifier
                    .fillMaxSize()
                    .then(
                        if (haze != null) {
                            Modifier.hazeEffect(haze, veilGlass) { inputScale = HazeInputScale.Fixed(0.5f) }
                        } else {
                            Modifier.background(Color.Black.copy(alpha = if (Palette.light) 0.3f else 0.55f))
                        },
                    )
                    .clickable(nothing, indication = null) { if (properties.dismissOnClickOutside) entry.onDismiss() },
            )
        }
        val shape = RoundedCornerShape(28.dp)
        AnimatedVisibility(
            shown,
            modifier = Modifier.imePadding().systemBarsPadding(),
            enter = fadeIn(tween(160)) + scaleIn(tween(200), initialScale = 0.94f),
            exit = fadeOut(),
        ) {
            Box(
                Modifier
                    .padding(horizontal = 28.dp, vertical = 24.dp)
                    .widthIn(min = 280.dp, max = 560.dp)
                    .clip(shape)
                    .then(
                        if (haze != null) {
                            Modifier.hazeEffect(haze, paneGlass) { inputScale = HazeInputScale.Fixed(0.5f) }
                        } else {
                            Modifier.background(Palette.Surface)
                        },
                    )
                    .border(1.dp, glassEdge, shape)
                    // Taps on the pane stay on it.
                    .clickable(nothing, indication = null) {},
            ) {
                CompositionLocalProvider(LocalContentColor provides Palette.Text) { entry.content() }
            }
        }
    }
}

/** One menu under (or, with no room, over) what opened it; a tap anywhere else or Back closes it. */
@Composable
private fun MenuLayer(entry: MenuEntry, haze: HazeState?) {
    BackHandler { entry.onDismiss() }
    val nothing = remember { MutableInteractionSource() }
    val shown = remember { MutableTransitionState(false).apply { targetState = true } }
    val density = LocalDensity.current
    val margin = with(density) { 8.dp.roundToPx() }
    val offsetX = with(density) { entry.offset.x.roundToPx() }
    val offsetY = with(density) { entry.offset.y.roundToPx() }
    val anchor = entry.anchor
    val shape = entry.shape
    val top = WindowInsets.systemBars.getTop(density) + margin
    val bottom = WindowInsets.systemBars.getBottom(density) + margin
    Box(Modifier.fillMaxSize().clickable(nothing, indication = null) { entry.onDismiss() })
    Layout(
        content = {
            AnimatedVisibility(
                shown,
                enter = fadeIn(tween(120)) + scaleIn(tween(160), initialScale = 0.9f, transformOrigin = TransformOrigin(0.5f, 0f)),
                exit = fadeOut(),
            ) {
                Column(
                    Modifier
                        .clip(shape)
                        .then(
                            if (haze != null) {
                                Modifier.hazeEffect(haze, paneGlass) { inputScale = HazeInputScale.Fixed(0.5f) }
                            } else {
                                Modifier.background(Palette.Raised)
                            },
                        )
                        .border(1.dp, glassEdge, shape)
                        .clickable(nothing, indication = null) {}
                        .padding(vertical = 8.dp)
                        .width(IntrinsicSize.Max)
                        .verticalScroll(rememberScrollState()),
                ) {
                    CompositionLocalProvider(LocalContentColor provides Palette.Text) { entry.content(this) }
                }
            }
        },
        // The host fills the window, so this layout's place is the window's: the anchor's coordinates hold here.
        modifier = Modifier.fillMaxSize(),
    ) { measurables, constraints ->
        val placeable = measurables.firstOrNull()?.measure(
            Constraints(maxWidth = (constraints.maxWidth - 2 * margin).coerceAtLeast(0), maxHeight = (constraints.maxHeight - top - bottom).coerceAtLeast(0)),
        )
        layout(constraints.maxWidth, constraints.maxHeight) {
            if (placeable == null) return@layout
            val left = anchor.left.toInt() + offsetX
            val below = anchor.bottom.toInt() + offsetY
            val above = anchor.top.toInt() - offsetY - placeable.height
            val y = when {
                below + placeable.height <= constraints.maxHeight - bottom -> below
                above >= top -> above
                else -> (constraints.maxHeight - placeable.height - bottom).coerceAtLeast(top)
            }
            val x = left.coerceIn(margin, (constraints.maxWidth - placeable.width - margin).coerceAtLeast(margin))
            placeable.place(x, y)
        }
    }
}


// ---- Toasts ----

/**
 * Short messages at the bottom of the main screens, in glass. Screens call [rememberToast]; where
 * no [OverlayHost] is showing (the autofill and passkey screens) the system's toast is used.
 */
object Toaster {
    internal var hosts = 0
    internal var shown by mutableStateOf<Shown?>(null)

    internal data class Shown(val text: String, val at: Long, val top: Boolean = false)

    val hosted: Boolean get() = hosts > 0

    /** [top]: under the status bar, clear of the system's own toasts and copy confirmation at the bottom. */
    fun show(text: String, top: Boolean = false) {
        if (text.isBlank()) return
        shown = Shown(text, System.nanoTime(), top)
    }
}

/** The glass style of floating things in the app's own window (the bar, toasts): the page blurred under a thin veil. */
val floatingGlass: HazeStyle
    @Composable get() = HazeStyle(
        backgroundColor = Palette.Background,
        tints = listOf(HazeTint(if (Palette.light) Color.White.copy(alpha = 0.6f) else Palette.Raised.copy(alpha = 0.55f))),
        blurRadius = 24.dp,
        noiseFactor = 0.04f,
    )

/**
 * Holds [content] and draws what floats over it: [Toaster]'s messages, dialogs and menus. The
 * screen is only recorded for their blur while one is up (or going).
 */
@Composable
fun OverlayHost(content: @Composable () -> Unit) {
    DisposableEffect(Unit) {
        Toaster.hosts++
        onDispose { Toaster.hosts-- }
    }
    val haze = remember { HazeState() }
    val shown = Toaster.shown
    val visible = remember { MutableTransitionState(false) }
    var text by remember { mutableStateOf("") }
    var top by remember { mutableStateOf(false) }
    LaunchedEffect(shown) {
        if (shown == null) {
            visible.targetState = false
            return@LaunchedEffect
        }
        text = shown.text
        top = shown.top
        visible.targetState = true
        delay(2600)
        if (Toaster.shown == shown) Toaster.shown = null
    }
    val live = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    val floating = visible.currentState || visible.targetState || Overlays.dialogs.isNotEmpty() || Overlays.menus.isNotEmpty()
    val recording = live && floating
    val blur = if (live) haze else null
    CompositionLocalProvider(LocalOverlayView provides LocalView.current) {
        Box(Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxSize().then(if (recording) Modifier.hazeSource(haze) else Modifier)) { content() }
            AnimatedVisibility(
                visibleState = visible,
                modifier = if (top) {
                    Modifier
                        .align(Alignment.TopCenter)
                        .statusBarsPadding()
                        .padding(start = 24.dp, end = 24.dp, top = 12.dp)
                } else {
                    Modifier
                        .align(Alignment.BottomCenter)
                        .navigationBarsPadding()
                        .imePadding()
                        .padding(start = 24.dp, end = 24.dp, bottom = 96.dp)
                },
                enter = fadeIn() + scaleIn(initialScale = 0.92f) + slideInVertically { if (top) -it / 2 else it / 2 },
                exit = fadeOut() + scaleOut(targetScale = 0.96f) + slideOutVertically { if (top) -it / 3 else it / 3 },
            ) {
                GlassPill(text, blur)
            }
            // Only the topmost dialog is shown; what it opened over waits under it.
            Overlays.dialogs.lastOrNull()?.let { entry -> key(entry) { DialogLayer(entry, blur) } }
            Overlays.menus.lastOrNull()?.let { entry -> key(entry) { MenuLayer(entry, blur) } }
        }
    }
}

/** A toast's pill: a check in the accent and the words, on glass ([haze]'s blur, or solid before Android 12). */
@Composable
internal fun GlassPill(text: String, haze: HazeState?, trailing: (@Composable () -> Unit)? = null) {
    val shape = CircleShape
    Row(
        Modifier
            .widthIn(max = 440.dp)
            .heightIn(min = 44.dp)
            .clip(shape)
            .then(
                if (haze != null) {
                    Modifier.hazeEffect(haze, floatingGlass) { inputScale = HazeInputScale.Fixed(0.5f) }
                } else {
                    Modifier.background(Palette.Raised.copy(alpha = 0.95f))
                },
            )
            .border(1.dp, glassEdge, shape)
            .padding(start = 8.dp, end = if (trailing != null) 6.dp else 18.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            Modifier
                .size(26.dp)
                .clip(CircleShape)
                .background(Palette.Accent.copy(alpha = 0.22f))
                .border(1.dp, Palette.Accent.copy(alpha = 0.35f), CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Outlined.Check, null, tint = Palette.AccentText, modifier = Modifier.size(15.dp))
        }
        Text(
            text,
            color = Palette.Text,
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium,
            fontSize = 14.sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        trailing?.invoke()
    }
}
