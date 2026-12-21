// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

/** Items for [filter], listed by the library off the main thread; the last result stays meanwhile. */
@Composable
fun rememberListed(filter: ListFilter?): List<Item> {
    val revision by Session.revision.collectAsState()
    // First result synchronously so the list doesn't flash empty.
    val shown = remember { mutableStateOf(filter?.let(::listed).orEmpty()) }
    LaunchedEffect(filter, revision) {
        shown.value = if (filter == null) emptyList() else Session.work { listed(filter) }
    }
    return shown.value
}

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

fun HomeCounts?.of(category: String): Int = this?.counts?.get(category)?.toInt() ?: 0
