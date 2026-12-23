// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.automirrored.outlined.ViewList
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.input.nestedscroll.nestedScroll
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.home.AddItemSheet
import dev.xacnio.keycove.ui.home.Category
import dev.xacnio.keycove.ui.home.Kinds
import dev.xacnio.keycove.ui.home.CategorySheet
import dev.xacnio.keycove.ui.home.CodeCard
import dev.xacnio.keycove.ui.home.HomeRow
import dev.xacnio.keycove.ui.home.siteRows
import dev.xacnio.keycove.ui.home.rememberSiteGroups
import dev.xacnio.keycove.ui.home.TagItemsPicker
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.ui.home.ListHeading
import dev.xacnio.keycove.ui.home.LockedNote
import dev.xacnio.keycove.ui.home.rememberCounts
import dev.xacnio.keycove.ui.home.rememberListed
import uniffi.keycove_mobile.ListFilter
import uniffi.keycove_mobile.groupCards
import uniffi.keycove_mobile.normalizeCategory
import dev.xacnio.keycove.ui.home.SelectionTopBarSwap
import dev.xacnio.keycove.ui.home.rememberSelection
import dev.xacnio.keycove.ui.home.categoryColor
import dev.xacnio.keycove.ui.home.categoryIcon
import dev.xacnio.keycove.ui.home.categoryTint
import dev.xacnio.keycove.ui.home.categoryLabel
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.listOrder
import uniffi.keycove_mobile.listOrderable
import uniffi.keycove_mobile.setListOrder
import dev.xacnio.keycove.ui.home.ReorderOverlay
import dev.xacnio.keycove.ui.home.rememberListReorder
import dev.xacnio.keycove.ui.home.reorderRows
import dev.xacnio.keycove.ui.home.reorderable

