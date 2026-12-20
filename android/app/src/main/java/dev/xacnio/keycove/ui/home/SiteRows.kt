package dev.xacnio.keycove.ui.home

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.outlined.Remove
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.hostOf
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.groupBySite as libraryGroupBySite

/**
 * A list row once a site's logins are put together (`group_by_site` in keycove-core): an item on
 * its own, or the logins of one site. The same on iOS (`HomeSiteEntry`).
 */
sealed interface SiteEntry {
    data class One(val item: Item) : SiteEntry
    /** [name]: the logins' shared title ("Kick"), else the site; [logins] in the order put in. */
    data class Site(val site: String, val name: String, val logins: List<Item>) : SiteEntry
}

private fun entries(items: List<Item>, keepSingle: Boolean): List<SiteEntry> =
    libraryGroupBySite(items, keepSingle).map { group ->
        group.site?.let { SiteEntry.Site(it, group.name, group.items) } ?: SiteEntry.One(group.items.first())
    }

/** The last list put together, so a list drawn again (it is, often) is not sent over again. */
private object LastGrouping {
    var items: List<Item>? = null
    var entries: List<SiteEntry> = emptyList()
}

/**
 * The library's grouping as the lists show it: the logins of a site that has two or more in the
 * list go under one row, which sits where its first login was, its logins in the order put in
 * (here or on the desktop); a site with one login stays a plain row.
 */
fun groupBySite(items: List<Item>): List<SiteEntry> = synchronized(LastGrouping) {
    if (LastGrouping.items === items) return LastGrouping.entries
    entries(items, keepSingle = false).also {
        LastGrouping.items = items
        LastGrouping.entries = it
    }
}

/** One site's group among [logins]: its name and its logins in order (even a single login). */
fun siteGroup(site: String, logins: List<Item>): SiteEntry.Site =
    entries(logins.filter { it.site == site }, keepSingle = true).filterIsInstance<SiteEntry.Site>().firstOrNull()
        ?: SiteEntry.Site(site, site, emptyList())

/**
 * Which site groups of one list are open: kept for the session (until the vault locks), per
 * list, not synced. While a search is on, every group starts open (what was found is in sight)
 * and a tap closes it, until the search changes.
 */
@Stable
class SiteGroups internal constructor() {
    private var open by mutableStateOf<Set<String>>(emptySet())
    private var searchClosed by mutableStateOf<Set<String>>(emptySet())
    private var searched = ""

    fun isOpen(site: String, searching: Boolean): Boolean = if (searching) site !in searchClosed else site in open

    fun toggle(site: String, searching: Boolean) {
        if (searching) {
            searchClosed = if (site in searchClosed) searchClosed - site else searchClosed + site
        } else {
            open = if (site in open) open - site else open + site
        }
    }

    /** A new search opens every group again. */
    internal fun searchFor(query: String) {
        if (query == searched) return
        searched = query
        searchClosed = emptySet()
    }
}

/** Every list's open groups, for as long as the vault is open. */
object SiteExpansion {
    private val lists = HashMap<String, SiteGroups>()

    fun of(list: String): SiteGroups = synchronized(lists) { lists.getOrPut(list) { SiteGroups() } }

    /** The vault locked: every group closed again. */
    fun clear() = synchronized(lists) { lists.clear() }
}

/** The open groups of the list [list] (`all`, `tag:Work`, `search`…), searched for [query]. */
@Composable
fun rememberSiteGroups(list: String, query: String): SiteGroups {
    val groups = remember(list) { SiteExpansion.of(list) }
    LaunchedEffect(groups, query.trim()) { groups.searchFor(query.trim()) }
    return groups
}

/**
 * The rows of a list. With [grouped] (the "Group accounts of the same site" setting), the logins
 * of a site that has two or more here sit under one row, which opens and closes in place; each
 * login then is a row of its own a step in (open, its menu, choosing work as anywhere). [onSite]
 * opens the site's own screen (its logins as cards to copy from, star and put in order).
 */
fun LazyListScope.siteRows(
    items: List<Item>,
    grouped: Boolean,
    groups: SiteGroups,
    searching: Boolean,
    actions: RowActions,
    codes: Boolean,
    reorder: ListReorder? = null,
    onSite: (String) -> Unit,
) {
    // The held row keeps its place as an empty gap (it is drawn over the list at the finger).
    fun LazyItemScope.place(key: String): Modifier =
        if (reorder != null && reorder.held == key) Modifier.graphicsLayer { alpha = 0f } else Modifier.animateItem()
    if (!grouped) {
        items(items, key = { it.id }) { item -> HomeRow(item, actions, codes, modifier = place(item.id), reorder = reorder) }
        return
    }
    groupBySite(items).forEach { entry ->
        when (entry) {
            is SiteEntry.One -> item(key = entry.item.id) { HomeRow(entry.item, actions, codes, modifier = place(entry.item.id), reorder = reorder) }
            is SiteEntry.Site -> {
                val open = groups.isOpen(entry.site, searching)
                item(key = "site:" + entry.site) {
                    SiteRow(
                        entry,
                        open,
                        actions.selection,
                        place("site:" + entry.site),
                        onToggle = { groups.toggle(entry.site, searching) },
                        onSite = { onSite(entry.site) },
                        reorder = reorder,
                    )
                }
                if (open) {
                    items(entry.logins, key = { it.id }) { login ->
                        HomeRow(login, actions, codes, subtitle = siteLine(login, entry.site), nested = true, modifier = place(login.id), reorder = reorder)
                    }
                }
            }
        }
    }
}

