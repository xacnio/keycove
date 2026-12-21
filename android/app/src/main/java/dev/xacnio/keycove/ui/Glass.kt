// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

/** Blurred backdrop pane (Android 12+, inside a [Backdrop]). Older versions get the tint alone. */
@Composable
fun Modifier.glass(shape: Shape, tint: Color? = null): Modifier {
    val frost = LocalFrost.current
    val light = Palette.light
    val pane = if (frost != null) {
        // Relative to the backdrop, so a screen slide doesn't redraw the pane. Null in a dialog: its own
        // window has no backdrop behind it (and asking throws).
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

/** Keeps text on the background readable over bright pictures. None on the light theme. */
val TextLift: Shadow get() = if (Palette.light) Shadow.None else Shadow(Color.Black.copy(alpha = 0.55f), blurRadius = 8f)