/** One category's items. Favorites and tag lists can keep a custom drag order. */
@Composable
fun CategoryListScreen(
    start: String,
    onOpen: (Item) -> Unit,
    onAdd: (kind: String, tag: String?, favorite: Boolean) -> Unit,
    onBack: () -> Unit,
    onNavigate: (String) -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    val all by Session.itemList.collectAsState()
    // `favorites` → `fav`, a bare kind → `kind:<kind>`.
    var category by rememberSaveable { mutableStateOf(normalizeCategory(start)) }
    var query by rememberSaveable { mutableStateOf("") }
    // Favorites and tags keep their own (see `sort` below).
    var globalSort by rememberSaveable { mutableStateOf(Category.sort) }
    // Bumped on a sort pick to scroll to top (not when a drag switches to custom order).
    var sortPicks by rememberSaveable { mutableIntStateOf(0) }
    var cardFilter by rememberSaveable { mutableStateOf(CardFilter.All) }
    var picking by rememberSaveable { mutableStateOf(false) }
    var adding by rememberSaveable { mutableStateOf(false) }
    var choosing by rememberSaveable { mutableStateOf(false) }
    val (section, trashCount) = rememberPlaces(all)
    val selection = rememberSelection()
    val actions = rememberRowActions(onOpen, snackbar, selection)
    val isCards = category == Category.kind("card")
    val codes = category == Category.CODES
    val tag = Category.tagOf(category)
    val revision by Session.revision.collectAsState()
    val orderable = remember(category) { runCatching { listOrderable(category) }.getOrDefault(false) }
    val listKey = Category.listKey(category)
    // Opens in its own order unless another sort was chosen this session.
    val hasOrder = remember(category, revision) { orderable && runCatching { listOrder(category) != null }.getOrDefault(false) }
    val sort = when {
        !orderable -> globalSort
        else -> Category.listSorts[listKey] ?: if (hasOrder) Category.SORT_CUSTOM else globalSort
    }
    val siteGroups = rememberSiteGroups(category, query)
    // Selecting many works on the list only.
    var codesGrid by remember { mutableStateOf(Session.prefs().getBoolean(CODES_GRID, true)) }
    val grid = codes && codesGrid && !selection.active
    val shown = rememberListed(ListFilter(category, query, sort, cardFilter.key, null))
    // Library rule: trimmed, case-insensitive, A–Z, no bank last.
    val cardGroups = remember(shown, isCards) { if (isCards) runCatching { groupCards(shown) }.getOrDefault(emptyList()) else emptyList() }
    // A renamed or emptied tag leaves nothing to show: back to All.
    val counts = rememberCounts()
    LaunchedEffect(counts, category) {
        val tag = Category.tagOf(category) ?: return@LaunchedEffect
        if (counts != null && counts.tags.none { it.path.equals(tag, ignoreCase = true) }) category = Category.ALL
    }
    val listState = rememberLazyListState()
    val haze = remember { HazeState() }
    ScrollToTopOn("$category|$sortPicks|$cardFilter", listState)
    val gridState = rememberLazyGridState()
    var gridKey by rememberSaveable { mutableStateOf("$category|$sort") }
    LaunchedEffect("$category|$sort") {
        if (gridKey != "$category|$sort") gridState.scrollToItem(0)
        gridKey = "$category|$sort"
    }
    val barScroll = rememberBarScroll()
    ShowBarAtTop(if (grid) gridState else listState, barScroll)
    val canReorder = orderable && query.isEmpty() && cardFilter == CardFilter.All && !grid && !isCards
    val reorder = rememberListReorder(listState, shown, if (selection.active) selection.ids else emptySet()) { order ->
        if (!orderable) return@rememberListReorder false
        try {
            setListOrder(category, order)
            // Dragging in another sort switches to custom order, starting from what's on screen.
            Category.listSorts[listKey] = Category.SORT_CUSTOM
            Session.reload()
            true
        } catch (failed: KeycoveException) {
            actions.toast(failed.message.orEmpty())
            false
        }
    }
    val listed = if (canReorder) reorder.arrange(shown) else shown
    if (canReorder) reorder.rows = reorderRows(listed, Look.groupSites, siteGroups, searching = false)
    // A reorder (e.g. from sync) keeps the first item in view; stay at the top if already there.
    val atTop by remember(listState) {
        derivedStateOf { listState.firstVisibleItemIndex == 0 && listState.firstVisibleItemScrollOffset == 0 }
    }
    val firstShown = listed.firstOrNull()?.id
    // Plain holder, not state: written during composition.
    val lastFirst = remember { arrayOf(firstShown) }
    if (firstShown != lastFirst[0]) {
        if (atTop && reorder.held == null) listState.requestScrollToItem(0)
        lastFirst[0] = firstShown
    }
    val label = categoryLabel(category)
    val searchFocus = remember { FocusRequester() }
    var searchFocused by remember { mutableStateOf(false) }
    val keyboard = LocalSoftwareKeyboardController.current

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            SelectionTopBarSwap(selection, shown) { Row(Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                Box(Modifier.weight(1f)) {
                    Row(
                        Modifier
                            .clip(RoundedCornerShape(14.dp))
                            .clickable { picking = true }
                            .padding(start = 6.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(categoryIcon(category, counts), null, tint = categoryTint(category, counts) ?: Palette.Dim, modifier = Modifier.size(22.dp))
                        Text(label, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                        Icon(Icons.Outlined.ExpandMore, stringResource(R.string.home_switch_category), tint = Palette.Dim)
                    }
                }
                if (codes) {
                    IconButton(onClick = {
                        codesGrid = !codesGrid
                        Session.prefs().edit().putBoolean(CODES_GRID, codesGrid).apply()
                    }) {
                        Icon(
                            if (codesGrid) Icons.AutoMirrored.Outlined.ViewList else Icons.Outlined.GridView,
                            stringResource(if (codesGrid) R.string.codes_view_list else R.string.codes_view_grid),
                            tint = Palette.Dim,
                        )
                    }
                }
            } }
            SearchBar(
                query,
                { query = it },
                Modifier
                    .padding(start = 16.dp, end = 16.dp, bottom = 6.dp)
                    .focusRequester(searchFocus)
                    .onFocusChanged { searchFocused = it.isFocused },
                hint = stringResource(R.string.home_search_in, label),
            )
            ListHeader(stringResource(R.string.home_items), shown.size, sort, custom = orderable) {
                if (orderable) Category.listSorts[listKey] = it
                // Custom order is per list; others keep theirs.
                if (it != Category.SORT_CUSTOM) {
                    globalSort = it
                    Category.sort = it
                }
                sortPicks++
            }
            if (isCards) {
                Row(
                    Modifier.horizontalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    CardFilter.entries.forEach { filter ->
                        SmallChoice(stringResource(filter.label), filter == cardFilter) { cardFilter = filter }
                    }
                }
            }
            Box(Modifier.weight(1f)) {
                Box(Modifier.fillMaxSize().hazeSource(haze).nestedScroll(barScroll)) {
                    if (grid) {
                        LazyVerticalGrid(
                            GridCells.Adaptive(158.dp),
                            Modifier.fillMaxSize(),
                            state = gridState,
                            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = listBottomRoom()),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            items(shown.size, key = { shown[it].id }) { index -> CodeCard(shown[index], actions) }
                            if (shown.isEmpty()) {
                                item(key = "empty", span = { GridItemSpan(maxLineSpan) }) { EmptyList(all.isEmpty(), query.isNotEmpty()) }
                            }
                        }
                    } else LazyColumn(
                        Modifier.fillMaxSize().reorderable(reorder.takeIf { canReorder }),
                        state = listState,
                        contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = listBottomRoom()),
                    ) {
                        if (isCards) {
                            cardGroups.forEach { group ->
                                item(key = "bank:${group.name.lowercase()}") {
                                    ListHeading(group.name.ifEmpty { stringResource(R.string.home_other_bank) }, group.items.size)
                                }
                                items(group.items, key = { it.id }) { item -> HomeRow(item, actions, codes) }
                            }
                        } else {
                            siteRows(listed, Look.groupSites, siteGroups, searching = query.isNotBlank(), actions, codes, reorder.takeIf { canReorder }) { site -> onNavigate("site:$site") }
                        }
                        if (category == Category.ALL && query.isEmpty() && section.state == "locked" && section.lockedCount > 0) {
                            item(key = "locked") { LockedNote(section.lockedCount) { onNavigate("section") } }
                        }
                        if (shown.isEmpty()) {
                            item(key = "empty") {
                                if (tag != null && query.isEmpty()) {
                                    TagEmpty(categoryIcon(category, counts), categoryTint(category, counts), onAdd = { adding = true }, onExisting = { choosing = true })
                                } else {
                                    EmptyList(all.isEmpty(), query.isNotEmpty())
                                }
                            }
                        }
                    }
                    if (canReorder && !grid) ReorderOverlay(reorder, actions, codes)
                }
                val letters = if (sort == Category.SORT_NAME && !isCards) letterOf(shown) else null
                if (grid) {
                    FastScroller(gridState, bottomPadding = listBottomRoom(), bar = barScroll, label = letters)
                } else {
                    FastScroller(listState, bottomPadding = listBottomRoom(), bar = barScroll, label = letters)
                }
                ListOverlay(
                    snackbar,
                    haze,
                    selected = if (query.isNotBlank() || searchFocused) NavTab.Search else NavTab.Vault,
                    onVault = onBack,
                    onSearch = {
                        runCatching { searchFocus.requestFocus() }
                        keyboard?.show()
                    },
                    onAdd = {
                        // Files open the picker.
                        val kind = Category.kindOf(category)?.takeIf { it == "document" || Kinds.of(it)?.addable == true }
                        if (kind != null) onAdd(kind, null, false) else adding = true
                    },
                    onNavigate = onNavigate,
                    scroll = barScroll,
                    showBar = !selection.active,
                )
            }
        }
        if (picking) {
            CategorySheet(
                category, section, trashCount,
                onPick = { next ->
                    if (next != category) {
                        category = next
                        cardFilter = CardFilter.All
                        query = ""
                    }
                },
                onNavigate = { route ->
                    picking = false
                    onNavigate(route)
                },
                onClosed = { picking = false },
            )
        }
        if (adding) {
            val first = Category.kindOf(category) ?: if (codes) "authenticator" else null
            AddItemSheet(
                first,
                onPick = { kind ->
                    adding = false
                    onAdd(kind, tag, category == Category.FAVORITES)
                },
                onClosed = { adding = false },
                onExisting = tag?.let { { choosing = true } },
            )
        }
        if (choosing && tag != null) {
            TagItemsPicker(tag, onClosed = { choosing = false })
        }
    }
}

@Composable
private fun TagEmpty(icon: ImageVector, tint: Color?, onAdd: () -> Unit, onExisting: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(top = 72.dp, start = 24.dp, end = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)).background(Palette.Accent.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, tint = tint ?: Palette.AccentText)
        }
        Spacer(Modifier.height(14.dp))
        Text(stringResource(R.string.tag_empty), style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        Spacer(Modifier.height(18.dp))
        PrimaryButton(stringResource(R.string.tag_empty_add), onAdd)
        Spacer(Modifier.height(6.dp))
        QuietButton(stringResource(R.string.tag_add_choose_existing), onExisting)
    }
}

private const val CODES_GRID = "codes_grid"
