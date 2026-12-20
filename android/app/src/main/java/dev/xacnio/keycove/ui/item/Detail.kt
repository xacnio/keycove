package dev.xacnio.keycove.ui.item

import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Alarm
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.CheckBox
import androidx.compose.material.icons.outlined.CheckBoxOutlineBlank
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.DeleteForever
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.Flip
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Mail
import androidx.compose.material.icons.outlined.Phone
import androidx.compose.material.icons.outlined.Restore
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Unarchive
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material.icons.outlined.Visibility
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.CountdownRing
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.StrengthBar
import dev.xacnio.keycove.ui.rememberToast
import androidx.compose.ui.input.pointer.pointerInput
import kotlinx.coroutines.delay
import kotlin.math.sign
import kotlin.math.abs
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.BackupCodeInfo
import uniffi.keycove_mobile.CertificateInfo
import uniffi.keycove_mobile.Field
import uniffi.keycove_mobile.ItemFull
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.RenewalInfo
import uniffi.keycove_mobile.markRenewed
import uniffi.keycove_mobile.setItemsArchived
import uniffi.keycove_mobile.TotpCode
import uniffi.keycove_mobile.deleteItem
import uniffi.keycove_mobile.kindInfo
import uniffi.keycove_mobile.platforms
import uniffi.keycove_mobile.restoreItem
import uniffi.keycove_mobile.setBackupCodeUsed
import uniffi.keycove_mobile.setFavorite
import uniffi.keycove_mobile.totpCode
import uniffi.keycove_mobile.trashItem
import uniffi.keycove_mobile.groupCode
import uniffi.keycove_mobile.passwordRating

/** What the rows share: what is shown, copying, saving to a file. */
private class RowActions(
    val revealed: (String) -> Boolean,
    val toggle: (String) -> Unit,
    val copy: (label: String, value: String, secret: Boolean) -> Unit,
    val saveFile: (name: String, text: String) -> Unit,
    val open: (Intent) -> Unit,
)

