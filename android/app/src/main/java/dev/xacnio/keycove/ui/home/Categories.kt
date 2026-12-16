package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.SectionLabel
import uniffi.keycove_mobile.Item

/**
 * What the home list shows, kept as a string so it survives rotation and restarts:
 * `all`, `fav`, `otp` (everything with a one-time code, as the desktop's Authenticator),
 * `kind:<kind>`, `tag:<tag>`.
 */
object Category {
    const val ALL = "all"
    const val FAVORITES = "fav"
    const val CODES = "otp"
    fun kind(kind: String) = "kind:$kind"
    fun tag(tag: String) = "tag:$tag"

    fun kindOf(category: String): String? = category.removePrefix("kind:").takeIf { category.startsWith("kind:") }
    fun tagOf(category: String): String? = category.removePrefix("tag:").takeIf { category.startsWith("tag:") }

    fun accepts(category: String, item: Item): Boolean = when {
        category == FAVORITES -> item.favorite
        category == CODES -> item.hasTotp
        category.startsWith("kind:") -> item.kind == kindOf(category)
        category.startsWith("tag:") -> tagOf(category).let { tag -> item.tags.any { it.equals(tag, ignoreCase = true) } }
        else -> true
    }

    /** The desktop's sidebar order: logins, codes, passkeys, cards, identities, notes, … */
    private val everyday = listOf("login", CODES, "passkey", "card", "identity", "note", "document", "other")

    /** Kinds and codes that have items, in sidebar order: everyday first, then the technical ones. */
    fun groups(all: List<Item>): Pair<List<String>, List<String>> {
        val present = all.map { it.kind }.toSet()
        val anyCodes = all.any { it.hasTotp }
        val first = everyday.filter { if (it == CODES) anyCodes else it in present && it != "authenticator" }
            .map { if (it == CODES) it else kind(it) }
        val technical = Kinds.all.filter { it.technical && it.kind in present }.map { kind(it.kind) }
        return first to technical
    }

    /** Tags in use, sorted as the library sorts them (case-insensitive, first spelling kept). */
    fun tags(all: List<Item>): List<String> {
        val seen = LinkedHashMap<String, String>()
        all.forEach { item -> item.tags.forEach { tag -> seen.putIfAbsent(tag.lowercase(), tag) } }
        return seen.values.sortedBy { it.lowercase() }
    }

    /** Whether the category still has a place: a kind or tag with no items falls back to All. */
    fun valid(category: String, all: List<Item>): Boolean = when {
        category == ALL || category == FAVORITES -> true
        category == CODES -> all.any { it.hasTotp }
        else -> all.any { accepts(category, it) }
    }

    /** Remembered across launches. */
    var saved: String
        get() = Session.prefs().getString("home_category", ALL) ?: ALL
        set(value) = Session.prefs().edit().putString("home_category", value).apply()

    var sort: String
        get() = Session.prefs().getString("home_sort", SORT_USED) ?: SORT_USED
        set(value) = Session.prefs().edit().putString("home_sort", value).apply()

    const val SORT_USED = "used"
    const val SORT_CHANGED = "changed"
    const val SORT_NAME = "name"
}

@Composable
fun categoryLabel(category: String): String = when {
    category == Category.FAVORITES -> stringResource(R.string.home_favorites)
    category == Category.CODES -> stringResource(R.string.home_authenticator)
    category.startsWith("kind:") -> Category.kindOf(category)!!.let { Kinds.of(it)?.plural ?: it }
    category.startsWith("tag:") -> "#" + Category.tagOf(category)
    else -> stringResource(R.string.home_all_items)
}

fun categoryIcon(category: String): ImageVector = when {
    category == Category.FAVORITES -> glyphIcon("Star")
    category == Category.CODES -> glyphIcon("Clock")
    category.startsWith("kind:") -> kindIcon(Category.kindOf(category)!!)
    category.startsWith("tag:") -> glyphIcon("Tag")
    else -> glyphIcon("Grid")
}

fun categoryColor(category: String): Color = when {
    category == Category.FAVORITES -> FavoriteColor
    category == Category.CODES -> kindColor("authenticator")
    category.startsWith("kind:") -> kindColor(Category.kindOf(category)!!)
    category.startsWith("tag:") -> Palette.Dim
    else -> Palette.AccentText
}

/** The protected section as home sees it. */
data class SectionInfo(val state: String, val lockedCount: Int)

/**
 * Every place in the vault, as the desktop's sidebar lists it: categories, technical kinds with
 * the protected section, tags, tools and the trash.
 */
