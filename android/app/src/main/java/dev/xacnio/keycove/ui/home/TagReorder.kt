// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.moveInOrder
import kotlin.math.abs

/** A draggable row: its lazy [key] and the item [ids] it moves (all logins for a site row). */
class ReorderRow(
    val key: String,
    val ids: List<String>,
    val item: Item? = null,
    val subtitle: String? = null,
    val nested: Boolean = false,
    val site: SiteEntry.Site? = null,
    val open: Boolean = false,
)

/** Manual order for Favorites or a tag (`moveInOrder`); the held row draws over the list. */
@Stable
class ListReorder internal constructor(private val list: LazyListState) {
    internal var rows: List<ReorderRow> = emptyList()

    internal var shown: List<Item> = emptyList()

    /** Dragging a chosen row moves all chosen ids. */
    internal var chosen: Set<String> = emptySet()

    /** Saves the new order if it changed; false on failure. */
    internal var onDrop: (List<String>) -> Boolean = { false }
    internal var tick: (HapticFeedbackType) -> Unit = {}
    internal var edge = 0f

    /** Long press actions by key, run when a hold ends without moving. */
    internal val longPresses = HashMap<String, () -> Unit>()

    var held by mutableStateOf<String?>(null)
        private set

    /** Order during a drag; null means as listed. */
    var preview by mutableStateOf<List<String>?>(null)
        private set

    /** Saved order shown until the list reloads, so the old one doesn't flash. */
    private var settled by mutableStateOf<Pair<List<Item>, List<String>>?>(null)

    var carrying by mutableIntStateOf(0)
        private set

    private var finger by mutableFloatStateOf(0f)
    private var grab = 0f
    private var autoScroll by mutableFloatStateOf(0f)
    private var moved = false
    private var moving: List<String> = emptyList()
    internal var heldHeight = 0

    val heldRow: ReorderRow? get() = held?.let { key -> rows.firstOrNull { it.key == key } }

    fun arrange(shown: List<Item>): List<Item> {
        settled?.let { (base, order) -> if (base === shown) return ordered(shown, order) }
        return preview?.let { ordered(shown, it) } ?: shown
    }

    internal fun relisted(shown: List<Item>) {
        if (settled?.first !== shown) settled = null
    }

    private fun ordered(shown: List<Item>, order: List<String>): List<Item> {
        val byId = shown.associateBy { it.id }
        val placed = order.mapNotNullTo(LinkedHashSet()) { byId[it] }
        return placed.toList() + shown.filter { it !in placed }
    }

    fun overlayTop(): Float {
        val viewport = list.layoutInfo.viewportSize.height.toFloat()
        val top = finger - grab
        return if (viewport > 0f) top.coerceIn(0f, (viewport - heldHeight).coerceAtLeast(0f)) else top
    }

    /** Offsets start after the top padding. */
    private fun top(info: LazyListItemInfo): Float = (info.offset - list.layoutInfo.viewportStartOffset).toFloat()

    private fun rowAt(y: Float): Pair<LazyListItemInfo, ReorderRow>? {
        val byKey = rows.associateBy { it.key }
        return list.layoutInfo.visibleItemsInfo.firstNotNullOfOrNull { info ->
            val t = top(info)
            if (y >= t && y < t + info.size) byKey[info.key as? String]?.let { info to it } else null
        }
    }

    private fun lift(y: Float): Boolean {
        val (info, row) = rowAt(y) ?: return false
        val selected = chosen
        moving = when {
            row.ids.any { it in selected } -> (row.ids + selected).distinct()
            else -> row.ids
        }
        carrying = if (row.ids.any { it in selected } && moving.size > 1) moving.size else 0
        finger = y
        grab = y - top(info)
        heldHeight = info.size
        moved = false
        settled = null
        held = row.key
        tick(HapticFeedbackType.LongPress)
        return true
    }

    private fun begin() {
        moved = true
        preview = shown.map { it.id }
    }

    private fun move(y: Float) {
        finger = y
        val anchor = finger - grab + heldHeight / 2f
        val viewport = list.layoutInfo.viewportSize.height.toFloat()
        val bottom = viewport - list.layoutInfo.afterContentPadding * 0.6f
        autoScroll = when {
            anchor < edge && list.canScrollBackward -> -((edge - anchor) / edge).coerceAtMost(1f) * 18f
            viewport > 0f && anchor > bottom - edge && list.canScrollForward -> ((anchor - (bottom - edge)) / edge).coerceAtMost(1f) * 18f
            else -> 0f
        }
        // Rows swap only while the list stands still.
        if (autoScroll == 0f) step()
    }

