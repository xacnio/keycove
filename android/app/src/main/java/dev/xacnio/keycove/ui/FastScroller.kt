// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlin.math.floor
import kotlin.math.roundToInt
import uniffi.keycove_mobile.Item

/** Read only in `derivedStateOf`, layout and draw so scrolling never recomposes the list. */
private class ScrollModel(
    val total: () -> Int,
    val visible: () -> Int,
    /** Items scrolled past the top, with a fraction for the partially visible one. */
    val position: () -> Float,
    val atEnd: () -> Boolean,
    val scrolling: () -> Boolean,
    val firstKey: () -> Any?,
    val jump: suspend (Float) -> Unit,
)

private fun listModel(state: LazyListState) = ScrollModel(
    total = { state.layoutInfo.totalItemsCount },
    visible = { state.layoutInfo.visibleItemsInfo.size },
    position = {
        val first = state.firstVisibleItemIndex
        val size = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == first }?.size ?: 0
        first + if (size > 0) state.firstVisibleItemScrollOffset / size.toFloat() else 0f
    },
    atEnd = { !state.canScrollForward },
    scrolling = { state.isScrollInProgress },
    firstKey = { state.layoutInfo.visibleItemsInfo.firstOrNull()?.key },
    jump = { target ->
        val index = floor(target).toInt()
        val size = state.layoutInfo.visibleItemsInfo.let { seen -> seen.firstOrNull { it.index == index }?.size ?: seen.map { it.size }.average().takeIf { !it.isNaN() }?.toInt() ?: 0 }
        state.scrollToItem(index, ((target - index) * size).toInt())
    },
)

private fun gridModel(state: LazyGridState): ScrollModel {
    // Items per row, to turn a row offset into items.
    fun perRow(): Int {
        val seen = state.layoutInfo.visibleItemsInfo
        val row = seen.firstOrNull()?.row ?: return 1
        return seen.count { it.row == row }.coerceAtLeast(1)
    }
    fun rowHeight(): Int = state.layoutInfo.visibleItemsInfo.firstOrNull()?.size?.height ?: 0
    return ScrollModel(
        total = { state.layoutInfo.totalItemsCount },
        visible = { state.layoutInfo.visibleItemsInfo.size },
        position = {
            val height = rowHeight()
            state.firstVisibleItemIndex + if (height > 0) state.firstVisibleItemScrollOffset / height.toFloat() * perRow() else 0f
        },
        atEnd = { !state.canScrollForward },
        scrolling = { state.isScrollInProgress },
        firstKey = { state.layoutInfo.visibleItemsInfo.firstOrNull()?.key },
        jump = { target ->
            val index = floor(target).toInt()
            state.scrollToItem(index, ((target - index) / perRow() * rowHeight()).toInt())
        },
    )
}

/** [LazyColumn][androidx.compose.foundation.lazy.LazyColumn] variant; see the grid one. */
@Composable
internal fun BoxScope.FastScroller(
    state: LazyListState,
    topPadding: Dp = 4.dp,
    bottomPadding: Dp = 0.dp,
    bar: BarScroll? = LocalBarScroll.current,
    label: ((Any) -> String?)? = null,
) {
    val model = remember(state) { listModel(state) }
    FastScroller(model, topPadding, bottomPadding, bar, label)
}

/**
 * Fast scroller, placed in the same [Box] after the grid. Shown while scrolling lists longer than
 * about three screens. [label] maps the top item's key to the drag bubble text.
 */
@Composable
internal fun BoxScope.FastScroller(
    state: LazyGridState,
    topPadding: Dp = 4.dp,
    bottomPadding: Dp = 0.dp,
    bar: BarScroll? = LocalBarScroll.current,
    label: ((Any) -> String?)? = null,
) {
    val model = remember(state) { gridModel(state) }
    FastScroller(model, topPadding, bottomPadding, bar, label)
}

private val TouchWidth = 32.dp
private val TouchHeight = 64.dp
private val ThumbHeight = 48.dp

