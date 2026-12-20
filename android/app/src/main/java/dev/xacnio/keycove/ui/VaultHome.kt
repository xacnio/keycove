package dev.xacnio.keycove.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Sort
import androidx.compose.material.icons.outlined.Alarm
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Star
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarDuration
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
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.home.AddItemSheet
import dev.xacnio.keycove.ui.home.CardChip
import dev.xacnio.keycove.ui.home.Category
import dev.xacnio.keycove.ui.home.CategoryGrid
import dev.xacnio.keycove.ui.home.ExpiryTag
import dev.xacnio.keycove.ui.home.FavoriteColor
import dev.xacnio.keycove.ui.home.HomeRow
import dev.xacnio.keycove.ui.home.siteRows
import dev.xacnio.keycove.ui.home.rememberSiteGroups
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.ui.home.ItemBadge
import dev.xacnio.keycove.ui.home.Kinds
import dev.xacnio.keycove.ui.home.RowActions
import dev.xacnio.keycove.ui.home.SectionInfo
import dev.xacnio.keycove.ui.home.of
import dev.xacnio.keycove.ui.home.rememberCounts
import dev.xacnio.keycove.ui.home.rememberListed
import uniffi.keycove_mobile.ListFilter
import dev.xacnio.keycove.ui.home.Selection
import dev.xacnio.keycove.ui.home.SelectionTopBarSwap
import dev.xacnio.keycove.ui.home.rememberSelection
import dev.xacnio.keycove.ui.home.glyphIcon
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.lockSection
import uniffi.keycove_mobile.lockedCount
import uniffi.keycove_mobile.restoreItem
import uniffi.keycove_mobile.sectionState
import uniffi.keycove_mobile.setFavorite
import uniffi.keycove_mobile.setItemsArchived
import uniffi.keycove_mobile.trashItem
import uniffi.keycove_mobile.trashedItems
import uniffi.keycove_mobile.hostOf

/** Which cards the card list shows, by the library's keys (it decides which cards each takes). */
internal enum class CardFilter(val key: String, val label: Int) {
    All("all", R.string.home_card_all),
    Credit("credit", R.string.home_card_credit),
    Debit("debit", R.string.home_card_debit),
    Virtual("virtual", R.string.home_card_virtual),
}

/** The protected section and the trash as home shows them; read again on resume and whenever items change. */
/** What [rememberPlaces] read last, shown at once on the next screen. */
private var lastPlaces = SectionInfo("off", 0) to 0

@Composable
internal fun rememberPlaces(all: List<Item>): Pair<SectionInfo, Int> {
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose { }
    }
    // Read off the main thread (they ask the vault); the last values show meanwhile.
    val section by produceState(lastPlaces.first, all, resumed) {
        value = Session.work {
            try {
                SectionInfo(sectionState(), lockedCount().toInt())
            } catch (_: KeycoveException) {
                SectionInfo("off", 0)
            }
        }
        lastPlaces = value to lastPlaces.second
    }
    val trashCount by produceState(lastPlaces.second, all, resumed) {
        value = Session.work {
            try {
                trashedItems().size
            } catch (_: KeycoveException) {
                0
            }
        }
        lastPlaces = lastPlaces.first to value
    }
    return section to trashCount
}

/**
 * What a list's rows do: open, star, archive, and move to the trash with Undo in [snackbar];
 * with a [selection], the rows can be chosen for the actions on many.
 */
@Composable
internal fun rememberRowActions(onOpen: (Item) -> Unit, snackbar: SnackbarHostState, selection: Selection? = null): RowActions {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val movedText = stringResource(R.string.home_moved_to_trash)
    val undoText = stringResource(R.string.home_undo)
    val archivedText = stringResource(R.string.archived_toast)
    val unarchivedText = stringResource(R.string.unarchived_toast)
    return RowActions(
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
        archive = { item ->
            try {
                setItemsArchived(listOf(item.id), !item.archived)
                Session.reload()
                toast(if (item.archived) unarchivedText else archivedText)
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            }
        },
        selection = selection,
    )
}

/**
 * Keeps [state] where it was when coming back to the screen, and goes to the top only when
 * [key] (what the list shows) changes.
 */
@Composable
internal fun ScrollToTopOn(key: String, state: LazyListState) {
    var shownKey by rememberSaveable { mutableStateOf(key) }
    LaunchedEffect(key) {
        if (shownKey != key) state.scrollToItem(0)
        shownKey = key
    }
}

