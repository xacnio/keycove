package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Checklist
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.glass

/** A sheet's scrolling body, with room under the last row for the navigation bar. */
@Composable
private fun SheetBody(content: @Composable () -> Unit) {
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .navigationBarsPadding()
            .padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 28.dp),
    ) {
        content()
    }
}

/**
 * "New item": every kind that can be added, everyday ones first, then the technical ones.
 * [first] (the list being looked at) leads, so adding to the open category is one tap away.
 * In a tag's list ([onExisting]) "Choose existing" comes first: items already in the vault to
 * put the tag on.
 */
@Composable
fun AddItemSheet(first: String?, onPick: (String) -> Unit, onClosed: () -> Unit, onExisting: (() -> Unit)? = null) {
    BottomSheet(onClosed) { close ->
        SheetBody {
            if (onExisting != null) {
                ExistingRow {
                    close()
                    onExisting()
                }
                Spacer(Modifier.height(18.dp))
                SheetTitle(stringResource(R.string.tag_add_new_item), stringResource(R.string.home_new_item_hint))
            } else {
                SheetTitle(stringResource(R.string.home_new_item), stringResource(R.string.home_new_item_hint))
            }
            KindGrid(onPick = { onPick(it); close() }, first = first, withFiles = true, hiding = true)
        }
    }
}

/** "Choose existing": a pane of glass leading to the picker of the vault's items. */
@Composable
private fun ExistingRow(onClick: () -> Unit) {
    val shape = RoundedCornerShape(16.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .glass(shape)
            .clip(shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(
            Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(Palette.Accent.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Outlined.Checklist, null, tint = Palette.AccentText)
        }
        Text(stringResource(R.string.tag_add_choose_existing), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute)
    }
}

/** The editor's kind switcher: the same grid, the current kind marked. */
@Composable
fun KindSheet(selected: String, onPick: (String) -> Unit, onClosed: () -> Unit) {
    BottomSheet(onClosed) { close ->
        SheetBody {
            SheetTitle(stringResource(R.string.home_choose_kind), stringResource(R.string.home_choose_kind_hint))
            KindGrid(onPick = { onPick(it); close() }, selected = selected)
        }
    }
}

/** A list's title opens this: the home's category grid, to move to another without going back. */
@Composable
fun CategorySheet(
    current: String,
    section: SectionInfo,
    trashCount: Int,
    onPick: (String) -> Unit,
    onNavigate: (String) -> Unit,
    onClosed: () -> Unit,
) {
    BottomSheet(onClosed) { close ->
        SheetBody {
            SheetTitle(stringResource(R.string.home_categories))
            CategoryGrid(
                section, trashCount,
                onPick = { onPick(it); close() },
                onNavigate = { onNavigate(it); close() },
                selected = current,
                // The open tag renamed or deleted here: the list follows it, the sheet stays.
                onOpenMoved = onPick,
            )
        }
    }
}
