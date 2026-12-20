package dev.xacnio.keycove.ui.home

import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.DeleteForever
import androidx.compose.material.icons.outlined.RestoreFromTrash
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.ItemRow
import dev.xacnio.keycove.ui.FastScroller
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.navigationBarRoom
import dev.xacnio.keycove.ui.TextLift
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.rememberToast
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.deleteItem
import uniffi.keycove_mobile.emptyTrash
import uniffi.keycove_mobile.restoreItem
import uniffi.keycove_mobile.ListFilter
import uniffi.keycove_mobile.listItems

/** The trash: restore items, delete them for good, or empty it. */
/** The trash as read last, for the screen's first frame. */
private var lastTrash: List<Item> = emptyList()

/** The trash's category key in the library's lists. */
private const val TRASH = "trash"

@Composable
fun TrashScreen(onBack: () -> Unit, onOpen: (String) -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val toast = rememberToast(context)
    val live by Session.itemList.collectAsState()
    var version by remember { mutableIntStateOf(0) }
    // The live list changes whenever an item is trashed or restored anywhere; read the trash again then.
    // Off the main thread; what was read last shows meanwhile.
    val trashed by produceState(lastTrash, live, version) {
        value = Session.work {
            try {
                // The library's trash list and order (recently changed first), as every device lists it.
                listItems(ListFilter(TRASH, "", Category.SORT_CHANGED, "all", null))
            } catch (_: KeycoveException) {
                emptyList()
            }
        }
        lastTrash = value
    }
    // Item titles stay in memory only while the screen is open (not after a lock).
    androidx.compose.runtime.DisposableEffect(Unit) { onDispose { lastTrash = emptyList() } }
    var deleting by remember { mutableStateOf<Item?>(null) }
    var emptying by remember { mutableStateOf(false) }
    val restored = stringResource(R.string.home_restored)
    val deleted = stringResource(R.string.home_deleted_forever)

    fun act(block: () -> Unit, done: String) {
        try {
            block()
            if (done.isNotEmpty()) toast(done)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
        version++
        Session.reload()
    }

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                Text(stringResource(R.string.home_trash), style = MaterialTheme.typography.titleLarge)
                Spacer(Modifier.size(8.dp))
                Text(trashed.size.toString(), color = Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
                if (trashed.isNotEmpty()) {
                    QuietButton(stringResource(R.string.home_empty_trash), { emptying = true }, color = Palette.Danger)
                }
            }
            if (trashed.isEmpty()) {
                Column(Modifier.fillMaxWidth().padding(top = 96.dp, start = 32.dp, end = 32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(
                        Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)).background(Palette.Accent.copy(alpha = 0.16f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Icons.Outlined.Delete, null, tint = Palette.AccentText)
                    }
                    Spacer(Modifier.height(14.dp))
                    Text(stringResource(R.string.home_trash_empty), style = MaterialTheme.typography.titleMedium.copy(shadow = TextLift))
                    Spacer(Modifier.height(4.dp))
                    Text(stringResource(R.string.home_trash_empty_text), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift))
                }
            } else {
                val listState = androidx.compose.foundation.lazy.rememberLazyListState()
                Box(Modifier.fillMaxSize()) {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    state = listState,
                    contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 24.dp),
                ) {
                    item {
                        Text(
                            stringResource(R.string.home_trash_hint),
                            color = Palette.Dim,
                            style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift),
                            modifier = Modifier.padding(start = 10.dp, end = 10.dp, bottom = 8.dp),
                        )
                    }
                    items(trashed, key = { it.id }) { item ->
                        // Each on its own pane of glass, as home's rows are.
                        Box(Modifier.padding(vertical = 3.dp).glass(RoundedCornerShape(14.dp))) {
                            ItemRow(
                                item,
                                trailing = {
                                    Row(horizontalArrangement = Arrangement.spacedBy(0.dp)) {
                                        IconButton(onClick = { act({ restoreItem(item.id) }, restored) }) {
                                            Icon(Icons.Outlined.RestoreFromTrash, stringResource(R.string.home_restore), tint = Palette.AccentText)
                                        }
                                        IconButton(onClick = { deleting = item }) {
                                            Icon(Icons.Outlined.DeleteForever, stringResource(R.string.home_delete_forever), tint = Palette.Danger)
                                        }
                                    }
                                },
                                subtitle = stringResource(R.string.home_trashed_ago, ago(item.updatedAt)),
                            ) { onOpen(item.id) }
                        }
                    }
                    item { Spacer(Modifier.navigationBarsPadding()) }
                }
                FastScroller(listState, bottomPadding = navigationBarRoom())
                }
            }
        }
    }

    deleting?.let { item ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.home_delete_forever_q)) },
            text = { Text(stringResource(R.string.home_delete_forever_text, item.title.ifBlank { stringResource(R.string.untitled) })) },
            confirmButton = {
                QuietButton(stringResource(R.string.home_delete_forever), {
                    deleting = null
                    act({ deleteItem(item.id) }, deleted)
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { deleting = null }, color = Palette.Dim) },
        )
    }
    if (emptying) {
        val count = trashed.size
        AlertDialog(
            onDismissRequest = { emptying = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.home_empty_trash_q)) },
            text = { Text(pluralStringResource(R.plurals.home_empty_trash_text, count, count)) },
            confirmButton = {
                QuietButton(stringResource(R.string.home_empty_trash), {
                    emptying = false
                    // The library says how many went (a locked section's items stay).
                    var gone = 0
                    act({ gone = emptyTrash().toInt() }, "")
                    if (gone > 0) toast(context.resources.getQuantityString(R.plurals.home_trash_emptied, gone, gone))
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { emptying = false }, color = Palette.Dim) },
        )
    }
}

/** "5 minutes ago", "yesterday", in the phone's language. */
private fun ago(ms: Long): String =
    DateUtils.getRelativeTimeSpanString(ms, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString()
