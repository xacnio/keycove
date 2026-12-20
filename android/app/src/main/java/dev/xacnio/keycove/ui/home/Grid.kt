package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.sp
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
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.SectionLabel
import uniffi.keycove_mobile.TagNode
import uniffi.keycove_mobile.categoryOrder

/** One box in a grid: a plain icon, a label and, when it has one, a count. */
class Tile(
    val key: String,
    val icon: ImageVector,
    val label: String,
    val count: Int? = null,
    val selected: Boolean = false,
    val locked: Boolean = false,
    val onClick: () -> Unit,
)

private val TileShape = RoundedCornerShape(16.dp)

/**
 * The box itself; the home's categories, the category sheet and the kind pickers all use it.
 * Quiet on purpose: one tone for every icon, the accent only on the chosen box. Laid out from
 * the top left so a long label or a large system font wraps in place instead of pushing the
 * count out.
 */
@Composable
fun GridTile(tile: Tile, modifier: Modifier = Modifier) {
    val tint = if (tile.selected) Palette.AccentText else Palette.Dim
    Column(
        modifier
            .heightIn(min = 88.dp)
            .glass(TileShape, tint = if (tile.selected) Palette.Accent else null)
            .then(if (tile.selected) Modifier.border(1.dp, Palette.Accent.copy(alpha = 0.55f), TileShape) else Modifier)
            .clickable(onClick = tile.onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Icon(tile.icon, null, tint = tint, modifier = Modifier.size(22.dp))
            Spacer(Modifier.weight(1f))
            if (tile.locked) Icon(glyphIcon("Lock"), stringResource(R.string.home_locked), tint = Palette.Mute, modifier = Modifier.size(13.dp))
            if (tile.count != null) {
                Text(
                    tile.count.toString(),
                    color = if (tile.selected) Palette.AccentText else Palette.Mute,
                    fontFamily = GeistMono,
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(start = 4.dp),
                )
            }
        }
        Spacer(Modifier.weight(1f))
        TileLabel(tile.label)
    }
}

/**
 * A tile's label on up to two lines, never broken inside a word: when a word is wider than the
 * box (a long Turkish word under a large system font), the text steps down just enough to fit.
 */
@Composable
private fun TileLabel(label: String) {
    val base = MaterialTheme.typography.labelLarge.copy(color = Palette.Text)
    val measurer = rememberTextMeasurer()
    // Measured in the layout pass (a plain Layout, so the grid's equal-height rows can ask for
    // its intrinsic height), drawn from here.
    var laidOut by remember { mutableStateOf<TextLayoutResult?>(null) }
    Layout(
        modifier = Modifier
            .fillMaxWidth()
            .semantics { text = AnnotatedString(label) }
            .drawBehind { laidOut?.let { drawText(it) } },
    ) { _, constraints ->
        val words = label.split(' ').filter { it.isNotEmpty() }
        fun wordWidth(word: String, size: Float) =
            measurer.measure(word, base.copy(fontSize = size.sp), maxLines = 1, softWrap = false).size.width
        val width = if (constraints.hasBoundedWidth) constraints.maxWidth else words.maxOfOrNull { wordWidth(it, base.fontSize.value) } ?: 0
        var size = base.fontSize.value
        while (size > 9f && words.any { wordWidth(it, size) > width }) size -= 0.5f
        val result = measurer.measure(
            label,
            base.copy(fontSize = size.sp),
            overflow = TextOverflow.Ellipsis,
            maxLines = 2,
            constraints = Constraints(maxWidth = width),
        )
        laidOut = result
        layout(width, result.size.height) {}
    }
}

/** Three boxes a row; two when the system font is large, so labels keep their room. */
@Composable
fun tileColumns(): Int = if (LocalDensity.current.fontScale >= 1.2f) 2 else 3

