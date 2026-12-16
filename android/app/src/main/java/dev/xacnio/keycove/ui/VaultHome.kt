package dev.xacnio.keycove.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Sort
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.home.AddItemSheet
import dev.xacnio.keycove.ui.home.CardChip
import dev.xacnio.keycove.ui.home.Category
import dev.xacnio.keycove.ui.home.CategoryChip
import dev.xacnio.keycove.ui.home.CategorySheet
import dev.xacnio.keycove.ui.home.ExpiryTag
import dev.xacnio.keycove.ui.home.FavoriteColor
import dev.xacnio.keycove.ui.home.GeneratorColor
import dev.xacnio.keycove.ui.home.HomeRow
import dev.xacnio.keycove.ui.home.ItemBadge
import dev.xacnio.keycove.ui.home.Kinds
import dev.xacnio.keycove.ui.home.ListHeading
import dev.xacnio.keycove.ui.home.LockedNote
import dev.xacnio.keycove.ui.home.RowActions
import dev.xacnio.keycove.ui.home.SectionInfo
import dev.xacnio.keycove.ui.home.cardWidth
import dev.xacnio.keycove.ui.home.categoryColor
import dev.xacnio.keycove.ui.home.categoryIcon
import dev.xacnio.keycove.ui.home.categoryLabel
import dev.xacnio.keycove.ui.home.glyphIcon
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.lockSection
import uniffi.keycove_mobile.lockedCount
import uniffi.keycove_mobile.restoreItem
import uniffi.keycove_mobile.sectionState
import uniffi.keycove_mobile.setFavorite
import uniffi.keycove_mobile.trashItem
import uniffi.keycove_mobile.trashedItems

/** Whether the item fits a search: title, subtitle, sites, apps and tags. */
fun Item.fits(query: String): Boolean {
    val words = query.trim().lowercase().split(' ').filter { it.isNotEmpty() }
    if (words.isEmpty()) return true
    val haystack = buildString {
        append(title.lowercase()).append(' ').append(subtitle.lowercase())
        urls.forEach { append(' ').append(it.lowercase()) }
        packages.forEach { append(' ').append(it.lowercase()) }
        tags.forEach { append(' ').append(it.lowercase()) }
    }
    return words.all { it in haystack }
}

/** Which cards the card list shows, as on desktop. */
private enum class CardFilter(val label: Int) {
    All(R.string.home_card_all),
    Credit(R.string.home_card_credit),
    Debit(R.string.home_card_debit),
    Virtual(R.string.home_card_virtual),
    ;

    fun keeps(item: Item): Boolean {
        val card = item.card ?: return this == All
        return when (this) {
            All -> true
            Credit -> card.kind == "credit" || card.kind == "charge"
            Debit -> card.kind == "debit" || card.kind == "prepaid"
            Virtual -> card.virtualCard == true
        }
    }
}

private fun sorted(items: List<Item>, sort: String): List<Item> = when (sort) {
    Category.SORT_NAME -> items.sortedBy { it.title.lowercase() }
    Category.SORT_CHANGED -> items.sortedByDescending { it.updatedAt }
    else -> items.sortedByDescending { if (it.usedAt > 0) it.usedAt else it.updatedAt }
}

/**
 * The open vault: search, the categories as a chip row (all of them, with tags, tools and the
 * trash, in a sheet behind the first chip), the list, and "New" for every kind.
 * [onNavigate] opens another screen by its route: `trash`, `settings`, `audit`, `section`, `generator`.
 */