/**
 * The open vault's home: search across everything on top, then the places in the vault as a
 * grid of boxes (each opens its list), and the few items used last, one tap away.
 * [onNavigate] opens another screen by its route: `list:<category>`, `trash`, `settings`,
 * `audit`, `section`, `generator`.
 */
@Composable
fun VaultHome(
    autofillOn: Boolean,
    onOpen: (Item) -> Unit,
    onAdd: (kind: String) -> Unit,
    onSettings: () -> Unit,
    onNavigate: (String) -> Unit = {},
    searchPending: Boolean = false,
    onSearchShown: () -> Unit = {},
) {
    val snackbar = remember { SnackbarHostState() }
    val all by Session.itemList.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    var sort by rememberSaveable { mutableStateOf(Category.sort) }
    var adding by rememberSaveable { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val (section, trashCount) = rememberPlaces(all)
    val selection = rememberSelection()
    val actions = rememberRowActions(onOpen, snackbar, selection)
    val searching = query.isNotBlank()
    // Everything the search finds, and the few used last: both from the library, off the main thread.
    val results = rememberListed(if (searching) ListFilter(Category.ALL, query, sort, CardFilter.All.key, null) else null)
    val recent = rememberListed(ListFilter(Category.ALL, "", Category.SORT_USED, CardFilter.All.key, 5u))
    // The search's site groups: open while it searches, as the lists' own searches.
    val siteGroups = rememberSiteGroups("search", query)
    val listState = rememberLazyListState()
    val haze = remember { HazeState() }
    ScrollToTopOn("$searching|$sort", listState)
    val scope = rememberCoroutineScope()
    // The floating bar's Search puts the cursor in the search field.
    val searchFocus = remember { FocusRequester() }
    var searchFocused by remember { mutableStateOf(false) }
    val focusManager = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    // Back leaves the search first.
    BackHandler(enabled = searching) { query = "" }
    // The floating bar's Search from another screen: once back here, the cursor goes in the search field.
    LaunchedEffect(searchPending) {
        if (!searchPending) return@LaunchedEffect
        delay(350)
        runCatching { searchFocus.requestFocus() }
        keyboard?.show()
        onSearchShown()
    }

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            SelectionTopBarSwap(selection, if (searching) results else recent) { Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 4.dp, top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Logo(30)
                Spacer(Modifier.size(10.dp))
                // With more than one profile, the open one (and the way to another) in the name's place.
                val profiles by dev.xacnio.keycove.Profiles.list.collectAsState()
                Box(Modifier.weight(1f)) {
                    if (profiles.size > 1) {
                        ProfileSwitcher()
                    } else {
                        Text("Keycove", style = MaterialTheme.typography.titleLarge.copy(shadow = TextLift))
                    }
                }
                SyncButton(onSettings = { onNavigate("settings:sync") })
                IconButton(onClick = { Session.lock() }) {
                    Icon(Icons.Outlined.Lock, contentDescription = stringResource(R.string.lock), tint = Palette.Dim)
                }
                Box {
                    IconButton(onClick = { menu = true }) {
                        Icon(Icons.Outlined.MoreVert, contentDescription = stringResource(R.string.home_more), tint = Palette.Dim)
                    }
                    OverflowMenu(menu, { menu = false }, section, trashCount, onNavigate)
                }
            } }
            SearchBar(
                query,
                { query = it },
                Modifier
                    .padding(horizontal = 16.dp, vertical = 10.dp)
                    .focusRequester(searchFocus)
                    .onFocusChanged { searchFocused = it.isFocused },
            )
            if (searching) {
                ListHeader(stringResource(R.string.home_results), results.size, sort) {
                    sort = it
                    Category.sort = it
                }
            }
            Box(Modifier.weight(1f)) {
                Box(Modifier.fillMaxSize().hazeSource(haze)) {
                    LazyColumn(
                        Modifier.fillMaxSize(),
                        state = listState,
                        contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = listBottomRoom()),
                    ) {
                        if (searching) {
                            siteRows(results, Look.groupSites, siteGroups, searching = true, actions, codes = false) { site -> onNavigate("site:$site") }
                            if (results.isEmpty()) {
                                item(key = "empty") { EmptyList(all.isEmpty(), true) }
                            }
                        } else {
                            if (!autofillOn) {
                                item(key = "banner") { AutofillBanner(onSettings) }
                            }
                            item(key = "grid") {
                                Column(Modifier.padding(horizontal = 8.dp)) {
                                    CategoryGrid(section, trashCount, onPick = { onNavigate("list:$it") }, onNavigate = onNavigate)
                                }
                            }
                            if (all.isEmpty()) {
                                item(key = "empty") { EmptyList(vaultEmpty = true, searching = false) }
                            } else {
                                item(key = "recent") {
                                    SectionLabel(stringResource(R.string.home_recent), Modifier.padding(start = 8.dp, top = 22.dp))
                                }
                                items(recent, key = { it.id }) { item -> HomeRow(item, actions, false) }
                            }
                        }
                    }
                }
                FastScroller(listState, bottomPadding = listBottomRoom(), label = if (searching && sort == Category.SORT_NAME) letterOf(results) else null)
                // While choosing many, the floating bar slides away (the actions are in the top bar).
                ListOverlay(
                    snackbar,
                    haze,
                    selected = if (searching || searchFocused) NavTab.Search else NavTab.Vault,
                    onVault = {
                        query = ""
                        focusManager.clearFocus()
                        scope.launch { listState.animateScrollToItem(0) }
                    },
                    onSearch = {
                        runCatching { searchFocus.requestFocus() }
                        keyboard?.show()
                    },
                    onAdd = { adding = true },
                    onNavigate = { route -> if (route == "settings") onSettings() else onNavigate(route) },
                    showBar = !selection.active,
                )
            }
        }
        if (adding) {
            AddItemSheet(
                null,
                onPick = { kind ->
                    adding = false
                    onAdd(kind)
                },
                onClosed = { adding = false },
            )
        }
    }
}

