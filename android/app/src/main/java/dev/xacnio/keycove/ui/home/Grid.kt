package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.SectionLabel
import uniffi.keycove_mobile.Item

/** One box in a grid: a coloured glyph badge, a label and, when it has one, a count. */
class Tile(
    val key: String,
    val icon: ImageVector,
    val color: Color,
    val label: String,
    val count: Int? = null,
    val selected: Boolean = false,
    val locked: Boolean = false,
    val onClick: () -> Unit,
)

private val TileShape = RoundedCornerShape(18.dp)

/** The box itself; the home's categories, the category sheet and the kind pickers all use it. */
@Composable
fun GridTile(tile: Tile, modifier: Modifier = Modifier) {
    Column(
        modifier
            .heightIn(min = 104.dp)
            .clip(TileShape)
            .background(if (tile.selected) Palette.Accent.copy(alpha = 0.18f) else Palette.Surface.copy(alpha = 0.85f))
            .border(1.dp, if (tile.selected) Palette.Accent.copy(alpha = 0.6f) else Palette.Line, TileShape)
            .clickable(onClick = tile.onClick)
            .padding(top = 14.dp, bottom = 12.dp, start = 6.dp, end = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier.size(42.dp).clip(RoundedCornerShape(12.dp)).background(tile.color.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(tile.icon, null, tint = tile.color, modifier = Modifier.size(22.dp))
        }
        Text(
            tile.label,
            style = MaterialTheme.typography.labelLarge,
            color = Palette.Text,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (tile.count != null || tile.locked) {
            Spacer(Modifier.weight(1f))
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (tile.locked) Icon(glyphIcon("Lock"), stringResource(R.string.home_locked), tint = Palette.Warn, modifier = Modifier.size(12.dp))
                if (tile.count != null) {
                    Text(
                        tile.count.toString(),
                        color = if (tile.selected) Palette.AccentText else Palette.Mute,
                        fontFamily = GeistMono,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
    }
}

/** Tiles in rows of [columns]; every box in a row is as tall as the tallest. Not lazy, to sit in any list. */
@Composable
fun TileGrid(tiles: List<Tile>, modifier: Modifier = Modifier, columns: Int = 3) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        tiles.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                row.forEach { tile -> GridTile(tile, Modifier.weight(1f).fillMaxHeight()) }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/**
 * Every kind a new item can be, everyday ones first, then a "Technical" group. [first] leads
 * its group (the list being looked at), [selected] is marked (the editor's current kind).
 */
@Composable
fun KindGrid(onPick: (String) -> Unit, first: String? = null, selected: String? = null) {
    val addable = Kinds.all.filter { it.addable }
    val everyday = addable.filter { !it.technical }.sortedBy { if (it.kind == first) 0 else 1 }
    val technical = addable.filter { it.technical }.sortedBy { if (it.kind == first) 0 else 1 }
    fun tiles(kinds: List<uniffi.keycove_mobile.KindInfo>) = kinds.map { kind ->
        Tile(kind.kind, glyphIcon(kind.glyph), kindColor(kind.kind), kind.short.ifBlank { kind.name }, selected = kind.kind == selected) { onPick(kind.kind) }
    }
    TileGrid(tiles(everyday))
    if (technical.isNotEmpty()) {
        SectionLabel(stringResource(R.string.home_technical), Modifier.padding(top = 18.dp))
        TileGrid(tiles(technical))
    }
}

/**
 * The places in the vault as tiles, in the desktop's sidebar order: All, Favorites,
 * Authenticator, every kind with items, the protected section, the trash; then the tags as
 * small pills. [onPick] gets a category; the section and the trash go to [onNavigate].
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun CategoryGrid(
    all: List<Item>,
    section: SectionInfo,
    trashCount: Int,
    onPick: (String) -> Unit,
    onNavigate: (String) -> Unit,
    selected: String? = null,
) {
    val (everyday, technical) = Category.groups(all)
    val tags = Category.tags(all)
    fun count(category: String) = all.count { Category.accepts(category, it) }
    val categories = buildList {
        add(Category.ALL)
        add(Category.FAVORITES)
        if (Category.CODES in everyday) add(Category.CODES)
        addAll(everyday.filter { it != Category.CODES })
        addAll(technical)
    }
    val tiles = categories.map { category ->
        Tile(category, categoryIcon(category), categoryColor(category), categoryLabel(category), count(category), category == selected) { onPick(category) }
    } + listOfNotNull(
        if (section.state == "off") {
            null
        } else {
            val locked = section.state == "locked"
            Tile(
                "section",
                if (locked) glyphIcon("Lock") else Icons.Outlined.LockOpen,
                if (locked) Palette.Warn else Palette.Success,
                stringResource(R.string.home_protected),
                count = if (locked) section.lockedCount else null,
                locked = locked,
            ) { onNavigate("section") }
        },
        if (trashCount > 0) Tile("trash", glyphIcon("Trash"), Palette.Dim, stringResource(R.string.home_trash), trashCount) { onNavigate("trash") } else null,
    )
    TileGrid(tiles)
    if (tags.isNotEmpty()) {
        SectionLabel(stringResource(R.string.home_tags), Modifier.padding(top = 18.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            tags.forEach { tag ->
                val category = Category.tag(tag)
                TagTile(tag, count(category), category.equals(selected, ignoreCase = true)) { onPick(category) }
            }
        }
    }
}

/** A tag as a small pill, under the category tiles. */
@Composable
private fun TagTile(tag: String, count: Int, selected: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .heightIn(min = 40.dp)
            .clip(CircleShape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.2f) else Palette.Surface.copy(alpha = 0.85f))
            .border(1.dp, if (selected) Palette.Accent.copy(alpha = 0.6f) else Palette.Line, CircleShape)
            .clickable(onClick = onClick)
            .padding(start = 12.dp, end = 14.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(glyphIcon("Tag"), null, tint = Palette.Dim, modifier = Modifier.size(15.dp))
        Text(tag, color = Palette.Text, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(count.toString(), color = if (selected) Palette.AccentText else Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium)
    }
}

/** A sheet's title and a line under it. */
@Composable
fun SheetTitle(title: String, hint: String? = null) {
    Column(Modifier.fillMaxWidth().padding(start = 4.dp, bottom = 14.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        if (hint != null) Text(hint, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
    }
}
