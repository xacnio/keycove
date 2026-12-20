package dev.xacnio.keycove.ui.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.DeleteForever
import androidx.compose.material.icons.outlined.DeleteSweep
import androidx.compose.material.icons.outlined.FolderDelete
import androidx.compose.material.icons.outlined.SyncDisabled
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.home.Kinds
import dev.xacnio.keycove.ui.home.kindIcon
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.deleteVault
import uniffi.keycove_mobile.emptyTrash
import uniffi.keycove_mobile.trashItems
import uniffi.keycove_mobile.trashedItems

/** What a confirmation on this page is about. */
private sealed interface Ask {
    data object PickCategory : Ask
    data class TrashCategory(val kind: String) : Ask
    data object EmptyTrash : Ask
    data object StopSync : Ask
    data object DeleteCloud : Ask
    data object RemoveVault : Ask
}

/**
 * Settings › Manage data: clearing out in bulk, every step asked first. A whole category to the
 * trash, the trash emptied, sync stopped (or this vault's copies deleted from the provider too),
 * and the vault removed from this phone.
 */
@Composable
internal fun ColumnScope.ManagePage(toast: (String) -> Unit) {
    val items by Session.itemList.collectAsState()
    val status by CloudSync.status.collectAsState()
    var version by remember { mutableIntStateOf(0) }
    val trashCount by produceState(0, items, version) {
        value = Session.work { runCatching { trashedItems().size }.getOrDefault(0) }
    }
    var ask by remember { mutableStateOf<Ask?>(null) }
    val provider = status.provider?.let { stringResource(it.label) }
    val failed: (KeycoveException) -> Unit = { toast(it.message.orEmpty()) }

    SettingsGroup(stringResource(R.string.manage_items)) {
        SettingRow(
            stringResource(R.string.manage_trash_category),
            icon = Icons.Outlined.FolderDelete,
            enabled = items.isNotEmpty(),
            onClick = { ask = Ask.PickCategory },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.manage_empty_trash),
            icon = Icons.Outlined.DeleteSweep,
            enabled = trashCount > 0,
            onClick = { ask = Ask.EmptyTrash },
        ) { Text(trashCount.toString(), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium) }
    }

    if (provider != null) {
        SettingsGroup(stringResource(R.string.manage_sync)) {
            SettingRow(stringResource(R.string.manage_stop_sync), icon = Icons.Outlined.SyncDisabled, onClick = { ask = Ask.StopSync }) { Chevron() }
            RowDivider()
            SettingRow(
                stringResource(R.string.manage_delete_cloud, provider),
                icon = Icons.Outlined.CloudOff,
                tint = Palette.Danger,
                titleColor = Palette.Danger,
                onClick = { ask = Ask.DeleteCloud },
            ) { Chevron() }
        }
    }

    DangerGroup(stringResource(R.string.manage_this_phone)) {
        SettingRow(
            stringResource(R.string.remove_vault),
            icon = Icons.Outlined.DeleteForever,
            tint = Palette.Danger,
            titleColor = Palette.Danger,
            onClick = { ask = Ask.RemoveVault },
        ) { Chevron() }
    }
    Note(stringResource(R.string.remove_vault_text))

    val close = { ask = null }
    when (val shown = ask) {
        null -> {}
        Ask.PickCategory -> CategoryPicker(items.groupingBy { it.kind }.eachCount(), close) { ask = Ask.TrashCategory(it) }
        is Ask.TrashCategory -> {
            val ids = items.filter { it.kind == shown.kind }.map { it.id }
            val name = Kinds.of(shown.kind)?.plural ?: shown.kind
            val moved = stringResource(R.string.manage_trashed)
            Confirm(
                stringResource(R.string.manage_trash_category_q, name),
                pluralStringResource(R.plurals.manage_trash_category_count, ids.size, ids.size),
                stringResource(R.string.manage_move),
                close,
            ) {
                try {
                    trashItems(ids)
                    toast(moved)
                } catch (error: KeycoveException) {
                    failed(error)
                }
                Session.reload()
                version++
            }
        }
        Ask.EmptyTrash -> Confirm(
            stringResource(R.string.home_empty_trash_q),
            pluralStringResource(R.plurals.home_empty_trash_text, trashCount, trashCount),
            stringResource(R.string.home_empty_trash),
            close,
        ) {
            try {
                emptyTrash()
            } catch (error: KeycoveException) {
                failed(error)
            }
            Session.reload()
            version++
        }
        Ask.StopSync -> Confirm(
            stringResource(R.string.manage_stop_sync_q),
            stringResource(R.string.manage_stop_sync_text, provider.orEmpty()),
            stringResource(R.string.manage_stop),
            close,
        ) { CloudSync.disconnect() }
        Ask.DeleteCloud -> {
            val deleted = stringResource(R.string.manage_cloud_deleted, provider.orEmpty())
            Confirm(
                stringResource(R.string.manage_delete_cloud_q, provider.orEmpty()),
                stringResource(R.string.manage_delete_cloud_text, provider.orEmpty()),
                stringResource(R.string.manage_delete),
                close,
            ) { CloudSync.removeCloudCopy { error -> toast(error ?: deleted) } }
        }
        Ask.RemoveVault -> Confirm(
            stringResource(R.string.remove_vault_q),
            stringResource(R.string.remove_vault_warning),
            stringResource(R.string.remove),
            close,
        ) {
            CloudSync.disconnect()
            deleteVault()
            Keys.clearAll()
            Session.refresh()
        }
    }
}

/** A question with a red button for the step and Cancel; [onConfirm] runs, then it closes. */
@Composable
private fun Confirm(title: String, text: String, action: String, onClose: () -> Unit, onConfirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = {
            QuietButton(action, {
                onConfirm()
                onClose()
            }, color = Palette.Danger)
        },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}

/** The kinds that have items, each with its count, to pick the one to move to the trash. */
@Composable
private fun CategoryPicker(counts: Map<String, Int>, onClose: () -> Unit, onPick: (String) -> Unit) {
    val kinds = Kinds.all.filter { (counts[it.kind] ?: 0) > 0 }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.manage_pick_category)) },
        text = {
            Column(Modifier.heightIn(max = 420.dp).verticalScroll(rememberScrollState())) {
                kinds.forEach { kind ->
                    SettingRow(kind.plural.ifBlank { kind.name }, icon = kindIcon(kind.kind), onClick = { onPick(kind.kind) }) {
                        Text((counts[kind.kind] ?: 0).toString(), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}