@Composable
fun CategorySheet(
    all: List<Item>,
    current: String,
    section: SectionInfo,
    trashCount: Int,
    onPick: (String) -> Unit,
    onNavigate: (String) -> Unit,
    onClosed: () -> Unit,
) {
    BottomSheet(onClosed) { close ->
        val (everyday, technical) = Category.groups(all)
        val tags = Category.tags(all)
        fun count(category: String) = all.count { Category.accepts(category, it) }
        LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 24.dp),
        ) {
            item {
                Column(Modifier.navigationBarsPadding()) {
                    listOf(Category.ALL, Category.FAVORITES).forEach { category ->
                        SheetRow(categoryIcon(category), categoryColor(category), categoryLabel(category), count(category), category == current) {
                            onPick(category)
                            close()
                        }
                    }
                    if (everyday.isNotEmpty()) {
                        Heading(stringResource(R.string.home_categories))
                        everyday.forEach { category ->
                            SheetRow(categoryIcon(category), categoryColor(category), categoryLabel(category), count(category), category == current) {
                                onPick(category)
                                close()
                            }
                        }
                    }
                    if (technical.isNotEmpty() || section.state != "off") {
                        Heading(stringResource(R.string.home_technical))
                        if (section.state != "off") {
                            val locked = section.state == "locked"
                            SheetRow(
                                if (locked) glyphIcon("Lock") else Icons.Outlined.LockOpen,
                                if (locked) Palette.Warn else Palette.Success,
                                stringResource(R.string.home_protected_section),
                                if (locked) section.lockedCount else null,
                                false,
                                note = stringResource(if (locked) R.string.home_locked else R.string.home_unlocked),
                            ) {
                                onNavigate("section")
                                close()
                            }
                        }
                        technical.forEach { category ->
                            SheetRow(categoryIcon(category), categoryColor(category), categoryLabel(category), count(category), category == current) {
                                onPick(category)
                                close()
                            }
                        }
                    }
                    if (tags.isNotEmpty()) {
                        Heading(stringResource(R.string.home_tags))
                        tags.forEach { tag ->
                            val category = Category.tag(tag)
                            SheetRow(categoryIcon(category), categoryColor(category), tag, count(category), category.equals(current, ignoreCase = true)) {
                                onPick(category)
                                close()
                            }
                        }
                    }
                    Heading(stringResource(R.string.home_tools))
                    SheetRow(glyphIcon("Sparkle"), GeneratorColor, stringResource(R.string.home_generator), null, false) {
                        onNavigate("generator")
                        close()
                    }
                    SheetRow(glyphIcon("ShieldCheck"), Palette.Success, stringResource(R.string.home_audit), null, false) {
                        onNavigate("audit")
                        close()
                    }
                    SheetRow(glyphIcon("Trash"), Palette.Dim, stringResource(R.string.home_trash), trashCount, false) {
                        onNavigate("trash")
                        close()
                    }
                    SheetRow(Icons.Outlined.Settings, Palette.Dim, stringResource(R.string.settings), null, false) {
                        onNavigate("settings")
                        close()
                    }
                }
            }
        }
    }
}

@Composable
private fun Heading(text: String) {
    SectionLabel(text, Modifier.padding(start = 10.dp, top = 14.dp))
}

@Composable
private fun SheetRow(
    icon: ImageVector,
    color: Color,
    label: String,
    count: Int?,
    selected: Boolean,
    note: String? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(if (selected) Palette.Accent.copy(alpha = 0.16f) else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Icon(icon, null, tint = color, modifier = Modifier.size(20.dp))
        Text(
            label,
            style = MaterialTheme.typography.bodyLarge,
            color = if (selected) Palette.Text else Palette.Text.copy(alpha = 0.92f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (note != null) Text(note, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        if (count != null) {
            Text(count.toString(), color = if (selected) Palette.Dim else Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium)
        }
    }
}

/** One category in the chip row under the search. */
@Composable
fun CategoryChip(
    icon: ImageVector,
    color: Color,
    label: String,
    count: Int?,
    selected: Boolean,
    onClick: () -> Unit,
) {
    Row(
        Modifier
            .clip(CircleShape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.22f) else Palette.Field)
            .border(1.dp, if (selected) Palette.Accent.copy(alpha = 0.6f) else Palette.Line, CircleShape)
            .clickable(onClick = onClick)
            .padding(start = 11.dp, end = 13.dp, top = 7.dp, bottom = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(icon, null, tint = color, modifier = Modifier.size(16.dp))
        Text(label, color = if (selected) Palette.Text else Palette.Dim, style = MaterialTheme.typography.labelLarge, maxLines = 1)
        if (count != null) {
            Text(count.toString(), color = if (selected) Palette.AccentText else Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium)
        }
    }
}

/** "N technical items in the protected section · Unlock", under All while the section is locked. */
@Composable
fun LockedNote(count: Int, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp, vertical = 8.dp)
            .clip(RoundedCornerShape(12.dp))
            .border(1.dp, Palette.Line, RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(glyphIcon("Lock"), null, tint = Palette.Mute, modifier = Modifier.size(16.dp))
        Text(
            pluralStringResource(R.plurals.home_locked_note, count, count),
            color = Palette.Dim,
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.weight(1f),
        )
        Text(stringResource(R.string.home_unlock), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge)
    }
}

/** A small heading inside the list: a bank's name over its cards. */
@Composable
fun ListHeading(name: String, count: Int) {
    Row(
        Modifier.padding(start = 12.dp, top = 14.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(name, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        Text(count.toString(), color = Palette.Mute.copy(alpha = 0.6f), fontFamily = GeistMono, style = MaterialTheme.typography.labelSmall)
    }
}