/** What the list shows and how many, and how it is sorted; Favorites and a tag's list also offer their own order ([custom]). */
@Composable
internal fun ListHeader(label: String, count: Int, sort: String, custom: Boolean = false, onSort: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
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
                val options = listOf(Category.SORT_USED, Category.SORT_CHANGED, Category.SORT_NAME)
                (if (custom) options + Category.SORT_CUSTOM else options).forEach { option ->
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
        Category.SORT_CUSTOM -> R.string.home_sort_custom
        else -> R.string.home_sort_used
    },
)

/** The tools behind ⋮: the generator, the security check, the protected section, the archive, the trash. */
@Composable
internal fun OverflowMenu(expanded: Boolean, onDismiss: () -> Unit, section: SectionInfo, trashCount: Int, onNavigate: (String) -> Unit) {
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
        // The generator is on the floating bar.
        entry(glyphIcon("ShieldCheck"), Palette.Success, stringResource(R.string.home_audit), "audit")
        entry(Icons.Outlined.Email, Palette.AccentText, stringResource(R.string.home_emails), "emails")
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
        val archived = rememberCounts().of(Category.ARCHIVE)
        entry(Icons.Outlined.Archive, Palette.Dim, stringResource(R.string.archive), "archive", archived.takeIf { it > 0 }?.toString())
        entry(glyphIcon("Trash"), Palette.Dim, stringResource(R.string.home_trash), "trash", trashCount.takeIf { it > 0 }?.toString())
    }
}

@Composable
internal fun SmallChoice(label: String, selected: Boolean, onClick: () -> Unit) {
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
internal fun SearchBar(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier, hint: String? = null) {
    TextField(
        value = query,
        onValueChange = onChange,
        // The same glass as the cards around it.
        modifier = modifier.fillMaxWidth().glass(FieldShape),
        placeholder = { Text(hint ?: stringResource(R.string.search_hint), color = Palette.Dim, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        leadingIcon = { Icon(Icons.Outlined.Search, null, tint = Palette.Dim) },
        trailingIcon = if (query.isNotEmpty()) {
            { IconButton(onClick = { onChange("") }) { Icon(Icons.Outlined.Close, stringResource(R.string.clear), tint = Palette.Dim) } }
        } else {
            null
        },
        singleLine = true,
        shape = FieldShape,
        colors = TextFieldDefaults.colors(
            focusedContainerColor = Color.Transparent,
            unfocusedContainerColor = Color.Transparent,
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
    // A reminder due (or due within a week) shows as a small clock in the danger (or warn) colour.
    val renewal = Session.renewalStates.collectAsState().value[item.id]
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = 10.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Every badge, cards included, is the same square, so titles line up.
        Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) {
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
                if (renewal == "due" || renewal == "soon") {
                    Icon(Icons.Outlined.Alarm, stringResource(R.string.renewal), tint = if (renewal == "due") Palette.Danger else Palette.Warn, modifier = Modifier.size(14.dp))
                }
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

@Composable
internal fun AutofillBanner(onSettings: () -> Unit) {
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
internal fun EmptyList(vaultEmpty: Boolean, searching: Boolean) {
    Column(
        Modifier.fillMaxWidth().padding(top = if (vaultEmpty && !searching) 40.dp else 72.dp),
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
