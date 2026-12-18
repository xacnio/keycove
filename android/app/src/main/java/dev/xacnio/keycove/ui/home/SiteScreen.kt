package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridItemInfo
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Sort
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.TextFields
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.AccentBrush
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.FastScroller
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.navigationBarRoom
import dev.xacnio.keycove.ui.hostOf
import dev.xacnio.keycove.ui.rememberToast
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.setFavorite
import uniffi.keycove_mobile.setSiteOrder

private enum class SiteSort { Name, Username, Recent, Favorites }

/**
 * One site's logins as a grid of cards, as the desktop shows a site: each card copies its username
 * and password in a tap, shows its live one-time code, and stars on its own. The order (sorted from
 * the menu, or a card held and dragged onto another) is the site's everywhere: here, the autofill
 * bubble, the desktop and the browser extension. (iOS's `SiteScreen`.)
 */
@Composable
fun SiteScreen(site: String, onOpen: (Item) -> Unit, onAdd: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val all by Session.itemList.collectAsState()
    val saved = remember(all, site) { rankedLogins(all.filter { it.site == site && !it.trashed }) }
    // The drag handler lives across recompositions: it reads the order through this.
    val latest by rememberUpdatedState(saved)
    // The order while a card is dragged; null: the saved one.
    var dragOrder by remember { mutableStateOf<List<Item>?>(null) }
    var dragging by remember { mutableStateOf<String?>(null) }
    var sorting by remember { mutableStateOf(false) }
    val logins = dragOrder ?: saved
    val name = siteName(site, saved)
    val grid = rememberLazyGridState()

    // The last login moved to the trash: nothing left to show.
    LaunchedEffect(saved.isEmpty()) { if (saved.isEmpty() && all.isNotEmpty()) onBack() }

    fun save(order: List<Item>) {
        try {
            setSiteOrder(order.map { it.id })
            Session.reload(quiet = true)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }

    fun sort(by: SiteSort) {
        sorting = false
        val recent = { item: Item -> if (item.usedAt != 0L) item.usedAt else item.updatedAt }
        save(
            when (by) {
                SiteSort.Name -> saved.sortedWith(compareBy({ it.title.lowercase() }, { it.subtitle.lowercase() }))
                SiteSort.Username -> saved.sortedBy { it.subtitle.lowercase() }
                SiteSort.Recent -> saved.sortedByDescending(recent)
                // Stable: the favorites first, each part as it was.
                SiteSort.Favorites -> saved.filter { it.favorite } + saved.filterNot { it.favorite }
            },
        )
    }

    fun favorite(item: Item) {
        try {
            setFavorite(item.id, !item.favorite)
            Session.reload()
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }

    fun itemAt(position: Offset): LazyGridItemInfo? = grid.layoutInfo.visibleItemsInfo.firstOrNull { info ->
        info.key is String && (info.key as String).startsWith("login:") &&
            position.x >= info.offset.x && position.x <= info.offset.x + info.size.width &&
            position.y >= info.offset.y && position.y <= info.offset.y + info.size.height
    }

    // While a card is dragged near the top or bottom edge, the list scrolls that way on its own, so a
    // card can be carried to the very top of a long list without a second finger. Pixels per frame.
    var autoScroll by remember { mutableStateOf(0f) }
    // The finger, and where in the card it was grabbed, in the grid's own coordinates. The dragged card
    // is drawn in a layer over the grid at the finger (its slot keeps an empty gap), so a scroll under
    // it never clips it or leaves it behind.
    var finger by remember { mutableStateOf(Offset.Zero) }
    var grab by remember { mutableStateOf(Offset.Zero) }
    var floatSize by remember { mutableStateOf(IntSize.Zero) }

    // The dragged card's centre, as the finger carries it (independent of where its slot scrolled to).
    fun anchor(): Offset = finger - grab

    // Put the dragged card into the slot the finger is over. Works by the item's place in the list, not
    // its slot on screen: after an auto-scroll its own (invisible) gap may be off-screen, and it must
    // still be re-placeable onto whatever row the finger is now over.
    fun reorder() {
        val id = dragging ?: return
        val target = itemAt(anchor()) ?: return
        val targetId = (target.key as String).removePrefix("login:")
        if (targetId == id) return
        val order = (dragOrder ?: latest).toMutableList()
        val from = order.indexOfFirst { it.id == id }
        val to = order.indexOfFirst { it.id == targetId }
        if (from >= 0 && to >= 0) {
            order.add(to, order.removeAt(from))
            dragOrder = order
        }
    }

    LaunchedEffect(dragging) {
        if (dragging == null) return@LaunchedEffect
        // One scroll session for the whole drag, so the list glides instead of starting a fresh scroll
        // every frame. It only scrolls — the card drops into a slot when the finger moves onto one in
        // the middle (onDrag), never while scrolling, so its gap doesn't keep jumping around.
        grid.scroll {
            while (dragging != null) {
                if (autoScroll != 0f) {
                    // Hit the end and nothing moved: stop, so reordering turns back on for the next move.
                    if (scrollBy(autoScroll) == 0f) autoScroll = 0f
                }
                withFrameNanos { }
            }
        }
    }

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                Text(name, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(start = 6.dp))
                Box {
                    Row(
                        Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .clickable { sorting = true }
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(Icons.AutoMirrored.Outlined.Sort, null, tint = Palette.Dim, modifier = Modifier.size(18.dp))
                        Text(stringResource(R.string.site_sort), color = Palette.Dim, style = MaterialTheme.typography.labelLarge)
                    }
                    DropdownMenu(expanded = sorting, onDismissRequest = { sorting = false }) {
                        SortRow(Icons.Outlined.TextFields, stringResource(R.string.site_sort_name)) { sort(SiteSort.Name) }
                        SortRow(Icons.Outlined.Person, stringResource(R.string.site_sort_username)) { sort(SiteSort.Username) }
                        SortRow(Icons.Outlined.Schedule, stringResource(R.string.site_sort_recent)) { sort(SiteSort.Recent) }
                        SortRow(Icons.Outlined.Star, stringResource(R.string.site_sort_favorites)) { sort(SiteSort.Favorites) }
                    }
                }
                // At the top, within reach: a long list of accounts would bury it at the bottom.
                Box(
                    Modifier
                        .padding(start = 2.dp, end = 6.dp)
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(AccentBrush)
                        .clickable(onClick = onAdd),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Outlined.Add, stringResource(R.string.site_add_account), tint = Palette.AccentText, modifier = Modifier.size(20.dp))
                }
            }
            Box(Modifier.weight(1f)) {
            // One card per row on a phone: side by side the username and buttons are too cramped to
            // read. A tablet, with room to spare, keeps two or more.
            val wide = LocalConfiguration.current.screenWidthDp >= 600
            LazyVerticalGrid(
                columns = if (wide) GridCells.Adaptive(220.dp) else GridCells.Fixed(1),
                state = grid,
                modifier = Modifier
                    .fillMaxSize()
                    // Hold a card, then drag it over another to take that one's place.
                    .pointerInput(Unit) {
                        detectDragGesturesAfterLongPress(
                            onDragStart = { at ->
                                itemAt(at)?.let { info ->
                                    dragging = (info.key as String).removePrefix("login:")
                                    dragOrder = latest
                                    finger = at
                                    // Where in the card it was grabbed, so the floating copy sits where the card was.
                                    grab = Offset(at.x - (info.offset.x + info.size.width / 2f), at.y - (info.offset.y + info.size.height / 2f))
                                }
                            },
                            onDrag = { change, _ ->
                                if (dragging == null) return@detectDragGesturesAfterLongPress
                                change.consume()
                                finger = change.position
                                // Near an edge, let the loop scroll — but only while the list can still
                                // move that way. At the very top (or bottom) there's nothing to scroll,
                                // so reordering stays on there and you can drop onto the first rows.
                                val edge = 110.dp.toPx()
                                val viewport = grid.layoutInfo.viewportSize.height.toFloat()
                                val y = anchor().y
                                autoScroll = when {
                                    y < edge && grid.canScrollBackward -> -((edge - y) / edge) * 18f
                                    viewport > 0f && y > viewport - edge && grid.canScrollForward -> ((y - (viewport - edge)) / edge) * 18f
                                    else -> 0f
                                }
                                // Only reorder when not scrolling: reshuffling mid-scroll is what made the
                                // gap jump and the scroll feel wrong.
                                if (autoScroll == 0f) reorder()
                            },
                            onDragEnd = {
                                dragOrder?.let(::save)
                                dragOrder = null
                                dragging = null
                                autoScroll = 0f
                            },
                            onDragCancel = {
                                dragOrder = null
                                dragging = null
                                autoScroll = 0f
                            },
                        )
                    },
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 32.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item(key = "header", span = { GridItemSpan(maxLineSpan) }) { SiteHeader(site, name, saved) }
                items(logins, key = { "login:" + it.id }) { item ->
                    val held = dragging == item.id
                    SiteCard(
                        item,
                        site,
                        onOpen = { onOpen(item) },
                        onFavorite = { favorite(item) },
                        toast = toast,
                        // The held card leaves an empty gap where it will drop; the moving copy is the overlay below.
                        modifier = if (held) Modifier.graphicsLayer { alpha = 0f } else Modifier.animateItem(),
                    )
                }
                item(key = "hint", span = { GridItemSpan(maxLineSpan) }) {
                    Text(stringResource(R.string.site_drag_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 4.dp))
                }
            }
            FastScroller(grid, bottomPadding = navigationBarRoom())
            // The dragged card, drawn over the grid at the finger: never clipped by the list, never lost
            // when the list scrolls under it.
            val dragItem = dragging?.let { id -> logins.firstOrNull { it.id == id } }
            if (dragItem != null) {
                SiteCard(
                    dragItem,
                    site,
                    onOpen = {},
                    onFavorite = {},
                    toast = toast,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp)
                        .onSizeChanged { floatSize = it }
                        .graphicsLayer {
                            val viewport = grid.layoutInfo.viewportSize.height.toFloat()
                            val top = anchor().y - floatSize.height / 2f
                            translationY = if (viewport > 0f) top.coerceIn(0f, (viewport - floatSize.height).coerceAtLeast(0f)) else top
                            scaleX = 1.04f
                            scaleY = 1.04f
                            shadowElevation = 16f
                        },
                )
            }
            }
        }
    }
}