@Composable
internal fun ItemDetail(id: String, onBack: () -> Unit, onEdit: () -> Unit, onTag: (String) -> Unit = {}) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    var full by remember(id) { mutableStateOf<ItemFull?>(null) }
    var failure by remember(id) { mutableStateOf<String?>(null) }
    var confirmTrash by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val revealed = remember(id) { mutableStateListOf<String>() }
    // A revealed value hides itself again after the set time, counted from the last reveal.
    LaunchedEffect(revealed.size, revealed.lastOrNull()) {
        if (revealed.isNotEmpty()) {
            kotlinx.coroutines.delay(Session.revealSeconds * 1000L)
            revealed.clear()
        }
    }
    LaunchedEffect(id, version) {
        try {
            full = Session.work { uniffi.keycove_mobile.itemFull(id) }
            failure = null
        } catch (error: KeycoveException) {
            failure = error.message ?: context.getString(R.string.itm_cant_open)
        }
    }
    // Save-to-file: the text waits here while the person picks where.
    var pendingFile by remember { mutableStateOf<String?>(null) }
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        val text = pendingFile
        pendingFile = null
        if (uri == null || text == null) return@rememberLauncherForActivityResult
        scope.launch {
            try {
                Session.work { context.contentResolver.openOutputStream(uri, "wt")?.use { it.write(text.toByteArray()) } }
                toast(context.getString(R.string.itm_saved_file))
            } catch (error: Exception) {
                toast(context.getString(R.string.itm_save_failed, error.message.orEmpty()))
            }
        }
    }
    val actions = RowActions(
        revealed = { it in revealed },
        toggle = { key -> if (key in revealed) revealed.remove(key) else revealed.add(key) },
        // Every copy of a value counts as use; only secrets leave the clipboard again by themselves.
        copy = { label, value, secret ->
            Clipboard.copy(context, label, value, secret)
            Session.recordUse(id)
        },
        saveFile = { name, text ->
            pendingFile = text
            saver.launch(name)
        },
        open = { context.launch(it) },
    )
    val files = rememberFileActions(id) { version++ }
    val current = full
    val archivedText = stringResource(R.string.archived_toast)
    val unarchivedText = stringResource(R.string.unarchived_toast)
    // In or out of the archive, staying on the item (an archived one shows its banner).
    fun archive(on: Boolean) {
        try {
            setItemsArchived(listOf(id), on)
            Session.reload()
            version++
            toast(if (on) archivedText else unarchivedText)
        } catch (error: KeycoveException) {
            toast(error.message.orEmpty())
        }
    }
    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            ItemTopBar(onBack) {
                if (current != null && !current.item.trashed) {
                    val favorite = current.item.favorite
                    IconButton(onClick = files.add) {
                        Icon(Icons.Outlined.AttachFile, stringResource(R.string.itm_add_file), tint = Palette.Dim)
                    }
                    IconButton(onClick = {
                        runCatching { setFavorite(id, !favorite) }
                        Session.reload()
                        version++
                    }) {
                        Icon(
                            if (favorite) Icons.Outlined.Star else Icons.Outlined.StarOutline,
                            stringResource(R.string.favorite),
                            tint = if (favorite) Palette.Warn else Palette.Dim,
                        )
                    }
                    val archived = current.item.archived
                    IconButton(onClick = { archive(!archived) }) {
                        Icon(
                            if (archived) Icons.Outlined.Unarchive else Icons.Outlined.Archive,
                            stringResource(if (archived) R.string.unarchive_action else R.string.archive_action),
                            tint = Palette.Dim,
                        )
                    }
                    IconButton(onClick = { confirmTrash = true }) {
                        Icon(Icons.Outlined.Delete, stringResource(R.string.move_to_trash), tint = Palette.Dim)
                    }
                    // Passkeys and documents can be looked at but not changed here (the library's `editable`).
                    if (kindInfo(current.item.kind)?.editable != false) {
                        IconButton(onClick = onEdit) { Icon(Icons.Outlined.Edit, stringResource(R.string.edit), tint = Palette.AccentText) }
                    }
                }
                if (current != null && current.item.trashed) {
                    IconButton(onClick = {
                        runCatching { restoreItem(id) }
                        Session.reload()
                        version++
                    }) { Icon(Icons.Outlined.Restore, stringResource(R.string.itm_restore), tint = Palette.AccentText) }
                    IconButton(onClick = { confirmDelete = true }) {
                        Icon(Icons.Outlined.DeleteForever, stringResource(R.string.itm_delete_forever), tint = Palette.Danger)
                    }
                }
            }
            when {
                current != null -> DetailBody(
                    id, current, actions, files,
                    onChanged = { version++ },
                    onLinked = { trashed -> if (trashed) onBack() else version++ },
                    onTag = onTag,
                    onUnarchive = { archive(false) },
                )
                failure != null -> Column(
                    Modifier.fillMaxSize().padding(32.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Icon(Icons.Outlined.Lock, null, tint = Palette.Mute, modifier = Modifier.size(36.dp))
                    Spacer(Modifier.height(12.dp))
                    Text(failure.orEmpty(), color = Palette.Dim, style = MaterialTheme.typography.bodyLarge)
                }
                else -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(color = Palette.Accent)
                }
            }
        }
    }
    if (confirmTrash && current != null) {
        AlertDialog(
            onDismissRequest = { confirmTrash = false },
            title = { Text(stringResource(R.string.move_to_trash_q)) },
            text = { Text(stringResource(R.string.move_to_trash_text, current.item.title)) },
            confirmButton = {
                QuietButton(stringResource(R.string.move_to_trash), {
                    confirmTrash = false
                    try {
                        trashItem(id)
                        Session.reload()
                        onBack()
                    } catch (error: KeycoveException) {
                        toast(error.message.orEmpty())
                    }
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { confirmTrash = false }, color = Palette.Dim) },
            containerColor = Palette.Surface,
        )
    }
    if (confirmDelete && current != null) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text(stringResource(R.string.itm_delete_forever_q)) },
            text = { Text(stringResource(R.string.itm_delete_forever_text, current.item.title)) },
            confirmButton = {
                QuietButton(stringResource(R.string.itm_delete_forever), {
                    confirmDelete = false
                    try {
                        deleteItem(id)
                        Session.reload()
                        onBack()
                    } catch (error: KeycoveException) {
                        toast(error.message.orEmpty())
                    }
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { confirmDelete = false }, color = Palette.Dim) },
            containerColor = Palette.Surface,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DetailBody(
    id: String,
    full: ItemFull,
    actions: RowActions,
    files: FileActions,
    onChanged: () -> Unit,
    onLinked: (trashed: Boolean) -> Unit,
    onTag: (String) -> Unit,
    onUnarchive: () -> Unit,
) {
    val item = full.item
    val kind = remember(item.kind) { kindInfo(item.kind) }
    val showsCard = item.kind == "card"
    val rows = full.rows.filterNot { showsCard && it.key.startsWith("card.") }
    // The library's panels, in view order: values (then the code, backup codes, history) and own
    // fields share the first, addresses (then app links) and notes the second.
    val values = rows.filter { it.panel == "values" }
    val custom = rows.filter { it.panel == "fields" }
    val urls = rows.filter { it.panel == "addresses" }
    val notes = rows.filter { it.panel == "notes" }
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .navigationBarsPadding()
            .padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            // The site's icon when it has one, as the list shows it.
            dev.xacnio.keycove.ui.home.ItemBadge(item, 52.dp)
            Column(Modifier.weight(1f)) {
                Text(item.title.ifBlank { stringResource(R.string.untitled) }, style = MaterialTheme.typography.headlineSmall)
                val line = if (item.kind == "authenticator" && item.subtitle.isNotBlank()) "${kind?.name.orEmpty()} · ${item.subtitle}" else kind?.name.orEmpty()
                Text(line, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
            }
        }
        if (item.archived && !item.trashed) ArchivedBanner(onUnarchive)
        if (item.tags.isNotEmpty()) {
            // A tap on a tag opens its list (the tags under it included); the lists leave archived items out.
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                item.tags.forEach { tag ->
                    Box(Modifier.clip(RoundedCornerShape(8.dp)).clickable(enabled = !item.trashed && !item.archived) { onTag(tag) }) {
                        StatusChip("#$tag", Palette.Dim)
                    }
                }
            }
        }
        if (showsCard) CardSection(full, actions)
        val certificate = full.certificate
        val groupOne = values.isNotEmpty() || custom.isNotEmpty() || item.hasTotp || full.backupCodes.isNotEmpty() ||
            full.passwordHistory.isNotEmpty() || (certificate != null && certificate.error == null)
        if (groupOne) {
            val parts = mutableListOf<@Composable () -> Unit>()
            if (certificate != null && certificate.error == null) parts += { CertificateStatus(certificate) }
            values.forEach { field -> parts += { DetailRow(field, full, actions) } }
            if (item.hasTotp) parts += { TotpRow(id, actions) }
            if (full.backupCodes.isNotEmpty()) parts += { BackupCodesRow(id, full.backupCodes, actions, onChanged) }
            if (full.passwordHistory.isNotEmpty()) parts += { PasswordHistoryRow(full, actions) }
            custom.forEach { field -> parts += { DetailRow(field, full, actions) } }
            RowsPanel(parts)
        }
        val apps = full.input.apps
        if (urls.isNotEmpty() || apps.isNotEmpty() || notes.isNotEmpty()) {
            val parts = mutableListOf<@Composable () -> Unit>()
            urls.forEach { field -> parts += { DetailRow(field, full, actions) } }
            if (apps.isNotEmpty()) parts += { AppsRow(full) }
            notes.forEach { field -> parts += { DetailRow(field, full, actions) } }
            RowsPanel(parts)
        }
        full.renewal?.takeIf { !item.trashed }?.let { renewal -> RenewalPanel(id, renewal, onChanged) }
        LinkPanel(item, onLinked)
        if (full.files.isNotEmpty()) FilesPanel(full.files, item.trashed, files, itemId = id, previewOf = id.takeIf { item.kind == "document" })
        Row(
            Modifier.padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(Icons.Outlined.History, null, tint = Palette.Mute, modifier = Modifier.size(14.dp))
            var line = pluralStringResource(R.plurals.itm_versions, full.revision.toInt(), relativeTime(item.updatedAt), full.revision.toInt())
            if (item.kind == "login" && !item.autofill) line += " · " + stringResource(R.string.itm_autofill_off)
            Text(line, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        }
        Spacer(Modifier.height(24.dp))
    }
}