    internal fun step() {
        val key = held ?: return
        val current = preview ?: return
        val center = finger - grab + heldHeight / 2f
        val (info, target) = rowAt(center) ?: return
        if (target.key == key || target.ids.all { it in moving }) return
        val heldAt = rows.indexOfFirst { it.key == key }
        val targetAt = rows.indexOf(target)
        if (heldAt < 0 || targetAt < 0) return
        val down = targetAt > heldAt
        // Swap only once the held row would sit under the finger: rows differ in height.
        val t = top(info)
        if (down && center < t + info.size - heldHeight) return
        if (!down && center > t + heldHeight) return
        val at = target.ids.map { current.indexOf(it) }.filter { it >= 0 }
        if (at.isEmpty()) return
        val to = when {
            // Past an open site's row: its logins follow one by one.
            down && target.site != null && target.open -> return
            down -> at.max() + 1
            else -> at.min()
        }
        val next = moveInOrder(current, moving, to.toUInt())
        if (next != current) {
            preview = next
            tick(HapticFeedbackType.TextHandleMove)
        }
    }

    private fun drop() {
        val result = preview
        val base = shown
        val longPress = if (!moved) held?.let { longPresses[it] } else null
        reset()
        if (result != null && result != base.map { it.id } && onDrop(result)) settled = base to result
        longPress?.invoke()
    }

    private fun reset() {
        held = null
        preview = null
        autoScroll = 0f
        carrying = 0
        moved = false
        moving = emptyList()
    }

    internal suspend fun scrollWhileHeld() {
        if (held == null) return
        list.scroll {
            while (held != null) {
                if (autoScroll != 0f) {
                    // Hit the end: stop scrolling so the row can settle.
                    if (scrollBy(autoScroll) == 0f) {
                        autoScroll = 0f
                        step()
                    }
                }
                withFrameNanos { }
            }
        }
    }

    /** Consumes every move after the hold so the row under the finger neither opens nor scrolls. */
    internal suspend fun PointerInputScope.gestures() = awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        val long = awaitLongPressOrCancellation(down.id) ?: return@awaitEachGesture
        if (!lift(long.position.y)) return@awaitEachGesture
        var travel = 0f
        try {
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                val change = event.changes.firstOrNull { it.id == long.id }
                if (change == null) {
                    reset()
                    return@awaitEachGesture
                }
                if (!change.pressed) {
                    // A cancelled touch arrives consumed: nothing is saved.
                    if (change.isConsumed) {
                        reset()
                    } else {
                        change.consume()
                        drop()
                    }
                    return@awaitEachGesture
                }
                val delta = change.positionChange()
                change.consume()
                if (!moved) {
                    travel += abs(delta.y) + abs(delta.x)
                    if (travel > viewConfiguration.touchSlop) begin()
                }
                if (moved) move(change.position.y)
            }
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            reset()
            throw cancelled
        }
    }
}

@Composable
fun rememberListReorder(
    list: LazyListState,
    shown: List<Item>,
    chosen: Set<String>,
    onDrop: (List<String>) -> Boolean,
): ListReorder {
    val reorder = remember(list) { ListReorder(list) }
    val haptics = LocalHapticFeedback.current
    val edge = with(LocalDensity.current) { 96.dp.toPx() }
    val drop by rememberUpdatedState(onDrop)
    reorder.shown = shown
    reorder.chosen = chosen
    reorder.onDrop = { drop(it) }
    reorder.tick = { haptics.performHapticFeedback(it) }
    reorder.edge = edge
    LaunchedEffect(shown) { reorder.relisted(shown) }
    LaunchedEffect(reorder.held) { reorder.scrollWhileHeld() }
    return reorder
}

fun Modifier.reorderable(reorder: ListReorder?): Modifier =
    if (reorder == null) this else pointerInput(reorder) { with(reorder) { gestures() } }

/** A row's long press while reordering is on (the list's hold starts drags instead). */
@Composable
internal fun RegisterLongPress(reorder: ListReorder?, key: String, action: () -> Unit) {
    if (reorder == null) return
    val latest by rememberUpdatedState(action)
    DisposableEffect(reorder, key) {
        val call = { latest() }
        reorder.longPresses[key] = call
        onDispose { if (reorder.longPresses[key] === call) reorder.longPresses.remove(key) }
    }
}

@Composable
fun ReorderOverlay(reorder: ListReorder, actions: RowActions, codes: Boolean) {
    val row = reorder.heldRow ?: return
    Box(
        Modifier
            .zIndex(1f)
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .onSizeChanged { if (it.height > 0) reorder.heldHeight = it.height }
            .graphicsLayer {
                translationY = reorder.overlayTop()
                scaleX = 1.03f
                scaleY = 1.03f
                shadowElevation = 6.dp.toPx()
                shape = RoundedCornerShape(14.dp)
                clip = false
            },
    ) {
        val site = row.site
        if (site != null) {
            SiteRow(site, row.open, actions.selection, Modifier, onToggle = {}, onSite = {})
        } else if (row.item != null) {
            HomeRow(row.item, actions, codes, subtitle = row.subtitle, nested = row.nested)
        }
        val count = reorder.carrying
        if (count > 1) {
            Box(
                Modifier
                    .align(Alignment.TopEnd)
                    .offset(x = 4.dp, y = (-4).dp)
                    .size(24.dp)
                    .clip(CircleShape)
                    .background(Palette.Accent),
                contentAlignment = Alignment.Center,
            ) {
                Text(count.toString(), color = Color.White, fontFamily = GeistMono, style = MaterialTheme.typography.labelSmall)
            }
        }
    }
}
