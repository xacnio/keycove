package dev.xacnio.keycove.ui.home

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TriStateCheckbox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.CardFilter
import dev.xacnio.keycove.ui.EmptyList
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.SearchBar
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.ListFilter
import uniffi.keycove_mobile.bulkApply

/** Whether [item] is in [tag]'s list already: it has the tag, or one under it. */
private fun hasTag(item: Item, tag: String): Boolean =
    item.tags.any { it.equals(tag, ignoreCase = true) || it.startsWith("$tag/", ignoreCase = true) }

/**
 * "Choose existing" in a tag's list: the vault's items (not the trash, the archive or a locked
 * section) to put [tag] on, searched, a site's accounts under one row as in the lists (its mark
 * chooses all of them), many at once. The ones already tagged show checked and can't be chosen.
 * "Add to tag (N)" tags them as the bar does for many, then says how many and closes.
 */
@Composable
fun TagItemsPicker(tag: String, onClosed: () -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    var chosen by remember { mutableStateOf<Set<String>>(emptySet()) }
    var busy by remember { mutableStateOf(false) }
    val searching = query.isNotBlank()
    val groups = rememberSiteGroups("pick:$tag", query)
    val shown = rememberListed(ListFilter(Category.ALL, query, Category.sort, CardFilter.All.key, null))
    val grouped = Look.groupSites
    val entries = remember(shown, grouped) { if (grouped) groupBySite(shown) else shown.map { SiteEntry.One(it) } }

    BottomSheet(onClosed, height = 0.94f) { close ->
        fun add() {
            val ids = shown.filter { it.id in chosen && !hasTag(it, tag) }.map { it.id }
            if (ids.isEmpty() || busy) return
            busy = true
            scope.launch {
                try {
                    val changed = Session.work { bulkApply(ids, "add_tag", tag) }.toInt()
                    Session.reload()
                    toast(context.resources.getQuantityString(R.plurals.tag_pick_added, changed, changed))
                    close()
                } catch (failed: KeycoveException) {
                    toast(failed.message.orEmpty())
                } finally {
                    busy = false
                }
            }
        }
        Column(Modifier.fillMaxSize().navigationBarsPadding().padding(bottom = 12.dp)) {
            Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp)) {
                SheetTitle(stringResource(R.string.tag_add_choose_existing), "#$tag")
                SearchBar(query, { query = it })
            }
            LazyColumn(
                Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
            ) {
                entries.forEach { entry ->
                    when (entry) {
                        is SiteEntry.One -> item(key = entry.item.id) {
                            PickRow(entry.item, hasTag(entry.item, tag), entry.item.id in chosen, nested = false, Modifier.animateItem()) {
                                chosen = if (entry.item.id in chosen) chosen - entry.item.id else chosen + entry.item.id
                            }
                        }
                        is SiteEntry.Site -> {
                            val open = groups.isOpen(entry.site, searching)
                            item(key = "site:" + entry.site) {
                                val free = entry.logins.filterNot { hasTag(it, tag) }.map { it.id }
                                val marked = entry.logins.count { hasTag(it, tag) || it.id in chosen }
                                val state = when (marked) {
                                    0 -> ToggleableState.Off
                                    entry.logins.size -> ToggleableState.On
                                    else -> ToggleableState.Indeterminate
                                }
                                PickGroupRow(
                                    entry,
                                    open,
                                    state,
                                    enabled = free.isNotEmpty(),
                                    Modifier.animateItem(),
                                    onToggle = { groups.toggle(entry.site, searching) },
                                ) {
                                    chosen = if (free.all { it in chosen }) chosen - free.toSet() else chosen + free
                                }
                            }
                            if (open) {
                                items(entry.logins, key = { it.id }) { login ->
                                    PickRow(login, hasTag(login, tag), login.id in chosen, nested = true, Modifier.animateItem()) {
                                        chosen = if (login.id in chosen) chosen - login.id else chosen + login.id
                                    }
                                }
                            }
                        }
                    }
                }
                if (shown.isEmpty()) {
                    item(key = "empty") { EmptyList(vaultEmpty = false, searching = searching) }
                }
            }
            val count = shown.count { it.id in chosen && !hasTag(it, tag) }
            PrimaryButton(
                stringResource(R.string.tag_pick_add, count),
                ::add,
                Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                enabled = count > 0,
                busy = busy,
            )
        }
    }
}

@Composable
private fun checkColors() = CheckboxDefaults.colors(
    checkedColor = Palette.Accent,
    uncheckedColor = Palette.Mute,
    checkmarkColor = Color.White,
    disabledCheckedColor = Palette.Mute.copy(alpha = 0.6f),
    disabledIndeterminateColor = Palette.Mute.copy(alpha = 0.6f),
)

/** One item to choose: its badge, its title and second line ("Already tagged" when it is), and a checkbox. */
@Composable
private fun PickRow(item: Item, tagged: Boolean, chosen: Boolean, nested: Boolean, modifier: Modifier, onToggle: () -> Unit) {
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier
            .padding(start = if (nested) 22.dp else 0.dp, top = 3.dp, bottom = 3.dp)
            .fillMaxWidth()
            .glass(shape, tint = if (chosen) Palette.Accent else null)
            .clip(shape)
            .clickable(enabled = !tagged, onClick = onToggle)
            .padding(start = 10.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) { ItemBadge(item, 40.dp) }
        Column(Modifier.weight(1f)) {
            Text(
                item.title.ifBlank { stringResource(R.string.untitled) },
                style = MaterialTheme.typography.titleMedium,
                color = if (tagged) Palette.Dim else Palette.Text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val second = if (tagged) stringResource(R.string.tag_pick_already) else item.subtitle.ifBlank { item.site.orEmpty() }
            if (second.isNotEmpty()) {
                Text(second, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Checkbox(checked = tagged || chosen, onCheckedChange = { onToggle() }, enabled = !tagged, colors = checkColors())
    }
}

/** A site's accounts in the picker: a tap opens or closes it, its checkbox chooses all of them (three-way). */
@Composable
private fun PickGroupRow(
    entry: SiteEntry.Site,
    open: Boolean,
    state: ToggleableState,
    enabled: Boolean,
    modifier: Modifier,
    onToggle: () -> Unit,
    onCheck: () -> Unit,
) {
    val turn by animateFloatAsState(if (open) 90f else 0f, label = "pick chevron")
    val count = pluralStringResource(R.plurals.site_group_accounts, entry.logins.size, entry.logins.size)
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier
            .padding(vertical = 3.dp)
            .fillMaxWidth()
            .glass(shape)
            .clip(shape)
            .clickable(onClickLabel = stringResource(if (open) R.string.site_group_collapse else R.string.home_site_expand), onClick = onToggle)
            .padding(start = 10.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) { ItemBadge(entry.logins[0], 40.dp) }
        Column(Modifier.weight(1f)) {
            Text(entry.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                if (entry.name == entry.site) count else "${entry.site} · $count",
                color = Palette.Mute,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute, modifier = Modifier.size(22.dp).rotate(turn))
        TriStateCheckbox(state = state, onClick = onCheck, enabled = enabled, colors = checkColors())
    }
}