@Composable
private fun SortRow(icon: ImageVector, label: String, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label, color = Palette.Text, style = MaterialTheme.typography.bodyLarge) },
        leadingIcon = { Icon(icon, null, tint = Palette.Dim) },
        onClick = onClick,
    )
}

@Composable
private fun SiteHeader(site: String, name: String, logins: List<Item>) {
    val count = pluralStringResource(R.plurals.home_site_accounts, logins.size, logins.size)
    Row(Modifier.padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        logins.firstOrNull()?.let { ItemBadge(it, 44.dp) }
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(if (name == site) count else "$site · $count", color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** One login of a site: who it is, a star, the username and password a tap away, and the live code when it has one. */
@Composable
private fun SiteCard(
    item: Item,
    site: String,
    onOpen: () -> Unit,
    onFavorite: () -> Unit,
    toast: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val shape = RoundedCornerShape(16.dp)
    val host = item.urls.firstOrNull()?.let(::hostOf).orEmpty().lowercase().takeIf { it.isNotEmpty() && it != site }
    val nothing = stringResource(R.string.home_nothing_to_copy)
    val usernameLabel = stringResource(R.string.site_copy_username)
    val passwordLabel = stringResource(R.string.site_copy_password)
    // Full width: the title, the username and the sub-host each get their own line so none is clipped,
    // and the copy buttons sit under them. No reserved rows or a fixed height — as tall as its content.
    Column(
        modifier
            .fillMaxWidth()
            .glass(shape)
            .clickable(onClick = onOpen)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            ItemBadge(item, 40.dp)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(item.title.ifBlank { stringResource(R.string.untitled) }, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(item.subtitle.ifBlank { "—" }, color = Palette.Dim, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (host != null) Text(host, color = Palette.Mute, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Icon(
                if (item.favorite) Icons.Outlined.Star else Icons.Outlined.StarOutline,
                stringResource(if (item.favorite) R.string.home_unfavorite else R.string.home_add_favorite),
                tint = if (item.favorite) FavoriteColor else Palette.Mute,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable(onClick = onFavorite).padding(6.dp).size(20.dp),
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CopyPill(Icons.Filled.Person, usernameLabel, Modifier.weight(1f)) {
                copyCredential(context, item, usernameLabel, nothing, toast) { it.username to false }
            }
            CopyPill(Icons.Filled.Key, passwordLabel, Modifier.weight(1f)) {
                copyCredential(context, item, passwordLabel, nothing, toast) { it.password to true }
            }
        }
        if (item.hasTotp) {
            Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Palette.Line.copy(alpha = 0.5f)).padding(horizontal = 10.dp, vertical = 2.dp)) {
                LiveCode(item.id)
            }
        }
    }
}

/** A copy button with only its glyph, big enough to hit without looking; [label] is what TalkBack and the clipboard say. */
@Composable
private fun CopyPill(icon: ImageVector, label: String, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier
            .height(44.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(Palette.Accent.copy(alpha = 0.14f))
            .clickable(onClickLabel = label, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, label, tint = Palette.AccentText, modifier = Modifier.size(20.dp))
    }
}