/** The rows [siteRows] draws for [items], as a drag in a list with its own order (Favorites, a tag) sees them. */
fun reorderRows(items: List<Item>, grouped: Boolean, groups: SiteGroups, searching: Boolean): List<ReorderRow> {
    if (!grouped) return items.map { ReorderRow(it.id, listOf(it.id), item = it) }
    val rows = ArrayList<ReorderRow>()
    groupBySite(items).forEach { entry ->
        when (entry) {
            is SiteEntry.One -> rows += ReorderRow(entry.item.id, listOf(entry.item.id), item = entry.item)
            is SiteEntry.Site -> {
                val open = groups.isOpen(entry.site, searching)
                rows += ReorderRow("site:" + entry.site, entry.logins.map { it.id }, site = entry, open = open)
                if (open) {
                    entry.logins.forEach { login ->
                        rows += ReorderRow(login.id, listOf(login.id), item = login, subtitle = siteLine(login, entry.site), nested = true)
                    }
                }
            }
        }
    }
    return rows
}

/** A login's second line under its site: who it is for, and its own host when that is not the site itself. */
private fun siteLine(item: Item, site: String): String? {
    val host = item.urls.firstOrNull()?.let(::hostOf).orEmpty().lowercase()
    return listOfNotNull(item.subtitle.ifBlank { null }, host.takeIf { it.isNotEmpty() && it != site })
        .joinToString(" · ")
        .ifEmpty { null }
}

/** How many of [logins] are in [selection]: none, some or all. */
internal fun groupState(logins: List<Item>, chosen: Set<String>): ToggleableState {
    val count = logins.count { it.id in chosen }
    return when (count) {
        0 -> ToggleableState.Off
        logins.size -> ToggleableState.On
        else -> ToggleableState.Indeterminate
    }
}

/**
 * The row of a site with two or more logins in the list: its picture (the first login's), its
 * name, how many accounts, and a chevron that turns as it opens. A tap opens or closes it; a long
 * press offers the site's own screen and choosing all its logins. While choosing, a three-way
 * mark at the end chooses (or lets go of) all of them.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun SiteRow(
    entry: SiteEntry.Site,
    open: Boolean,
    selection: Selection?,
    modifier: Modifier,
    onToggle: () -> Unit,
    onSite: () -> Unit,
    reorder: ListReorder? = null,
) {
    val logins = entry.logins
    val turn by animateFloatAsState(if (open) 90f else 0f, label = "site chevron")
    val count = pluralStringResource(R.plurals.site_group_accounts, logins.size, logins.size)
    val hint = stringResource(if (open) R.string.site_group_collapse else R.string.home_site_expand)
    val choosing = selection?.takeIf { it.active }
    var menu by remember { mutableStateOf(false) }
    val ids = logins.map { it.id }
    val longPress = { if (choosing == null) menu = true else onToggle() }
    // In a list with its own order (Favorites, a tag) the hold drags the row; let go without moving, it is this long press.
    RegisterLongPress(reorder, "site:" + entry.site, longPress)
    Box(modifier.padding(vertical = 3.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .glass(RoundedCornerShape(14.dp))
                .clip(RoundedCornerShape(14.dp))
                .combinedClickable(
                    onClickLabel = hint,
                    onClick = onToggle,
                    onLongClick = if (reorder == null) longPress else null,
                )
                .padding(horizontal = 10.dp, vertical = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) {
                ItemBadge(logins[0], 40.dp)
            }
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(entry.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    if (logins.any { it.favorite }) Icon(Icons.Outlined.Star, null, tint = FavoriteColor, modifier = Modifier.size(14.dp))
                }
                Text(
                    if (entry.name == entry.site) count else "${entry.site} · $count",
                    color = Palette.Mute,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (choosing != null) {
                val state = groupState(logins, choosing.ids)
                Box(
                    Modifier.clip(CircleShape).clickable { choosing.setAll(ids, state != ToggleableState.On) }.padding(4.dp),
                ) { GroupMark(state) }
            }
            Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute, modifier = Modifier.padding(end = 4.dp).rotate(turn))
        }
        DropdownMenu(
            expanded = menu,
            onDismissRequest = { menu = false },
            offset = DpOffset(56.dp, 0.dp),
            containerColor = Palette.Raised,
            shape = RoundedCornerShape(14.dp),
        ) {
            MenuRow(Icons.Outlined.GridView, stringResource(R.string.site_group_open)) {
                menu = false
                onSite()
            }
            if (selection != null) {
                MenuRow(Icons.Outlined.CheckCircle, stringResource(R.string.select)) {
                    menu = false
                    selection.setAll(ids, true)
                }
            }
        }
    }
}

/** A group's mark while choosing: empty, a dash when some of its logins are chosen, a check when all are. */
@Composable
internal fun GroupMark(state: ToggleableState) {
    val filled = state != ToggleableState.Off
    Box(
        Modifier
            .size(24.dp)
            .clip(CircleShape)
            .background(if (filled) Palette.Accent else Color.Transparent)
            .border(2.dp, if (filled) Palette.Accent else Palette.Mute, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        when (state) {
            ToggleableState.On -> Icon(Icons.Outlined.Check, null, tint = Color.White, modifier = Modifier.size(16.dp))
            ToggleableState.Indeterminate -> Icon(Icons.Outlined.Remove, null, tint = Color.White, modifier = Modifier.size(16.dp))
            ToggleableState.Off -> Unit
        }
    }
}