/** Over an archived item: why it is out of sight, and the way back. */
@Composable
private fun ArchivedBanner(onUnarchive: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Palette.Accent.copy(alpha = 0.10f))
            .border(1.dp, Palette.Accent.copy(alpha = 0.35f), shape)
            .padding(start = 14.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(Icons.Outlined.Archive, null, tint = Palette.AccentText, modifier = Modifier.size(18.dp))
        Text(stringResource(R.string.archive_banner), color = Palette.Text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        QuietButton(stringResource(R.string.unarchive_action), onUnarchive)
    }
}

/**
 * The renewal reminder: when it is due (in the warn colour within a week, the danger colour once
 * due), how often it asks, and Mark renewed, which starts the count again from today.
 */
@Composable
private fun RenewalPanel(id: String, renewal: RenewalInfo, onChanged: () -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val marked = stringResource(R.string.renewal_marked)
    val days = renewal.daysLeft.toInt()
    val color = when (renewal.state) {
        "due" -> Palette.Danger
        "soon" -> Palette.Warn
        else -> Palette.Text
    }
    val line = when {
        days > 0 -> stringResource(R.string.renewal_in, days)
        days == 0 -> stringResource(R.string.renewal_due)
        else -> stringResource(R.string.renewal_late, -days)
    }
    Panel {
        RowShell(
            stringResource(R.string.renewal),
            null,
            buttons = {
                QuietButton(stringResource(R.string.renewal_mark), {
                    try {
                        markRenewed(id)
                        Session.reload()
                        onChanged()
                        toast(marked)
                    } catch (error: KeycoveException) {
                        toast(error.message.orEmpty())
                    }
                })
            },
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Icon(Icons.Outlined.Alarm, null, tint = if (renewal.state == "later") Palette.Dim else color, modifier = Modifier.size(16.dp))
                Text(line, color = color, style = MaterialTheme.typography.bodyLarge)
            }
            Text(stringResource(R.string.renewal_every, renewal.everyDays.toInt()), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** Rows in a panel, a line between each. */
@Composable
private fun RowsPanel(parts: List<@Composable () -> Unit>) {
    Panel {
        parts.forEachIndexed { index, part ->
            if (index > 0) HorizontalDivider(color = Palette.Line, thickness = 1.dp)
            part()
        }
    }
}

/** A row: its label over its value, buttons at the end; tapping it copies when [onClick] is set. */
@Composable
private fun RowShell(
    label: String,
    onClick: (() -> Unit)?,
    buttons: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .heightIn(min = 60.dp)
            .padding(start = 16.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
            Spacer(Modifier.height(3.dp))
            content()
        }
        buttons()
    }
}

@Composable
private fun RevealButton(shown: Boolean, onClick: () -> Unit) {
    IconButton(onClick = onClick) {
        Icon(
            if (shown) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
            stringResource(if (shown) R.string.hide else R.string.show),
            tint = Palette.Dim,
        )
    }
}

@Composable
private fun CopyButton(onClick: () -> Unit) {
    IconButton(onClick = onClick) { Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy), tint = Palette.AccentText) }
}

