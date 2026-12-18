package dev.xacnio.keycove.ui.home

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.hostOf
import uniffi.keycove_mobile.Item

/**
 * A list row once a site's logins are put together (`group_by_site` in keycove-core): an item on
 * its own, or the logins of one site. The same on iOS (`HomeSiteEntry`).
 */
sealed interface SiteEntry {
    data class One(val item: Item) : SiteEntry
    data class Site(val site: String, val logins: List<Item>) : SiteEntry
}

/** The logins' title when they all share it ("Kick"), the site's domain otherwise. */
fun siteName(site: String, logins: List<Item>): String {
    val titles = logins.map { it.title.trim().lowercase() }.toSet()
    return logins.firstOrNull()?.title?.trim()?.takeIf { titles.size == 1 && it.isNotEmpty() } ?: site
}

/** A site's logins in the order put in (here or on the desktop); unranked ones after, as they came. */
fun rankedLogins(logins: List<Item>): List<Item> = logins.sortedBy { it.siteRank ?: UInt.MAX_VALUE }

/** A site's group sits where its first login was; even a site with one login opens its own screen. */
fun groupBySite(items: List<Item>): List<SiteEntry> {
    val bySite = LinkedHashMap<String, MutableList<Item>>()
    val order = mutableListOf<Any>()
    for (item in items) {
        val site = item.site
        if (site == null) {
            order += item
        } else {
            bySite.getOrPut(site) { mutableListOf<Item>().also { order += site } } += item
        }
    }
    return order.map { entry ->
        if (entry is Item) {
            SiteEntry.One(entry)
        } else {
            // In the order the logins were put in on the desktop (a stable sort: the rest keep the
            // list's order after them). A single login still becomes a site, so it opens the same
            // grid (with "Add account") as a site with many.
            SiteEntry.Site(entry as String, rankedLogins(bySite.getValue(entry)))
        }
    }
}

/**
 * The rows of a list with each site's logins under one row, which opens the site's own screen
 * ([onSite]): its logins as cards to copy from, star and put in order, as on the desktop.
 * [openAll] lists every login under its site instead, as a search does, so what was found is in sight.
 */
fun LazyListScope.siteRows(
    items: List<Item>,
    openAll: Boolean,
    actions: RowActions,
    codes: Boolean,
    onSite: (String) -> Unit,
) {
    groupBySite(items).forEach { entry ->
        when (entry) {
            is SiteEntry.One -> item(key = entry.item.id) { HomeRow(entry.item, actions, codes) }
            is SiteEntry.Site -> {
                val shown = openAll
                item(key = "site:" + entry.site) {
                    SiteRow(entry.site, entry.logins, shown, enabled = !openAll) { onSite(entry.site) }
                }
                if (shown) {
                    items(entry.logins, key = { it.id }) { login ->
                        HomeRow(login, actions, codes, subtitle = siteLine(login, entry.site), nested = true)
                    }
                }
            }
        }
    }
}

/** A login's second line under its site: who it is for, and its own host when that is not the site itself. */
private fun siteLine(item: Item, site: String): String? {
    val host = item.urls.firstOrNull()?.let(::hostOf).orEmpty().lowercase()
    return listOfNotNull(item.subtitle.ifBlank { null }, host.takeIf { it.isNotEmpty() && it != site })
        .joinToString(" · ")
        .ifEmpty { null }
}

/** The row of a site with more than one login: its picture, its name, how many logins, and a chevron to its screen. */
@Composable
private fun SiteRow(site: String, logins: List<Item>, open: Boolean, enabled: Boolean, onToggle: () -> Unit) {
    val turn by animateFloatAsState(if (open) 90f else 0f, label = "site chevron")
    val name = siteName(site, logins)
    val count = pluralStringResource(R.plurals.home_site_accounts, logins.size, logins.size)
    val hint = stringResource(R.string.home_site_expand)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 3.dp)
            .glass(RoundedCornerShape(14.dp))
            .clickable(enabled = enabled, onClickLabel = hint, onClick = onToggle)
            .padding(horizontal = 10.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) {
            ItemBadge(logins[0], 40.dp)
        }
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (logins.any { it.favorite }) Icon(Icons.Outlined.Star, null, tint = FavoriteColor, modifier = Modifier.size(14.dp))
            }
            Text(
                if (name == site) count else "$site · $count",
                color = Palette.Mute,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute, modifier = Modifier.padding(end = 4.dp).rotate(turn))
    }
}
