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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.home.AddItemSheet
import dev.xacnio.keycove.ui.home.Category
import dev.xacnio.keycove.ui.home.CategorySheet
import dev.xacnio.keycove.ui.home.HomeRow
import dev.xacnio.keycove.ui.home.ListHeading
import dev.xacnio.keycove.ui.home.LockedNote
import dev.xacnio.keycove.ui.home.categoryColor
import dev.xacnio.keycove.ui.home.categoryIcon
import dev.xacnio.keycove.ui.home.categoryLabel
import uniffi.keycove_mobile.Item

/**
 * One category's items, opened from a box on home: its name on top (a tap there brings up the
 * category grid to move to another), a search within it, the sort, the card filters and banks
 * for cards, live codes for the Authenticator, and "New item" with this kind first.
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
    val shown = remember(all, query, category, sort, cardFilter) {
        sorted(all.filter { Category.accepts(category, it) && it.fits(query) && (!isCards || cardFilter.keeps(it)) }, sort)
    }
    val listState = rememberLazyListState()
    ScrollToTopOn("$category|$sort|$cardFilter", listState)
    val label = categoryLabel(category)

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                // The title is the way to another category.
                Row(
                    Modifier
                        .weight(1f, fill = false)
                        .clip(RoundedCornerShape(14.dp))
                        .clickable { picking = true }
                        .padding(start = 6.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    val color = categoryColor(category)
                    Box(
                        Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(color.copy(alpha = 0.16f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(categoryIcon(category), null, tint = color, modifier = Modifier.size(18.dp))
                    }
                    Text(label, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    Icon(Icons.Outlined.ExpandMore, stringResource(R.string.home_switch_category), tint = Palette.Dim)
                }
            }
            SearchBar(
                query,
                { query = it },
                Modifier.padding(start = 16.dp, end = 16.dp, bottom = 6.dp),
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
                LazyColumn(
                    Modifier.fillMaxSize(),
                    state = listState,
                    contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 104.dp),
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
                        items(shown, key = { it.id }) { item -> HomeRow(item, actions, codes) }
                    }
                    if (category == Category.ALL && query.isEmpty() && section.state == "locked" && section.lockedCount > 0) {
                        item(key = "locked") { LockedNote(section.lockedCount) { onNavigate("section") } }
                    }
                    if (shown.isEmpty()) {
                        item(key = "empty") { EmptyList(all.isEmpty(), query.isNotEmpty()) }
                    }
                }
                ListOverlay(snackbar) { adding = true }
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