@Composable
private fun Dots(count: Int = 10) {
    Text("•".repeat(count.coerceIn(6, 14)), fontFamily = GeistMono, color = Palette.Dim, style = MaterialTheme.typography.bodyLarge)
}

/** One of `ItemFull.rows`, drawn by its style. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DetailRow(field: Field, full: ItemFull, actions: RowActions) {
    val key = field.key
    val shown = actions.revealed(key)
    val copy = { actions.copy(field.label, field.value, field.secret) }
    val copyClick = if (field.copyable) copy else null
    val mono = field.mono || field.style == "mono"
    when {
        field.style == "secret_block" -> SecretBlockRow(field, full, actions)
        field.style == "password" || field.hidden -> RowShell(field.label, copyClick, buttons = {
            RevealButton(shown) { actions.toggle(key) }
            if (field.copyable) CopyButton(copy)
        }) {
            if (shown) {
                Text(field.value, fontFamily = GeistMono, style = MaterialTheme.typography.bodyLarge)
            } else {
                Dots(field.value.length)
            }
            val strength = full.passwordStrength
            if (key == "password" && strength != null) {
                Spacer(Modifier.height(8.dp))
                val rating = remember(field.value) { passwordRating(field.value) }
                StrengthBar(rating, Modifier.padding(end = 8.dp))
            }
        }
        field.style == "lines" -> Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 10.dp, bottom = 6.dp)) {
            Text(field.label, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
            field.value.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { line ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(enabled = field.copyable) { actions.copy(field.label, line, field.secret) }
                        .heightIn(min = 44.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(line, fontFamily = GeistMono, fontSize = 14.sp, modifier = Modifier.weight(1f))
                    if (field.copyable) CopyButton { actions.copy(field.label, line, field.secret) }
                }
            }
        }
        field.style == "pem" -> RowShell(field.label, copyClick, buttons = {
            // The certificate saves with its chain (`fullchain.pem`), as the library names the file.
            val fileText = if (key == "value.certificate") full.fullchain else field.value
            val saveAs = field.saveAs
            if (saveAs != null && fileText != null) {
                IconButton(onClick = { actions.saveFile(saveAs, fileText) }) {
                    Icon(Icons.Outlined.Download, stringResource(R.string.itm_save_file), tint = Palette.Dim)
                }
            }
            if (field.copyable) CopyButton(copy)
        }) {
            Text(field.display, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
            if (key == "value.certificate") {
                full.fullchain?.let { chain ->
                    QuietButton(stringResource(R.string.itm_full_chain), { actions.copy(field.label, chain, field.secret) })
                }
            }
        }
        field.style == "qr" -> WifiQrRow(field, actions)
        field.style == "url" -> RowShell(field.label, copyClick, buttons = {
            field.actionUri?.let { uri ->
                IconButton(onClick = { actions.open(Intent(Intent.ACTION_VIEW, Uri.parse(uri))) }) {
                    Icon(Icons.AutoMirrored.Outlined.OpenInNew, stringResource(R.string.open), tint = Palette.Dim)
                }
            }
            if (field.copyable) CopyButton(copy)
        }) {
            Text(field.display, color = Palette.AccentText, style = MaterialTheme.typography.bodyLarge)
        }
        field.style == "email" || field.style == "phone" -> RowShell(field.label, copyClick, buttons = {
            val email = field.style == "email"
            // `mailto:` / `tel:` as the library writes them.
            field.actionUri?.let { uri ->
                IconButton(onClick = { actions.open(Intent(if (email) Intent.ACTION_SENDTO else Intent.ACTION_DIAL, Uri.parse(uri))) }) {
                    Icon(
                        if (email) Icons.Outlined.Mail else Icons.Outlined.Phone,
                        stringResource(if (email) R.string.itm_send_email else R.string.itm_call),
                        tint = Palette.Dim,
                    )
                }
            }
            if (field.copyable) CopyButton(copy)
        }) {
            Text(field.display, style = MaterialTheme.typography.bodyLarge)
        }
        key == "connection" -> RowShell(field.label, copyClick, buttons = {
            // `ssh://user@host:port` for an SSH app (Termius, JuiceSSH and the like), when the protocol has one.
            field.actionUri?.let { uri ->
                IconButton(onClick = { actions.open(Intent(Intent.ACTION_VIEW, Uri.parse(uri))) }) {
                    Icon(Icons.AutoMirrored.Outlined.OpenInNew, stringResource(R.string.itm_connect), tint = Palette.Dim)
                }
            }
            if (field.copyable) CopyButton(copy)
        }) {
            Text(field.display, fontFamily = GeistMono, fontSize = 14.sp)
        }
        key == "value.fingerprint" -> RowShell(field.label, copyClick, buttons = { if (field.copyable) CopyButton(copy) }) {
            val type = full.ssh?.keyType.orEmpty()
            if (type.isNotEmpty()) {
                StatusChip(type, Palette.AccentText, Icons.Outlined.Key)
                Spacer(Modifier.height(6.dp))
            }
            Text(field.value, fontFamily = GeistMono, fontSize = 13.sp, color = Palette.Dim)
        }
        key == "key_type" -> RowShell(field.label, null) {
            Text(field.display, color = Palette.Warn, style = MaterialTheme.typography.bodyMedium)
        }
        key == "cert.status" -> RowShell(field.label, null) {
            Text(field.display, color = Palette.Warn, style = MaterialTheme.typography.bodyMedium)
        }
        else -> RowShell(field.label, copyClick, buttons = { if (field.copyable) CopyButton(copy) }) {
            Text(
                field.display,
                fontFamily = if (mono) GeistMono else null,
                fontSize = if (mono) 14.sp else MaterialTheme.typography.bodyLarge.fontSize,
                color = if (field.style == "multiline" && mono) Palette.Dim else Palette.Text,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
    }
}

/** A private key, licence key, recovery phrase or JSON key: hidden, then whole when asked for. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SecretBlockRow(field: Field, full: ItemFull, actions: RowActions) {
    val shown = actions.revealed(field.key)
    val seed = field.key == "value.seed"
    val copy = { actions.copy(field.label, field.value, field.secret) }
    // What a tool reads from a file can be saved as one, under the name the library gives it.
    val fileName = field.saveAs
    Column(Modifier.fillMaxWidth().animateContentSize().clickable(onClick = copy).padding(start = 16.dp, end = 4.dp, top = 10.dp, bottom = 10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(field.label, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                if (!shown) {
                    Spacer(Modifier.height(3.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Dots(8)
                        if (field.display.isNotEmpty() && field.display != field.value) {
                            Text(field.display, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                        }
                    }
                }
            }
            RevealButton(shown) { actions.toggle(field.key) }
            if (fileName != null) {
                IconButton(onClick = { actions.saveFile(fileName, field.value) }) {
                    Icon(Icons.Outlined.Download, stringResource(R.string.itm_save_file), tint = Palette.Dim)
                }
            }
            CopyButton(copy)
        }
        if (shown) {
            if (seed) {
                val words = field.value.split(Regex("\\s+")).filter { it.isNotEmpty() }
                FlowRow(
                    Modifier.padding(top = 6.dp, end = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    val unknown = full.seed?.unknownWord?.toInt()
                    words.forEachIndexed { index, word ->
                        Row(
                            Modifier
                                .widthIn(min = 104.dp)
                                .clip(RoundedCornerShape(8.dp))
                                .background(Palette.Field)
                                .border(1.dp, if (index == unknown) Palette.Warn else Palette.Line, RoundedCornerShape(8.dp))
                                .padding(horizontal = 8.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("${index + 1}", color = Palette.Mute, fontSize = 11.sp, modifier = Modifier.width(20.dp))
                            Text(word, fontFamily = GeistMono, fontSize = 14.sp)
                        }
                    }
                }
                full.seed?.let { check ->
                    val message = check.message
                    if (check.state != "not_english" && message != null) {
                        val ok = check.state == "valid"
                        Row(
                            Modifier.padding(top = 8.dp, end = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(if (ok) Icons.Outlined.Check else Icons.Outlined.Shield, null, tint = if (ok) Palette.Success else Palette.Warn, modifier = Modifier.size(15.dp))
                            Text(message, color = if (ok) Palette.Success else Palette.Warn, style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }
            } else {
                Text(
                    field.value,
                    fontFamily = GeistMono,
                    fontSize = 12.sp,
                    lineHeight = 17.sp,
                    color = Palette.Dim,
                    modifier = Modifier.padding(top = 4.dp, end = 12.dp),
                )
            }
        }
    }
}

@Composable
private fun WifiQrRow(field: Field, actions: RowActions) {
    val shown = actions.revealed(field.key)
    Column(Modifier.fillMaxWidth().animateContentSize().padding(start = 16.dp, end = 4.dp, top = 10.dp, bottom = 10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(field.label, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                Text(stringResource(R.string.itm_qr_hint), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            }
            QuietButton(stringResource(if (shown) R.string.hide else R.string.itm_show_qr), { actions.toggle(field.key) })
        }
        if (shown) {
            Box(Modifier.fillMaxWidth().padding(top = 10.dp, end = 12.dp, bottom = 4.dp), contentAlignment = Alignment.Center) {
                QrCode(field.value, Modifier.widthIn(max = 260.dp).fillMaxWidth())
            }
        }
    }
}

/** The certificate's state in chips: validity, whether its key fits, key type, self-signed. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CertificateStatus(info: CertificateInfo) {
    RowShell(stringResource(R.string.itm_status), null) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val validity = when (info.validity) {
                "valid" -> Palette.Success
                "expired" -> Palette.Danger
                else -> Palette.Warn
            }
            StatusChip(info.validityLabel, validity, if (info.validity == "valid") Icons.Outlined.Check else Icons.Outlined.Schedule)
            val label = info.keyCheckLabel
            if (label != null) {
                val (color, icon) = when (info.keyCheck) {
                    "matches" -> Palette.Success to Icons.Outlined.Check
                    "mismatch" -> Palette.Danger to Icons.Outlined.Shield
                    "needs_password" -> Palette.Warn to Icons.Outlined.Lock
                    else -> Palette.Mute to Icons.Outlined.Key
                }
                StatusChip(label, color, icon)
            }
            if (info.keyType.isNotEmpty()) StatusChip(info.keyType, Palette.Dim, Icons.Outlined.Key)
            if (info.selfSigned) StatusChip(stringResource(R.string.itm_self_signed), Palette.Dim, Icons.Outlined.Shield)
        }
    }
}

/** The one-time code, refreshed every second, with its countdown. */
@Composable
private fun TotpRow(id: String, actions: RowActions) {
    var code by remember { mutableStateOf<TotpCode?>(null) }
    LaunchedEffect(id) {
        while (true) {
            code = try {
                totpCode(id)
            } catch (_: KeycoveException) {
                null
            }
            // On the second's edge, so the number and the smooth ring turn over together.
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }
    val now = code ?: return
    val low = now.remaining.toInt() <= 5
    val label = stringResource(R.string.one_time_code)
    val copy = { actions.copy(label, now.code, true) }
    RowShell(label, copy, buttons = { CopyButton(copy) }) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(contentAlignment = Alignment.Center) {
                CountdownRing(now.period.toInt(), low, 30.dp)
                Text("${now.remaining}", color = Palette.Mute, fontSize = 10.sp)
            }
            Text(
                groupCode(now.code),
                fontFamily = GeistMono,
                fontSize = 28.sp,
                letterSpacing = 2.sp,
                color = if (low) Palette.Warn else Palette.AccentText,
            )
        }
    }
}

