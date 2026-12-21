package dev.xacnio.keycove.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Search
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.Biometric
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import uniffi.keycove_mobile.Item

/** The vault's lock screen first when it is locked, then [content]. */
@Composable
fun UnlockedOr(activity: FragmentActivity, subtitle: String?, compact: Boolean = false, content: @Composable () -> Unit) {
    val state by Session.state.collectAsState()
    when (state) {
        VaultState.Unlocked -> content()
        VaultState.None -> Centered(Modifier.fillMaxSize()) {
            Text(stringResource(R.string.no_vault_yet), style = MaterialTheme.typography.titleMedium)
        }
        VaultState.Locked -> UnlockScreen(
            biometricAvailable = remember { Biometric.canUnlock(activity) },
            onBiometric = { onFallback -> Biometric.unlock(activity, onUnlocked = {}, onFallback = onFallback) },
            subtitle = subtitle,
            compact = compact,
        )
    }
}

/**
 * Choosing a login to fill: the ones for this site or app first, then a search through all.
 * Shown inside a [BottomSheet]. [pickable] says which items are offered besides the matches
 * (logins; for a one-time code field, the items with a code).
 */
@Composable
fun PickerScreen(
    title: String,
    subtitle: String?,
    matches: List<Item>,
    onPick: (Item) -> Unit,
    onClose: () -> Unit,
    pickable: (Item) -> Boolean = { it.kind == "login" },
    initialQuery: String = "",
    /** A button under the list, e.g. "Add login for <app>" (prominent while nothing matches). */
    addLabel: String? = null,
    onAdd: (() -> Unit)? = null,
) {
    BackHandler(onBack = onClose)
    val all by Session.itemList.collectAsState()
    var query by remember { mutableStateOf(initialQuery) }
    val logins = remember(all) { all.filter(pickable) }
    // The library's search over the offered items, in one call per keystroke, off the main thread.
    val found by androidx.compose.runtime.produceState(emptyList<Item>(), logins, query) {
        if (query.isBlank()) {
            value = emptyList()
            return@produceState
        }
        val ids = Session.work { runCatching { uniffi.keycove_mobile.filterItems(logins.map { it.id }, query) }.getOrDefault(emptyList()) }
        val byId = logins.associateBy { it.id }
        value = ids.mapNotNull { byId[it] }
    }
    Column(Modifier.fillMaxSize().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Logo(30)
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                if (!subtitle.isNullOrBlank()) Text(subtitle, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
            IconButton(onClick = onClose) { Icon(Icons.Outlined.Close, stringResource(R.string.close), tint = Palette.Dim) }
        }
        SearchBar(query, { query = it }, Modifier.padding(16.dp), hint = stringResource(R.string.search_logins))
        val listState = androidx.compose.foundation.lazy.rememberLazyListState()
        Box(Modifier.weight(1f)) {
        LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp)) {
            if (query.isBlank()) {
                if (matches.isNotEmpty()) {
                    item { SectionLabel(stringResource(R.string.suggested), Modifier.padding(start = 8.dp)) }
                    items(matches, key = { "m" + it.id }) { PickerRow(it, onPick) }
                } else {
                    item {
                        Text(
                            stringResource(R.string.no_match_here),
                            color = Palette.Mute,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.padding(12.dp),
                        )
                    }
                }
                val rest = logins.filter { login -> matches.none { it.id == login.id } }
                if (rest.isNotEmpty()) {
                    item { SectionLabel(stringResource(R.string.all_logins), Modifier.padding(start = 8.dp, top = 12.dp)) }
                    items(rest, key = { "a" + it.id }) { PickerRow(it, onPick) }
                }
            } else {
                items(found, key = { it.id }) { PickerRow(it, onPick) }
                if (found.isEmpty()) {
                    item {
                        Column(Modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(stringResource(R.string.no_results), style = MaterialTheme.typography.titleSmall)
                        }
                    }
                }
            }
        }
        FastScroller(listState)
        }
        if (addLabel != null && onAdd != null) {
            Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                if (matches.isEmpty()) {
                    PrimaryButton(addLabel, onAdd, Modifier.fillMaxWidth())
                } else {
                    QuietButton(addLabel, onAdd, Modifier.fillMaxWidth())
                }
            }
        }
    }
}

/** A login in the picker, on its own pane of glass so it reads over any wallpaper. */
@Composable
private fun PickerRow(item: Item, onPick: (Item) -> Unit) {
    Box(
        Modifier
            .padding(vertical = 3.dp)
            .glass(androidx.compose.foundation.shape.RoundedCornerShape(14.dp)),
    ) {
        ItemRow(item) { onPick(item) }
    }
}
