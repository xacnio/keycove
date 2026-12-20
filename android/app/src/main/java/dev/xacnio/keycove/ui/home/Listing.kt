package dev.xacnio.keycove.ui.home

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import dev.xacnio.keycove.Session
import uniffi.keycove_mobile.HomeCounts
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.ListFilter
import uniffi.keycove_mobile.homeCounts
import uniffi.keycove_mobile.listItems

private fun listed(filter: ListFilter): List<Item> = try {
    listItems(filter)
} catch (_: KeycoveException) {
    emptyList()
}

/**
 * The items a list shows, as the library lists them (the same search, categories and order on
 * every device). Read off the main thread whenever [filter] changes (every keystroke) or the
 * vault's items do; the last answer stays on screen meanwhile. A null [filter] lists nothing.
 */
@Composable
fun rememberListed(filter: ListFilter?): List<Item> {
    val revision by Session.revision.collectAsState()
    // The first answer at once, so a list opens filled rather than empty for a frame.
    val shown = remember { mutableStateOf(filter?.let(::listed).orEmpty()) }
    LaunchedEffect(filter, revision) {
        shown.value = if (filter == null) emptyList() else Session.work { listed(filter) }
    }
    return shown.value
}

/** How many items each place of home holds, which places have items, and the tag tree. */
@Composable
fun rememberCounts(): HomeCounts? {
    val revision by Session.revision.collectAsState()
    return remember(revision) {
        try {
            homeCounts()
        } catch (_: KeycoveException) {
            null
        }
    }
}

/** A category's count in [counts] (0 when it has none or they could not be read). */
fun HomeCounts?.of(category: String): Int = this?.counts?.get(category)?.toInt() ?: 0