/** Tiles in rows of [columns]; every box in a row is as tall as the tallest. Not lazy, to sit in any list. */
@Composable
fun TileGrid(tiles: List<Tile>, modifier: Modifier = Modifier, columns: Int = tileColumns()) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        tiles.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                row.forEach { tile -> GridTile(tile, Modifier.weight(1f).fillMaxHeight()) }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/** Compact tiles two a row (three on a wide screen); every tile in a row is as tall as the tallest. */
@Composable
fun CompactGrid(tiles: List<Tile>, modifier: Modifier = Modifier) {
    val columns = if (LocalConfiguration.current.screenWidthDp >= 600) 3 else 2
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { tile -> CompactTile(tile, Modifier.weight(1f).fillMaxHeight()) }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/**
 * A place in the vault as one short glass line: its icon, its name (two lines at most,
 * for a long name under a large system font) and its count.
 */
@Composable
fun CompactTile(tile: Tile, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(16.dp)
    Row(
        modifier
            .heightIn(min = 56.dp)
            .glass(shape, tint = if (tile.selected) Palette.Accent else null)
            .then(if (tile.selected) Modifier.border(1.dp, Palette.Accent.copy(alpha = 0.55f), shape) else Modifier)
            .clickable(onClick = tile.onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(tile.icon, null, tint = if (tile.selected) Palette.AccentText else Palette.Dim, modifier = Modifier.size(26.dp))
        // Never broken inside a word: a word too long for the tile steps the text down instead.
        Box(Modifier.weight(1f)) { TileLabel(tile.label) }
        if (tile.locked) Icon(glyphIcon("Lock"), stringResource(R.string.home_locked), tint = Palette.Dim, modifier = Modifier.size(13.dp))
        if (tile.count != null) {
            Text(
                tile.count.toString(),
                color = if (tile.selected) Palette.AccentText else Palette.Dim,
                fontFamily = GeistMono,
                style = MaterialTheme.typography.labelMedium,
            )
        }
    }
}

/**
 * The places in the vault as tiles, in the desktop's sidebar order: All, Favorites,
 * Authenticator, every kind with items, the protected section, the archive, the trash; then the
 * tags as a tree. [onPick] gets a category; the section, the archive and the trash go to [onNavigate].
 * [onOpenMoved] gets the category to show when the [selected] tag was renamed or deleted (by default [onPick]).
 */
@Composable
fun CategoryGrid(
    section: SectionInfo,
    trashCount: Int,
    onPick: (String) -> Unit,
    onNavigate: (String) -> Unit,
    selected: String? = null,
    onOpenMoved: ((String) -> Unit)? = null,
) {
    // The places that have items, in the order every device lists them, and their counts.
    val counts = rememberCounts()
    fun count(category: String) = counts.of(category)
    // The kinds the person hid (synced with the look) are left out, each on its own.
    fun shown(category: String) = Category.kindOf(category)?.let { !dev.xacnio.keycove.Look.kindHidden(it) } ?: true
    // "Hide empty categories" off: every kind in its place, with items or not.
    val hideEmpty = dev.xacnio.keycove.Look.hideEmptyKinds
    val every = remember { runCatching { categoryOrder() }.getOrNull() }
    val everyday = if (hideEmpty || every == null) counts?.everyday.orEmpty() else every.everyday
    val technical = if (hideEmpty || every == null) counts?.technical.orEmpty() else every.technical
    val archived = count(Category.ARCHIVE)
    val categories = buildList {
        add(Category.ALL)
        add(Category.FAVORITES)
        addAll(everyday.filter(::shown))
        addAll(technical.filter(::shown))
    }
    val tiles = categories.map { category ->
        Tile(category, categoryIcon(category, counts), categoryLabel(category), count(category), category == selected) { onPick(category) }
    } + listOfNotNull(
        if (section.state == "off") {
            null
        } else {
            val locked = section.state == "locked"
            Tile(
                "section",
                if (locked) glyphIcon("Lock") else Icons.Outlined.LockOpen,
                stringResource(R.string.home_protected),
                count = if (locked) section.lockedCount else null,
                locked = locked,
            ) { onNavigate("section") }
        },
        if (archived > 0) Tile("archive", Icons.Outlined.Archive, stringResource(R.string.archive), archived) { onNavigate("archive") } else null,
        if (trashCount > 0) Tile("trash", glyphIcon("Trash"), stringResource(R.string.home_trash), trashCount) { onNavigate("trash") } else null,
    )
    CompactGrid(tiles)
    // The tags section shows with no tags too, so the first one can be made here ("New tag").
    if (counts != null) TagsSection(counts.tags, selected, onPick, onOpenMoved ?: onPick)
}

/** The tags heading (with "New tag") and the tree under it; with no tags, a line to make the first. */
@Composable
private fun TagsSection(tags: List<TagNode>, selected: String?, onPick: (String) -> Unit, onOpenMoved: (String) -> Unit) {
    var making by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(top = 18.dp), verticalAlignment = Alignment.CenterVertically) {
        SectionLabel(stringResource(R.string.tags_section), Modifier.weight(1f))
        if (tags.isNotEmpty()) {
            Icon(
                Icons.Outlined.Add,
                stringResource(R.string.tag_new),
                tint = Palette.Dim,
                modifier = Modifier
                    .padding(bottom = 4.dp)
                    .size(30.dp)
                    .clip(CircleShape)
                    .clickable { making = true }
                    .padding(6.dp),
            )
        }
    }
    if (tags.isNotEmpty()) {
        TagTree(tags, selected, onPick, onOpenMoved)
    } else {
        NewTagRow { making = true }
    }
    // Made: its (empty) list opens, as a tap on it would.
    if (making) NewTagSheet(onClose = { making = false }) { path -> onPick(Category.tag(path)) }
}

/** The tags section with no tags yet: one quiet line to make the first. */
@Composable
private fun NewTagRow(onClick: () -> Unit) {
    val shape = RoundedCornerShape(16.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .glass(shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(Icons.Outlined.Add, null, tint = Palette.Dim, modifier = Modifier.size(18.dp))
        Text(stringResource(R.string.tag_new), color = Palette.Dim, style = MaterialTheme.typography.labelLarge)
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