@Composable
fun VaultHome(
    autofillOn: Boolean,
    onOpen: (Item) -> Unit,
    onAdd: (kind: String) -> Unit,
    onSettings: () -> Unit,
    onNavigate: (String) -> Unit = {},
) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val all by Session.itemList.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    var chosen by rememberSaveable { mutableStateOf(Category.saved) }
    var sort by rememberSaveable { mutableStateOf(Category.sort) }
    var cardFilter by rememberSaveable { mutableStateOf(CardFilter.All) }
    var picking by rememberSaveable { mutableStateOf(false) }
    var adding by rememberSaveable { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose { }
    }
    val section = remember(all, resumed) {
        try {
            SectionInfo(sectionState(), lockedCount().toInt())
        } catch (_: KeycoveException) {
            SectionInfo("off", 0)
        }
    }
    val trashCount = remember(all, resumed) {
        try {
            trashedItems().size
        } catch (_: KeycoveException) {
            0
        }
    }
    // A kind or tag that lost its last item shows All, but stays chosen for when it comes back.
    val category = if (Category.valid(chosen, all)) chosen else Category.ALL
    fun choose(next: String) {
        chosen = next
        Category.saved = next
        cardFilter = CardFilter.All
    }
    val isCards = category == Category.kind("card")
    val shown = remember(all, query, category, sort, cardFilter) {
        sorted(all.filter { Category.accepts(category, it) && it.fits(query) && (!isCards || cardFilter.keeps(it)) }, sort)
    }
    val (everyday, technical) = remember(all) { Category.groups(all) }
    val tags = remember(all) { Category.tags(all) }
    val listState = rememberLazyListState()
    // Back to the top when the list changes what it shows, not when coming back to home.
    val listKey = "$category|$sort|$cardFilter"
    var shownKey by rememberSaveable { mutableStateOf(listKey) }
    LaunchedEffect(listKey) {
        if (shownKey != listKey) listState.scrollToItem(0)
        shownKey = listKey
    }

    val movedText = stringResource(R.string.home_moved_to_trash)
    val undoText = stringResource(R.string.home_undo)
    val actions = RowActions(
        open = onOpen,
        favorite = { item ->
            try {
                setFavorite(item.id, !item.favorite)
                Session.reload()
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            }
        },
        trash = { item ->
            try {
                trashItem(item.id)
                Session.reload()
                scope.launch {
                    snackbar.currentSnackbarData?.dismiss()
                    val result = snackbar.showSnackbar(movedText, actionLabel = undoText, duration = SnackbarDuration.Short)
                    if (result == SnackbarResult.ActionPerformed) {
                        try {
                            restoreItem(item.id)
                            Session.reload()
                        } catch (failed: KeycoveException) {
                            toast(failed.message.orEmpty())
                        }
                    }
                }
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            }
        },
        toast = toast,
    )

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 4.dp, top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Logo(30)
                Spacer(Modifier.size(10.dp))
                Text("Keycove", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                IconButton(onClick = { Session.lock() }) {
                    Icon(Icons.Outlined.Lock, contentDescription = stringResource(R.string.lock), tint = Palette.Dim)
                }
                IconButton(onClick = onSettings) {
                    Icon(Icons.Outlined.Settings, contentDescription = stringResource(R.string.settings), tint = Palette.Dim)
                }
                Box {
                    IconButton(onClick = { menu = true }) {
                        Icon(Icons.Outlined.MoreVert, contentDescription = stringResource(R.string.home_more), tint = Palette.Dim)
                    }
                    OverflowMenu(menu, { menu = false }, section, trashCount, onNavigate)
                }
            }
            SearchBar(query, { query = it }, Modifier.padding(horizontal = 16.dp, vertical = 10.dp))
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                // Everything, the tools and the trash included, in a sheet.
                Box(
                    Modifier
                        .size(36.dp)
                        .clip(CircleShape)
                        .background(Palette.Field)
                        .border(1.dp, Palette.Line, CircleShape)
                        .clickable { picking = true },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Outlined.Tune, stringResource(R.string.home_categories), tint = Palette.Dim, modifier = Modifier.size(18.dp))
                }
                val chips = buildList {
                    add(Category.ALL)
                    if (all.any { it.favorite }) add(Category.FAVORITES)
                    addAll(everyday)
                    addAll(technical)
                    addAll(tags.map { Category.tag(it) })
                }
                chips.forEach { option ->
                    CategoryChip(
                        categoryIcon(option),
                        categoryColor(option),
                        categoryLabel(option),
                        all.count { Category.accepts(option, it) },
                        option == category,
                    ) { choose(option) }
                }
                if (section.state == "locked") {
                    CategoryChip(glyphIcon("Lock"), Palette.Warn, stringResource(R.string.home_protected), section.lockedCount, false) { onNavigate("section") }
                }
                if (trashCount > 0) {
                    CategoryChip(glyphIcon("Trash"), Palette.Dim, stringResource(R.string.home_trash), trashCount, false) { onNavigate("trash") }
                }
            }
            ListHeader(category, shown.size, sort) {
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
                    if (!autofillOn && query.isEmpty() && category == Category.ALL) {
                        item(key = "banner") { AutofillBanner(onSettings) }
                    }
                    val codes = category == Category.CODES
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
                SnackbarHost(
                    snackbar,
                    Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 84.dp),
                ) { data ->
                    Snackbar(
                        data,
                        shape = RoundedCornerShape(14.dp),
                        containerColor = Palette.Raised,
                        contentColor = Palette.Text,
                        actionColor = Palette.AccentText,
                    )
                }
                FloatingActionButton(
                    onClick = { adding = true },
                    containerColor = Palette.Accent,
                    contentColor = Color.White,
                    shape = RoundedCornerShape(18.dp),
                    modifier = Modifier.align(Alignment.BottomEnd).navigationBarsPadding().padding(20.dp),
                ) {
                    Icon(Icons.Outlined.Add, contentDescription = stringResource(R.string.home_new_item))
                }
            }
        }
        if (picking) {
            CategorySheet(
                all, category, section, trashCount,
                onPick = ::choose,
                onNavigate = { route ->
                    picking = false
                    onNavigate(route)
                },
                onClosed = { picking = false },
            )
        }
        if (adding) {
            val first = Category.kindOf(category) ?: if (category == Category.CODES) "authenticator" else null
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

/** The category's name and count, and how the list is sorted. */
@Composable
private fun ListHeader(category: String, count: Int, sort: String, onSort: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(categoryLabel(category), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
        Spacer(Modifier.width(8.dp))
        Text(count.toString(), color = Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium)
        Spacer(Modifier.weight(1f))
        Box {
            Row(
                Modifier.clip(RoundedCornerShape(10.dp)).clickable { open = true }.padding(horizontal = 10.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(Icons.AutoMirrored.Outlined.Sort, null, tint = Palette.Mute, modifier = Modifier.size(16.dp))
                Text(sortLabel(sort), color = Palette.Dim, style = MaterialTheme.typography.labelMedium)
            }
            DropdownMenu(expanded = open, onDismissRequest = { open = false }, containerColor = Palette.Raised, shape = RoundedCornerShape(14.dp)) {
                listOf(Category.SORT_USED, Category.SORT_CHANGED, Category.SORT_NAME).forEach { option ->
                    DropdownMenuItem(
                        text = { Text(sortLabel(option), color = Palette.Text) },
                        trailingIcon = { if (option == sort) Icon(Icons.Outlined.Check, null, tint = Palette.AccentText) },
                        onClick = {
                            open = false
                            onSort(option)
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun sortLabel(sort: String): String = stringResource(
    when (sort) {
        Category.SORT_NAME -> R.string.home_sort_name
        Category.SORT_CHANGED -> R.string.home_sort_changed
        else -> R.string.home_sort_used
    },
)

/** The tools behind ⋮: the generator, the security check, the protected section, the trash. */
@Composable
private fun OverflowMenu(expanded: Boolean, onDismiss: () -> Unit, section: SectionInfo, trashCount: Int, onNavigate: (String) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val lockedText = stringResource(R.string.home_section_locked)
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss, containerColor = Palette.Raised, shape = RoundedCornerShape(14.dp)) {
        @Composable
        fun entry(icon: ImageVector, tint: Color, label: String, route: String, note: String? = null) {
            DropdownMenuItem(
                text = { Text(label, color = Palette.Text) },
                leadingIcon = { Icon(icon, null, tint = tint) },
                trailingIcon = if (note != null) {
                    { Text(note, color = Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium) }
                } else {
                    null
                },
                onClick = {
                    onDismiss()
                    onNavigate(route)
                },
            )
        }
        entry(glyphIcon("Sparkle"), GeneratorColor, stringResource(R.string.home_generator), "generator")
        entry(glyphIcon("ShieldCheck"), Palette.Success, stringResource(R.string.home_audit), "audit")
        entry(
            if (section.state == "open") Icons.Outlined.LockOpen else glyphIcon("Lock"),
            if (section.state == "locked") Palette.Warn else if (section.state == "open") Palette.Success else Palette.Dim,
            stringResource(R.string.home_protected_section),
            "section",
        )
        if (section.state == "open") {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.home_lock_section), color = Palette.Text) },
                leadingIcon = { Icon(Icons.Outlined.Lock, null, tint = Palette.Dim) },
                onClick = {
                    onDismiss()
                    try {
                        lockSection()
                        Session.reload(quiet = true)
                        toast(lockedText)
                    } catch (failed: KeycoveException) {
                        toast(failed.message.orEmpty())
                    }
                },
            )
        }
        HorizontalDivider(color = Palette.Line)
        entry(glyphIcon("Trash"), Palette.Dim, stringResource(R.string.home_trash), "trash", trashCount.takeIf { it > 0 }?.toString())
    }
}

@Composable
private fun SmallChoice(label: String, selected: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(9.dp)
    Box(
        Modifier
            .clip(shape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.2f) else Color.Transparent)
            .border(1.dp, if (selected) Palette.Accent.copy(alpha = 0.55f) else Palette.Line, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 6.dp),
    ) {
        Text(label, color = if (selected) Palette.Text else Palette.Dim, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
private fun SearchBar(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier) {
    TextField(
        value = query,
        onValueChange = onChange,
        modifier = modifier.fillMaxWidth().border(1.dp, Palette.Line, FieldShape),
        placeholder = { Text(stringResource(R.string.search_hint), color = Palette.Mute) },
        leadingIcon = { Icon(Icons.Outlined.Search, null, tint = Palette.Mute) },
        trailingIcon = if (query.isNotEmpty()) {
            { IconButton(onClick = { onChange("") }) { Icon(Icons.Outlined.Close, stringResource(R.string.clear), tint = Palette.Dim) } }
        } else {
            null
        },
        singleLine = true,
        shape = FieldShape,
        colors = TextFieldDefaults.colors(
            focusedContainerColor = Palette.Field,
            unfocusedContainerColor = Palette.Field,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
            cursorColor = Palette.Accent,
        ),
    )
}

/**
 * One item in a list: its picture, title and subtitle, and what it has (a star, a one-time
 * code, a card's bank, an expiry). Also used by the autofill picker.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ItemRow(
    item: Item,
    trailing: @Composable (() -> Unit)? = null,
    subtitle: String? = null,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = 10.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Cards are wider than the square tiles; every row keeps the same slot so titles line up.
        Box(Modifier.width(if (item.kind == "card" && item.card != null) cardWidth(40.dp) else 40.dp), contentAlignment = Alignment.Center) {
            ItemBadge(item, 40.dp)
        }
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    item.title.ifBlank { stringResource(R.string.untitled) },
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (item.favorite) Icon(Icons.Outlined.Star, stringResource(R.string.favorite), tint = FavoriteColor, modifier = Modifier.size(14.dp))
                if (item.hasTotp) Icon(Icons.Outlined.Schedule, stringResource(R.string.one_time_code), tint = Palette.AccentText, modifier = Modifier.size(14.dp))
                ExpiryTag(item.expiry)
            }
            val card = item.card
            val second = subtitle ?: item.subtitle.ifBlank { item.urls.firstOrNull()?.let(::hostOf).orEmpty() }
            if (card != null && subtitle == null) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 2.dp)) {
                    if (second.isNotEmpty()) {
                        Text(second, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    }
                    CardChip(card)
                }
            } else if (second.isNotEmpty()) {
                Text(second, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            } else {
                Kinds.of(item.kind)?.let { kind ->
                    Text(kind.name, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1)
                }
            }
        }
        trailing?.invoke()
    }
}

fun hostOf(url: String): String =
    url.substringAfter("://").substringBefore('/').substringBefore('?').removePrefix("www.")

@Composable
private fun AutofillBanner(onSettings: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 4.dp, end = 4.dp, top = 4.dp, bottom = 10.dp)
            .clip(CardShape)
            .background(Palette.Accent.copy(alpha = 0.14f))
            .border(1.dp, Palette.Accent.copy(alpha = 0.35f), CardShape)
            .clickable(onClick = onSettings)
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.banner_autofill_title), style = MaterialTheme.typography.titleSmall)
            Text(stringResource(R.string.banner_autofill_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.AccentText)
    }
}

@Composable
private fun EmptyList(vaultEmpty: Boolean, searching: Boolean) {
    Column(
        Modifier.fillMaxWidth().padding(top = 72.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)).background(Palette.Accent.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(if (searching) Icons.Outlined.Search else Icons.Outlined.Lock, null, tint = Palette.AccentText)
        }
        Spacer(Modifier.height(14.dp))
        Text(
            stringResource(if (searching) R.string.no_results else if (vaultEmpty) R.string.no_items else R.string.nothing_here),
            style = MaterialTheme.typography.titleMedium,
        )
        Spacer(Modifier.height(4.dp))
        Text(
            stringResource(if (searching) R.string.try_another_word else R.string.home_add_with_plus),
            color = Palette.Mute,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}