@Composable
private fun BoxScope.FastScroller(model: ScrollModel, topPadding: Dp, bottomPadding: Dp, bar: BarScroll?, label: ((Any) -> String?)?) {
    val density = LocalDensity.current
    val touchHeight = with(density) { TouchHeight.toPx() }
    val long by remember(model) {
        derivedStateOf {
            val visible = model.visible()
            visible > 0 && model.total() > visible * 3
        }
    }
    val progress = remember(model) {
        derivedStateOf {
            if (model.atEnd()) {
                1f
            } else {
                val room = (model.total() - model.visible()).coerceAtLeast(1)
                (model.position() / room).coerceIn(0f, 1f)
            }
        }
    }
    val scrolling by remember(model) { derivedStateOf { model.scrolling() } }
    var dragging by remember { mutableStateOf(false) }
    var dragFraction by remember { mutableFloatStateOf(0f) }
    var track by remember { mutableIntStateOf(0) }
    val placedTop = remember { FloatArray(1) }

    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(long, scrolling, dragging) {
        if (long && (scrolling || dragging)) {
            shown = true
        } else if (shown) {
            if (long) delay(1200)
            shown = false
        }
    }
    val fade = animateFloatAsState(if (shown) 1f else 0f, tween(if (shown) 150 else 300), label = "fast scroller")
    val width = animateDpAsState(if (dragging) 8.dp else 4.dp, tween(120), label = "fast scroller width")

    val latestModel by rememberUpdatedState(model)
    LaunchedEffect(Unit) {
        snapshotFlow { if (dragging) dragFraction else null }.filterNotNull().collectLatest { fraction ->
            val m = latestModel
            val total = m.total()
            if (total <= 0) return@collectLatest
            if (fraction >= 0.995f) {
                m.jump((total - 1).toFloat())
            } else {
                m.jump(fraction * (total - m.visible()).coerceAtLeast(0))
            }
        }
    }

    if (!long && !shown) return
    val accent = Palette.Accent
    Box(
        Modifier
            .align(Alignment.TopEnd)
            .fillMaxSize()
            .padding(top = topPadding, bottom = bottomPadding)
            .onSizeChanged { track = it.height }
            .graphicsLayer { alpha = fade.value },
    ) {
        fun top(): Float {
            val fraction = if (dragging) dragFraction else progress.value
            return fraction * (track - touchHeight).coerceAtLeast(0f)
        }
        if (dragging && label != null) {
            val letter by remember(model, label) { derivedStateOf { model.firstKey()?.let(label) } }
            letter?.let { text ->
                Box(
                    Modifier
                        .align(Alignment.TopEnd)
                        .offset { IntOffset(-(TouchWidth + 12.dp).roundToPx(), (top() + (touchHeight - 52.dp.toPx()) / 2).roundToInt()) }
                        .size(52.dp)
                        .clip(CircleShape)
                        .background(Color.Black.copy(alpha = 0.62f))
                        .drawBehind { drawCircle(accent.copy(alpha = 0.5f), style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx())) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(text, color = Color.White, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleLarge)
                }
            }
        }
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .offset {
                    val at = top()
                    placedTop[0] = at
                    IntOffset(0, at.roundToInt())
                }
                .size(TouchWidth, TouchHeight)
                .then(
                    if (shown) {
                        Modifier.pointerInput(model, bar) {
                            awaitEachGesture {
                                val down = awaitFirstDown()
                                down.consume()
                                val grab = down.position.y
                                dragFraction = progress.value
                                dragging = true
                                try {
                                    drag(down.id) { change ->
                                        val room = (track - touchHeight).coerceAtLeast(1f)
                                        dragFraction = ((placedTop[0] + change.position.y - grab) / room).coerceIn(0f, 1f)
                                        // The thumb moves the list without a scroll gesture.
                                        bar?.moved(change.positionChange().y)
                                        change.consume()
                                    }
                                } finally {
                                    dragging = false
                                }
                            }
                        }
                    } else {
                        Modifier
                    },
                )
                .drawBehind {
                    val w = width.value.toPx()
                    val h = ThumbHeight.toPx()
                    val color = if (dragging) accent else Palette.ink(0.5f)
                    drawRoundRect(
                        color,
                        topLeft = Offset(size.width - w - 4.dp.toPx(), (size.height - h) / 2),
                        size = Size(w, h),
                        cornerRadius = CornerRadius(w / 2),
                    )
                },
        )
    }
}

/** Bubble label for name-sorted lists: the top item's initial. */
@Composable
internal fun letterOf(items: List<Item>): (Any) -> String? = remember(items) {
    val byKey = HashMap<Any, String>(items.size * 2)
    for (item in items) {
        // The library's precomputed initial, as on the tiles.
        val letter = item.initial ?: "#"
        byKey[item.id] = letter
        item.site?.let { byKey.putIfAbsent("site:$it", letter) }
    }
    val lookup: (Any) -> String? = { key -> byKey[key] }
    lookup
}

/** For lists drawn under the nav bar without the floating bar. */
@Composable
internal fun navigationBarRoom(): Dp =
    WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
