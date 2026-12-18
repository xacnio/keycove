package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.layout.Column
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
import uniffi.keycove_mobile.Item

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
 */
@Composable
fun AddItemSheet(first: String?, onPick: (String) -> Unit, onClosed: () -> Unit) {
    BottomSheet(onClosed) { close ->
        SheetBody {
            SheetTitle(stringResource(R.string.home_new_item), stringResource(R.string.home_new_item_hint))
            KindGrid(onPick = { onPick(it); close() }, first = first, withFiles = true, hideTechnical = dev.xacnio.keycove.Look.hideTechnical)
        }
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
    all: List<Item>,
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
                all, section, trashCount,
                onPick = { onPick(it); close() },
                onNavigate = { onNavigate(it); close() },
                selected = current,
            )
        }
    }
}
