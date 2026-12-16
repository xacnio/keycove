package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.SectionLabel
import uniffi.keycove_mobile.KindInfo

/**
 * "New item": every kind that can be added, everyday ones first, then the technical ones.
 * [first] (the list being looked at) leads, so adding to the open category is one tap away.
 */
@Composable
fun AddItemSheet(first: String?, onPick: (String) -> Unit, onClosed: () -> Unit) {
    BottomSheet(onClosed) { close ->
        val addable = Kinds.all.filter { it.addable }
        val everyday = addable.filter { !it.technical }.sortedBy { if (it.kind == first) 0 else 1 }
        val technical = addable.filter { it.technical }.sortedBy { if (it.kind == first) 0 else 1 }
        LazyVerticalGrid(
            GridCells.Fixed(3),
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 32.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.padding(start = 4.dp, bottom = 4.dp)) {
                    Text(stringResource(R.string.home_new_item), style = MaterialTheme.typography.titleLarge)
                    Text(stringResource(R.string.home_new_item_hint), color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
                }
            }
            items(everyday, key = { it.kind }) { kind -> KindTile(kind) { onPick(kind.kind); close() } }
            if (technical.isNotEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) { SectionLabel(stringResource(R.string.home_technical), Modifier.padding(top = 8.dp)) }
                items(technical, key = { it.kind }) { kind -> KindTile(kind) { onPick(kind.kind); close() } }
            }
        }
    }
}

@Composable
private fun KindTile(kind: KindInfo, onClick: () -> Unit) {
    val color = kindColor(kind.kind)
    val shape = RoundedCornerShape(16.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Palette.Surface.copy(alpha = 0.85f))
            .border(1.dp, Palette.Line, shape)
            .clickable(onClick = onClick)
            .padding(vertical = 14.dp, horizontal = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier.size(42.dp).clip(RoundedCornerShape(12.dp)).background(color.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(glyphIcon(kind.glyph), null, tint = color, modifier = Modifier.size(22.dp))
        }
        Text(
            kind.short.ifBlank { kind.name },
            style = MaterialTheme.typography.labelLarge,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