/** 2FA backup codes: hidden; open, each can be copied and ticked off once used. */
@Composable
private fun BackupCodesRow(id: String, codes: List<BackupCodeInfo>, actions: RowActions, onChanged: () -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val shown = actions.revealed("backup_codes")
    val label = stringResource(R.string.itm_backup_codes)
    val used = codes.count { it.usedAt != null }
    val count = pluralStringResource(R.plurals.itm_codes, codes.size, codes.size)
    val summary = when (used) {
        0 -> count
        codes.size -> stringResource(R.string.itm_codes_all_used, count)
        else -> stringResource(R.string.itm_codes_unused, count, codes.size - used)
    }
    val all = codes.joinToString("\n") { it.code }
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        RowShell(label, { actions.toggle("backup_codes") }, buttons = {
            RevealButton(shown) { actions.toggle("backup_codes") }
            CopyButton { actions.copy(label, all, true) }
        }) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!shown) Dots(8)
                Text(summary, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
            }
        }
        if (shown) {
            codes.forEach { code ->
                val isUsed = code.usedAt != null
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .padding(start = 4.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = {
                        try {
                            setBackupCodeUsed(id, code.index, !isUsed)
                            Session.reload(quiet = false)
                            onChanged()
                        } catch (error: KeycoveException) {
                            toast(error.message.orEmpty())
                        }
                    }) {
                        Icon(
                            if (isUsed) Icons.Outlined.CheckBox else Icons.Outlined.CheckBoxOutlineBlank,
                            stringResource(R.string.itm_mark_used),
                            tint = if (isUsed) Palette.Success else Palette.Dim,
                        )
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            code.code,
                            fontFamily = GeistMono,
                            fontSize = 15.sp,
                            color = if (isUsed) Palette.Mute else Palette.Text,
                            textDecoration = if (isUsed) TextDecoration.LineThrough else null,
                        )
                        code.usedAt?.let {
                            Text(stringResource(R.string.itm_used_ago, relativeTime(it)), color = Palette.Mute, style = MaterialTheme.typography.labelSmall)
                        }
                    }
                    CopyButton { actions.copy(label, code.code, true) }
                }
            }
            Text(
                stringResource(R.string.itm_codes_hint),
                color = Palette.Mute,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
            )
        }
    }
}

