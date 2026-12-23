// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp

/** Hides the floating bar on scrolling down and brings it back on scrolling up. See [ShowBarAtTop]. */
@Stable
internal class BarScroll(private val slop: Float) : NestedScrollConnection {
    var shown by mutableStateOf(true)
        private set

    /** Distance in the current direction; the bar reacts after [slop], not to a trembling finger. */
    private var run = 0f

    fun show() {
        run = 0f
        shown = true
    }

    /** [down] is how far the content went towards its end, in pixels. */
    fun moved(down: Float) {
        if (down * run < 0f) run = 0f
        run += down
        if (run > slop) shown = false else if (run < -slop) shown = true
    }

    // Only what the list really scrolled: one that fits the screen never hides the bar.
    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (consumed.y != 0f) moved(-consumed.y)
        return Offset.Zero
    }
}

/** The bar over the current tab, for its scrolling content; null without one. */
internal val LocalBarScroll = staticCompositionLocalOf<BarScroll?> { null }

@Composable
internal fun rememberBarScroll(): BarScroll {
    val slop = with(LocalDensity.current) { 12.dp.toPx() }
    return remember(slop) { BarScroll(slop) }
}

/** At the top the bar always shows, also when the list got there by itself (a filter, a jump). */
@Composable
internal fun ShowBarAtTop(state: ScrollableState, bar: BarScroll? = LocalBarScroll.current) {
    if (bar == null) return
    LaunchedEffect(state, bar) {
        snapshotFlow { state.canScrollBackward }.collect { below -> if (!below) bar.show() }
    }
}
