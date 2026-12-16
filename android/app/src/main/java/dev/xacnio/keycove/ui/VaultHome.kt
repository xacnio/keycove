package dev.xacnio.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.VerifiedUser
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import uniffi.keycove_mobile.Item

private enum class Filter(val label: Int) {
    All(R.string.filter_all),
    Favorites(R.string.filter_favorites),
    Logins(R.string.filter_logins),
    Codes(R.string.filter_codes),
    Cards(R.string.filter_cards),
    Notes(R.string.filter_notes),
    Other(R.string.filter_other),
}

private fun Filter.accepts(item: Item) = when (this) {
    Filter.All -> true
    Filter.Favorites -> item.favorite
    Filter.Logins -> item.kind == "login"
    Filter.Codes -> item.hasTotp || item.kind == "authenticator"
    Filter.Cards -> item.kind == "card" || item.kind == "identity"
    Filter.Notes -> item.kind == "note"
    Filter.Other -> item.kind !in setOf("login", "card", "identity", "note", "authenticator")
}

/** Whether the item fits a search: title, subtitle, sites and apps. */
fun Item.fits(query: String): Boolean {
    val words = query.trim().lowercase().split(' ').filter { it.isNotEmpty() }
    if (words.isEmpty()) return true
    val haystack = buildString {
        append(title.lowercase()).append(' ').append(subtitle.lowercase())
        urls.forEach { append(' ').append(it.lowercase()) }
        packages.forEach { append(' ').append(it.lowercase()) }
    }
    return words.all { it in haystack }
}

@Composable
fun VaultHome(
    autofillOn: Boolean,
    onOpen: (Item) -> Unit,
    onAdd: () -> Unit,
    onSettings: () -> Unit,
) {
    val all by Session.itemList.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    var filter by rememberSaveable { mutableStateOf(Filter.All) }
    val shown = remember(all, query, filter) { all.filter { filter.accepts(it) && it.fits(query) } }
    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Logo(30)
                Spacer(Modifier.size(10.dp))
                Text("Keycove", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                IconButton(onClick = { Session.lock() }) {
                    Icon(Icons.Outlined.Lock, contentDescription = stringResource(R.string.lock), tint = Palette.Dim)
                }
                IconButton(onClick = onSettings) {
                    Icon(Icons.Outlined.Settings, contentDescription = stringResource(R.string.settings), tint = Palette.Dim)
                }
            }
            SearchBar(query, { query = it }, Modifier.padding(horizontal = 16.dp, vertical = 10.dp))
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Filter.entries.forEach { option ->
                    val count = all.count { option.accepts(it) }
                    if (option == Filter.All || count > 0) {
                        Chip(stringResource(option.label), count, option == filter) { filter = option }
                    }
                }
            }
            Box(Modifier.weight(1f)) {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 12.dp, bottom = 96.dp),
                ) {
                    if (!autofillOn && query.isEmpty()) {
                        item { AutofillBanner(onSettings) }
                    }
                    items(shown, key = { it.id }) { item -> ItemRow(item) { onOpen(item) } }
                    if (shown.isEmpty()) {
                        item { EmptyList(all.isEmpty(), query.isNotEmpty()) }
                    }
                }
                FloatingActionButton(
                    onClick = onAdd,
                    containerColor = Palette.Accent,
                    contentColor = Color.White,
                    shape = RoundedCornerShape(18.dp),
                    modifier = Modifier.align(Alignment.BottomEnd).navigationBarsPadding().padding(20.dp),
                ) {
                    Icon(Icons.Outlined.Add, contentDescription = stringResource(R.string.new_login))
                }
            }
        }
    }
}

@Composable
private fun SearchBar(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier) {
    TextField(
        value = query,
        onValueChange = onChange,
        modifier = modifier.fillMaxWidth().border(1.dp, Palette.Line, FieldShape),
        placeholder = { Text(stringResource(R.string.search_hint), color = Palette.Mute) },
        leadingIcon = { Icon(Icons.Outlined.Search, null, tint = Palette.Mute) },
        trailingIcon = if (query.isNotEmpty()) {
            { IconButton(onClick = { onChange("") }) { Icon(Icons.Outlined.Close, stringResource(R.string.clear), tint = Palette.Dim) } }
        } else {
            null
        },
        singleLine = true,
        shape = FieldShape,
        colors = TextFieldDefaults.colors(
            focusedContainerColor = Palette.Field,
            unfocusedContainerColor = Palette.Field,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
            cursorColor = Palette.Accent,
        ),
    )
}

@Composable
private fun Chip(label: String, count: Int, selected: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .clip(CircleShape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.22f) else Palette.Field)
            .border(1.dp, if (selected) Palette.Accent.copy(alpha = 0.6f) else Palette.Line, CircleShape)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(label, color = if (selected) Palette.Text else Palette.Dim, style = MaterialTheme.typography.labelLarge)
        Text(count.toString(), color = if (selected) Palette.AccentText else Palette.Mute, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
fun ItemRow(item: Item, trailing: @Composable (() -> Unit)? = null, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        ItemTile(item.title, item.kind)
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    item.title.ifBlank { stringResource(R.string.untitled) },
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (item.favorite) Icon(Icons.Outlined.Star, null, tint = Palette.Warn, modifier = Modifier.size(14.dp))
                if (item.hasTotp) Icon(Icons.Outlined.VerifiedUser, null, tint = Palette.Success, modifier = Modifier.size(14.dp))
            }
            val second = item.subtitle.ifBlank { item.urls.firstOrNull()?.let(::hostOf).orEmpty() }
            if (second.isNotEmpty()) {
                Text(second, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing?.invoke()
    }
}

fun hostOf(url: String): String =
    url.substringAfter("://").substringBefore('/').substringBefore('?').removePrefix("www.")

@Composable
private fun AutofillBanner(onSettings: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(bottom = 12.dp)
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
private fun EmptyList(vaultEmpty: Boolean, searching: Boolean) {
    Column(
        Modifier.fillMaxWidth().padding(top = 80.dp),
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
            stringResource(if (searching) R.string.try_another_word else R.string.add_with_plus),
            color = Palette.Mute,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}