/** Earlier passwords, newest first, each hidden until shown. */
@Composable
private fun PasswordHistoryRow(full: ItemFull, actions: RowActions) {
    var open by remember { mutableStateOf(false) }
    val label = stringResource(R.string.itm_password_history)
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        RowShell(label, { open = !open }, buttons = {
            Icon(if (open) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore, null, tint = Palette.Dim, modifier = Modifier.padding(12.dp))
        }) {
            Text("${full.passwordHistory.size}", color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
        }
        if (open) {
            full.passwordHistory.forEachIndexed { index, past ->
                val key = "history.$index"
                val shown = actions.revealed(key)
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        if (shown) {
                            Text(past.password, fontFamily = GeistMono, fontSize = 14.sp)
                        } else {
                            Dots(past.password.length)
                        }
                        Text(stringResource(R.string.itm_replaced, relativeTime(past.replacedAt)), color = Palette.Mute, style = MaterialTheme.typography.labelSmall)
                    }
                    RevealButton(shown) { actions.toggle(key) }
                    CopyButton { actions.copy(label, past.password, true) }
                }
            }
            Spacer(Modifier.height(6.dp))
        }
    }
}

/** A login's app links, as the desktop lists them. */
@Composable
private fun AppsRow(full: ItemFull) {
    val labels = remember { platforms().associate { it.key to it.label } }
    RowShell(stringResource(R.string.itm_apps), null) {
        full.input.apps.forEach { link ->
            val name = link.name.ifBlank { link.id.ifBlank { link.title } }
            Text(name, style = MaterialTheme.typography.bodyLarge)
            val parts = listOfNotNull(
                labels[link.platform] ?: link.platform,
                link.id.takeIf { it.isNotBlank() && it != name },
                link.title.takeIf { it.isNotBlank() }?.let { stringResource(R.string.itm_title_contains, it) },
            )
            Text(parts.joinToString(" · "), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        }
    }
}

/** Both sides of the card: tap it or drag it sideways to turn it over; its printed values copy themselves. */
@Composable
private fun CardSection(full: ItemFull, actions: RowActions) {
    val info = full.card ?: return
    val card = full.input.card
    val digits = card.number.filter { it.isDigit() }
    val look = CardLook(info.colors, info.issuer, info.productLine, info.network, info.networkKey)
    // The card's turn in degrees: a multiple of 180 at rest, anything between while dragged.
    val spin = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    val turn = spin.value
    val angle = ((turn % 360f) + 360f) % 360f
    val back = angle > 90f && angle < 270f
    fun flip(direction: Int = 1) {
        scope.launch { spin.animateTo((Math.round(spin.value / 180f) + direction) * 180f, tween(450)) }
    }
    val density = LocalDensity.current.density
    val numberLabel = stringResource(R.string.itm_card_number)
    val holderLabel = stringResource(R.string.itm_cardholder)
    val expiryLabel = stringResource(R.string.itm_expiry)
    val codeLabel = stringResource(R.string.itm_security_code)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val date = card.expiry.trim()
        when (full.expiry) {
            "expired" -> Banner(stringResource(R.string.itm_card_expired, date), Palette.Danger, Icons.Outlined.Schedule)
            "soon" -> Banner(stringResource(R.string.itm_card_soon, date), Palette.Warn, Icons.Outlined.Schedule)
        }
        Box(
            Modifier
                .fillMaxWidth()
                .widthIn(max = 420.dp)
                .graphicsLayer {
                    rotationY = turn
                    cameraDistance = 14f * density
                }
                .pointerInput(Unit) {
                    // Dragging across the whole card turns it half way round; a quarter of that is enough.
                    var start = 0f
                    var moved = 0f
                    detectHorizontalDragGestures(
                        onDragStart = {
                            start = Math.round(spin.value / 180f) * 180f
                            moved = 0f
                        },
                        onDragEnd = {
                            val direction = if (abs(moved) > size.width / 4f) sign(moved).toInt() else 0
                            scope.launch { spin.animateTo(start + direction * 180f, tween(300)) }
                        },
                        onDragCancel = { scope.launch { spin.animateTo(start, tween(300)) } },
                    ) { change, amount ->
                        change.consume()
                        moved += amount
                        scope.launch { spin.snapTo(start + (moved / size.width * 180f).coerceIn(-180f, 180f)) }
                    }
                }
                .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { flip() },
        ) {
            if (!back) {
                CardFront(
                    look, digits, info.formatted, card.holder, card.expiry,
                    reveal = actions.revealed("card.number"),
                    onCopy = { key ->
                        when (key) {
                            "number" -> actions.copy(numberLabel, digits, true)
                            "holder" -> actions.copy(holderLabel, card.holder, false)
                            else -> actions.copy(expiryLabel, card.expiry, false)
                        }
                    },
                    actions = {
                        if (digits.isNotEmpty()) {
                            val shown = actions.revealed("card.number")
                            CardButton(if (shown) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility, { actions.toggle("card.number") })
                        }
                    },
                )
            } else {
                val values = buildList {
                    if (card.cvv.isNotEmpty()) {
                        val shown = actions.revealed("card.cvv")
                        add(
                            BackValue(
                                stringResource(R.string.itm_card_security_code),
                                if (shown) card.cvv else "•".repeat(card.cvv.length.coerceIn(3, 6)),
                                shown, { actions.toggle("card.cvv") }, { actions.copy(codeLabel, card.cvv, true) },
                            ),
                        )
                    }
                    if (card.pin.isNotEmpty()) {
                        val shown = actions.revealed("card.pin")
                        add(
                            BackValue(
                                "PIN",
                                if (shown) card.pin else "•".repeat(card.pin.length.coerceIn(3, 6)),
                                shown, { actions.toggle("card.pin") }, { actions.copy("PIN", card.pin, true) },
                            ),
                        )
                    }
                }
                CardBack(look, values, Modifier.graphicsLayer { rotationY = 180f })
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.itm_card_hint),
                color = Palette.Mute,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.weight(1f),
            )
            IconButton(onClick = { flip() }) { Icon(Icons.Outlined.Flip, stringResource(R.string.itm_flip), tint = Palette.Dim) }
        }
    }
}
