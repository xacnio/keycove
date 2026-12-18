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
import androidx.compose.runtime.getValue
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.home.AddItemSheet
import dev.xacnio.keycove.ui.home.Category
import dev.xacnio.keycove.ui.home.CategorySheet
import dev.xacnio.keycove.ui.home.CodeCard
import dev.xacnio.keycove.ui.home.HomeRow
import dev.xacnio.keycove.ui.home.siteRows
import dev.xacnio.keycove.ui.home.ListHeading
import dev.xacnio.keycove.ui.home.LockedNote
import dev.xacnio.keycove.ui.home.categoryColor
import dev.xacnio.keycove.ui.home.categoryIcon
import dev.xacnio.keycove.ui.home.categoryLabel
import uniffi.keycove_mobile.Item

/**
 * One category's items, opened from a box on home: its name on top (a tap there brings up the
 * category grid to move to another), a search within it, the sort, the card filters and banks
 * for cards, the Authenticator's live codes as a grid of cards (or the list, as chosen), and
 * "New item" with this kind first.
 */
@Composable
fun CategoryListScreen(
    start: String,
    onOpen: (Item) -> Unit,
    onAdd: (kind: String) -> Unit,
    onBack: () -> Unit,
    onNavigate: (String) -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    val all by Session.itemList.collectAsState()
    var category by rememberSaveable { mutableStateOf(start) }
    var query by rememberSaveable { mutableStateOf("") }
    var sort by rememberSaveable { mutableStateOf(Category.sort) }
    var cardFilter by rememberSaveable { mutableStateOf(CardFilter.All) }
    var picking by rememberSaveable { mutableStateOf(false) }
    var adding by rememberSaveable { mutableStateOf(false) }
    val (section, trashCount) = rememberPlaces(all)
    val actions = rememberRowActions(onOpen, snackbar)
    val isCards = category == Category.kind("card")
    val codes = category == Category.CODES
    // The Authenticator as cards (the default) or as the list; remembered.
    var codesGrid by remember { mutableStateOf(Session.prefs().getBoolean(CODES_GRID, true)) }
    val grid = codes && codesGrid
    val shown = remember(all, query, category, sort, cardFilter) {
        sorted(all.filter { Category.accepts(category, it) && it.fits(query) && (!isCards || cardFilter.keeps(it)) }, sort)
    }
    val listState = rememberLazyListState()
    val haze = remember { HazeState() }
    ScrollToTopOn("$category|$sort|$cardFilter", listState)
    val gridState = rememberLazyGridState()
    var gridKey by rememberSaveable { mutableStateOf("$category|$sort") }
    LaunchedEffect("$category|$sort") {
        if (gridKey != "$category|$sort") gridState.scrollToItem(0)
        gridKey = "$category|$sort"
    }
    val label = categoryLabel(category)
    // The floating bar's Search puts the cursor in the search field.
    val searchFocus = remember { FocusRequester() }
    var searchFocused by remember { mutableStateOf(false) }
    val keyboard = LocalSoftwareKeyboardController.current

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                // The title is the way to another category.
                Box(Modifier.weight(1f)) {
                    Row(
                        Modifier
                            .clip(RoundedCornerShape(14.dp))
                            .clickable { picking = true }
                            .padding(start = 6.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(categoryIcon(category), null, tint = Palette.Dim, modifier = Modifier.size(22.dp))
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
            }
            SearchBar(
                query,
                { query = it },
                Modifier
                    .padding(start = 16.dp, end = 16.dp, bottom = 6.dp)
                    .focusRequester(searchFocus)
                    .onFocusChanged { searchFocused = it.isFocused },
                hint = stringResource(R.string.home_search_in, label),
            )
            ListHeader(stringResource(R.string.home_items), shown.size, sort) {
                sort = it
                Category.sort = it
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
                Box(Modifier.fillMaxSize().hazeSource(haze)) {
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
                        Modifier.fillMaxSize(),
                        state = listState,
                        contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = listBottomRoom()),
                    ) {
                        if (isCards) {
                            // Grouped by bank, as on desktop; cards of an unknown bank come last.
                            val groups = shown.groupBy { it.card?.issuer.orEmpty() }.toList()
                                .sortedWith(compareBy({ it.first.isEmpty() }, { it.first.lowercase() }))
                            groups.forEach { (bank, members) ->
                                item(key = "bank:$bank") {
                                    ListHeading(bank.ifEmpty { stringResource(R.string.home_other_bank) }, members.size)
                                }
                                items(members, key = { it.id }) { item -> HomeRow(item, actions, codes) }
                            }
                        } else {
                            siteRows(shown, openAll = query.isNotBlank(), actions, codes) { site -> onNavigate("site:$site") }
                        }
                        if (category == Category.ALL && query.isEmpty() && section.state == "locked" && section.lockedCount > 0) {
                            item(key = "locked") { LockedNote(section.lockedCount) { onNavigate("section") } }
                        }
                        if (shown.isEmpty()) {
                            item(key = "empty") { EmptyList(all.isEmpty(), query.isNotEmpty()) }
                        }
                    }
                }
                val letters = if (sort == Category.SORT_NAME && !isCards) letterOf(shown) else null
                if (grid) {
                    FastScroller(gridState, bottomPadding = listBottomRoom(), label = letters)
                } else {
                    FastScroller(listState, bottomPadding = listBottomRoom(), label = letters)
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
                    onAdd = { adding = true },
                    onNavigate = onNavigate,
                )
            }
        }
        if (picking) {
            CategorySheet(
                all, category, section, trashCount,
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
                    onAdd(kind)
                },
                onClosed = { adding = false },
            )
        }
    }
}

/** The preference that keeps the Authenticator category as cards (true) or as the list. */
private const val CODES_GRID = "codes_grid"
