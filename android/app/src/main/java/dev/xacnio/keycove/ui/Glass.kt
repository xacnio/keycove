package dev.xacnio.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.unit.IntOffset
import kotlin.math.roundToInt

/**
 * A pane of glass cut to [shape], as iOS's Liquid Glass panes are: the screen's background blurred
 * behind it (Android 12 and later, inside a [Backdrop]) under a smoky tint dark enough for light
 * text on a bright picture, a light sheen at the top and a bright edge. Before Android 12, which
 * can't blur behind a view, the tint alone lets the backdrop's colours show through. [tint]
 * colours it a little (a selected tile).
 */
@Composable
fun Modifier.glass(shape: Shape, tint: Color? = null): Modifier {
    val frost = LocalFrost.current
    // On the light theme the pane is milky white with a faint dark edge.
    val light = Palette.light
    val pane = if (frost != null) {
        // Where the pane is in the window, to draw the part of the blurred backdrop under it.
        // Relative to the backdrop: unchanged while a whole screen slides in (the backdrop moves
        // with it), so only a scroll redraws the pane.
        // None in a dialog: it is a window of its own, so the backdrop is not behind it (and
        // asking where the pane is relative to it throws).
        var at by remember { mutableStateOf<Offset?>(null) }
        Modifier
            .onGloballyPositioned { pane ->
                val backdrop = frost.coordinates
                at = if (backdrop != null && backdrop.isAttached && pane.isAttached &&
                    backdrop.findRootCoordinates() == pane.findRootCoordinates()
                ) {
                    backdrop.localPositionOf(pane, Offset.Zero)
                } else {
                    null
                }
            }
            .drawBehind {
                val image = frost.image
                val backdrop = frost.size
                val offset = at
                if (image != null && offset != null && backdrop.width > 0 && backdrop.height > 0) {
                    drawImage(
                        image,
                        dstOffset = IntOffset(-offset.x.roundToInt(), -offset.y.roundToInt()),
                        dstSize = backdrop,
                        filterQuality = FilterQuality.Low,
                    )
                    drawRect(if (light) Color.White.copy(alpha = 0.55f) else Color.Black.copy(alpha = 0.34f))
                } else {
                    drawRect(if (light) Color.White.copy(alpha = 0.6f) else Color.Black.copy(alpha = 0.22f))
                }
            }
    } else {
        Modifier.background(if (light) Color.White.copy(alpha = 0.6f) else Color.Black.copy(alpha = 0.22f))
    }
    return this
        .clip(shape)
        .then(pane)
        .background(
            Brush.verticalGradient(
                listOf(
                    (tint ?: Color.White).copy(alpha = if (tint != null) 0.20f else if (light) 0.45f else 0.085f),
                    (tint ?: Color.White).copy(alpha = if (tint != null) 0.10f else if (light) 0.25f else 0.03f),
                ),
            ),
        )
        .border(
            1.dp,
            if (light) {
                Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.07f), Color.Black.copy(alpha = 0.10f)))
            } else {
                Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.18f), Color.White.copy(alpha = 0.05f)))
            },
            shape,
        )
}

/** A soft dark shadow under text that sits right on the background, so it reads on a bright picture too. */
/** None on the light theme, where the text is dark. */
val TextLift: Shadow get() = if (Palette.light) Shadow.None else Shadow(Color.Black.copy(alpha = 0.55f), blurRadius = 8f)
