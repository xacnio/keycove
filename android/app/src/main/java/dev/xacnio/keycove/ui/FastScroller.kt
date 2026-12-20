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

/**
 * What the fast scroller needs to know of a lazy list or grid, read only inside `derivedStateOf`,
 * layout and draw lambdas so a scroll never recomposes the list.
 */
private class ScrollModel(
    /** All the items. */
    val total: () -> Int,
    /** The items in view. */
    val visible: () -> Int,
    /** How many items have scrolled past the top, with a fraction for the one cut by the top edge. */
    val position: () -> Float,
    val atEnd: () -> Boolean,
    val scrolling: () -> Boolean,
    /** The key of the item at the top. */
    val firstKey: () -> Any?,
    /** Scrolls to a fractional item position at once. */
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
    // The items on the top row, to turn a row's offset into items.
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

/** A draggable thumb over the right edge of a long [LazyColumn][androidx.compose.foundation.lazy.LazyColumn]. See the grid's for the rest. */
@Composable
fun BoxScope.FastScroller(
    state: LazyListState,
    topPadding: Dp = 4.dp,
    bottomPadding: Dp = 0.dp,
    label: ((Any) -> String?)? = null,
) {
    val model = remember(state) { listModel(state) }
    FastScroller(model, topPadding, bottomPadding, label)
}

/**
 * A draggable thumb over the right edge of a long [LazyVerticalGrid][androidx.compose.foundation.lazy.grid.LazyVerticalGrid],
 * put in the same [Box] after it: it shows while the list scrolls when there are more than about
 * three screens of it, fades a moment after, and drags straight to any place in it. It ends
 * [bottomPadding] above the bottom (the floating bar). [label] names the item at the top by its
 * key, shown in a bubble beside the thumb while it's dragged (a letter, for a list by name).
 */
@Composable
fun BoxScope.FastScroller(
    state: LazyGridState,
    topPadding: Dp = 4.dp,
    bottomPadding: Dp = 0.dp,
    label: ((Any) -> String?)? = null,
) {
    val model = remember(state) { gridModel(state) }
    FastScroller(model, topPadding, bottomPadding, label)
}

private val TouchWidth = 32.dp
private val TouchHeight = 64.dp
private val ThumbHeight = 48.dp

@Composable
private fun BoxScope.FastScroller(model: ScrollModel, topPadding: Dp, bottomPadding: Dp, label: ((Any) -> String?)?) {
    val density = LocalDensity.current
    val touchHeight = with(density) { TouchHeight.toPx() }
    // More than about three screens of items: worth a thumb.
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
    // Where the thumb was last put, for the drag's finger in the track's terms.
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

    // The list follows the finger at once.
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
                        Modifier.pointerInput(model) {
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

/**
 * The fast scroller's bubble for a list of [items] sorted by name: the first letter of the item
 * (or of a site row's first login) at the top, by its key.
 */
@Composable
internal fun letterOf(items: List<Item>): (Any) -> String? = remember(items) {
    val byKey = HashMap<Any, String>(items.size * 2)
    for (item in items) {
        // The library's letter (the first letter or digit, uppercase), as the tiles show it: worked
        // out with the item, not a call per row.
        val letter = item.initial ?: "#"
        byKey[item.id] = letter
        item.site?.let { byKey.putIfAbsent("site:$it", letter) }
    }
    val lookup: (Any) -> String? = { key -> byKey[key] }
    lookup
}

/** The system's navigation bar at the bottom, for a list drawn under it without the floating bar. */
@Composable
internal fun navigationBarRoom(): Dp =
    WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
