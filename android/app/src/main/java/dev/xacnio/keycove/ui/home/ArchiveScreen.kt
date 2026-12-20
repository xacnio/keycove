package dev.xacnio.keycove.ui.home

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.FastScroller
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.GlassPill
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.TextLift
import dev.xacnio.keycove.ui.navigationBarRoom
import dev.xacnio.keycove.ui.rememberRowActions
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.ListFilter

/**
 * The archive: the items kept but left out of every list, search, autofill and the audit. Each
 * opens as usual; a long press offers Unarchive (and Select, to bring many back at once).
 */
@Composable
fun ArchiveScreen(onBack: () -> Unit, onOpen: (Item) -> Unit) {
    BackHandler(onBack = onBack)
    val snackbar = remember { SnackbarHostState() }
    // The archived items, by name, as the library lists them.
    val shown = rememberListed(ListFilter(Category.ARCHIVE, "", Category.SORT_NAME, "all", null))
    val selection = rememberSelection()
    val actions = rememberRowActions(onOpen, snackbar, selection)
    val haze = remember { HazeState() }
    val listState = rememberLazyListState()

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            SelectionTopBarSwap(selection, shown, archived = true) { Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                Text(stringResource(R.string.archive), style = MaterialTheme.typography.titleLarge)
                Spacer(Modifier.size(8.dp))
                Text(shown.size.toString(), color = Palette.Mute, fontFamily = GeistMono, style = MaterialTheme.typography.labelMedium)
            } }
            if (shown.isEmpty()) {
                Column(Modifier.fillMaxWidth().padding(top = 96.dp, start = 32.dp, end = 32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(
                        Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)).background(Palette.Accent.copy(alpha = 0.16f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Icons.Outlined.Archive, null, tint = Palette.AccentText)
                    }
                    Spacer(Modifier.height(14.dp))
                    Text(stringResource(R.string.archive_empty), style = MaterialTheme.typography.titleMedium.copy(shadow = TextLift))
                    Spacer(Modifier.height(4.dp))
                    Text(stringResource(R.string.archive_empty_text), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift))
                }
            } else {
                Box(Modifier.fillMaxSize()) {
                    LazyColumn(
                        Modifier.fillMaxSize().hazeSource(haze),
                        state = listState,
                        contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 24.dp),
                    ) {
                        item(key = "hint") {
                            Text(
                                stringResource(R.string.archive_banner),
                                color = Palette.Dim,
                                style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift),
                                modifier = Modifier.padding(start = 10.dp, end = 10.dp, bottom = 8.dp),
                            )
                        }
                        items(shown, key = { it.id }) { item -> HomeRow(item, actions, codes = false) }
                        item(key = "end") { Spacer(Modifier.navigationBarsPadding()) }
                    }
                    FastScroller(listState, bottomPadding = navigationBarRoom())
                    SnackbarHost(
                        snackbar,
                        Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 16.dp),
                    ) { data ->
                        // The same glass pill as the lists' Undo bar.
                        GlassPill(data.visuals.message, if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) haze else null) {
                            data.visuals.actionLabel?.let { label ->
                                TextButton(onClick = { data.performAction() }) {
                                    Text(label, color = Palette.AccentText, fontWeight = FontWeight.SemiBold)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
