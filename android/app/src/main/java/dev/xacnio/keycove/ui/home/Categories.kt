// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.TextLift
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.HomeCounts

/**
 * Home list selector, stored as a string to survive restarts: `all`, `fav`, `otp`, `kind:<kind>`,
 * `tag:<path>` (includes subtags, e.g. `Work/Servers`), `archive`.
 */
object Category {
    const val ALL = "all"
    const val FAVORITES = "fav"
    const val CODES = "otp"
    const val ARCHIVE = "archive"
    fun kind(kind: String) = "kind:$kind"
    fun tag(tag: String) = "tag:$tag"

    fun kindOf(category: String): String? = category.removePrefix("kind:").takeIf { category.startsWith("kind:") }
    fun tagOf(category: String): String? = category.removePrefix("tag:").takeIf { category.startsWith("tag:") }

    var sort: String
        get() = Session.prefs().getString("home_sort", SORT_USED) ?: SORT_USED
        set(value) = Session.prefs().edit().putString("home_sort", value).apply()

    const val SORT_USED = "used"
    const val SORT_CHANGED = "changed"
    const val SORT_NAME = "name"
    /** The library's `custom` order; only Favorites and tags keep one. */
    const val SORT_CUSTOM = "custom"

    /** Per-list sort for lists with their own order, by [listKey]; cleared on lock. */
    val listSorts = mutableStateMapOf<String, String>()

    fun listKey(category: String): String = category.lowercase()
}

@Composable
fun categoryLabel(category: String): String = when {
    category == Category.FAVORITES -> stringResource(R.string.home_favorites)
    category == Category.CODES -> stringResource(R.string.home_authenticator)
    category.startsWith("kind:") -> Category.kindOf(category)!!.let { Kinds.of(it)?.plural ?: it }
    category.startsWith("tag:") -> "#" + Category.tagOf(category)
    else -> stringResource(R.string.home_all_items)
}

fun categoryIcon(category: String, counts: HomeCounts?): ImageVector {
    val tag = Category.tagOf(category) ?: return categoryIcon(category)
    return tagGlyph(counts?.tags?.firstOrNull { it.path.equals(tag, ignoreCase = true) }?.icon)
}

fun categoryTint(category: String, counts: HomeCounts?): Color? {
    val tag = Category.tagOf(category) ?: return null
    return tagTint(counts?.tags?.firstOrNull { it.path.equals(tag, ignoreCase = true) }?.color)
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

data class SectionInfo(val state: String, val lockedCount: Int)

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

@Composable
fun ListHeading(name: String, count: Int) {
    Row(
        Modifier.padding(start = 12.dp, top = 14.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(name, color = Palette.Dim, style = MaterialTheme.typography.labelMedium.copy(shadow = TextLift))
        Text(count.toString(), color = Palette.Dim.copy(alpha = 0.7f), fontFamily = GeistMono, style = MaterialTheme.typography.labelSmall.copy(shadow = TextLift))
    }
}
