// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.home

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.Unarchive
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.CountdownRing
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.ItemRow
import dev.xacnio.keycove.ui.Palette
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.bulkApply
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.totpCode
import uniffi.keycove_mobile.groupCode

class RowActions(
    val open: (Item) -> Unit,
    val favorite: (Item) -> Unit,
    val trash: (Item) -> Unit,
    val toast: (String) -> Unit,
    val archive: ((Item) -> Unit)? = null,
    val selection: Selection? = null,
)

/** Home list row. No swipe actions: scrolling long lists triggered them by mistake. */
@Composable
fun HomeRow(
    item: Item,
    actions: RowActions,
    codes: Boolean,
    subtitle: String? = null,
    nested: Boolean = false,
    modifier: Modifier = Modifier,
    reorder: ListReorder? = null,
) {
    var menu by remember { mutableStateOf(false) }
    var tagging by remember { mutableStateOf<Tagging?>(null) }
    val selection = actions.selection?.takeIf { it.active }
    val chosen = selection != null && item.id in selection.ids
    val shape = RoundedCornerShape(14.dp)
    val longPress = { if (selection != null) selection.toggle(item.id) else menu = true }
    // In a custom-order list the hold starts a drag; released without moving, it's a long press.
    RegisterLongPress(reorder, item.id, longPress)
    Box(
        modifier
            .padding(start = if (nested) 22.dp else 0.dp, top = 3.dp, bottom = 3.dp)
            .glass(shape, tint = if (chosen) Palette.Accent else null)
            .then(if (chosen) Modifier.border(1.dp, Palette.Accent.copy(alpha = 0.55f), shape) else Modifier),
    ) {
        ItemRow(
            item,
            subtitle = subtitle,
            trailing = when {
                selection != null -> {
                    { SelectMark(chosen) }
                }
                codes && item.hasTotp -> {
                    { LiveCode(item.id) }
                }
                else -> null
            },
            onLongClick = if (reorder == null) longPress else null,
        ) { if (selection != null) selection.toggle(item.id) else actions.open(item) }
        if (selection == null) RowMenu(item, menu, { menu = false }, actions) { tagging = it }
    }
    TagOne(item, tagging, actions.toast) { tagging = null }
}

private enum class Tagging { Add, Remove }

@Composable
private fun TagOne(item: Item, tagging: Tagging?, toast: (String) -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    fun act(action: String, tag: String) {
        scope.launch {
            try {
                val changed = Session.work { bulkApply(listOf(item.id), action, tag) }.toInt()
                Session.reload()
                toast(
                    if (action == "add_tag") {
                        context.resources.getQuantityString(R.plurals.tag_pick_added, changed, changed)
                    } else {
                        context.getString(R.string.bulk_done, changed)
                    },
                )
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            }
        }
    }
    when (tagging) {
        Tagging.Add -> AddTagDialog(onClose = onClose) { tag -> act("add_tag", tag) }
        Tagging.Remove -> PickTagDialog(stringResource(R.string.tag_remove), item.tags, onClose = onClose) { tag -> act("remove_tag", tag) }
        null -> Unit
    }
}

@Composable
private fun RowMenu(item: Item, expanded: Boolean, onDismiss: () -> Unit, actions: RowActions, onTag: (Tagging) -> Unit) {
    val context = LocalContext.current
    val info = Kinds.of(item.kind)
    val nothing = stringResource(R.string.home_nothing_to_copy)
    val usernameLabel = stringResource(R.string.home_copy_username)
    val passwordLabel = stringResource(R.string.home_copy_password)
    val codeLabel = stringResource(R.string.home_copy_code)
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismiss,
        offset = DpOffset(56.dp, 0.dp),
        containerColor = Palette.Raised,
        shape = RoundedCornerShape(14.dp),
    ) {
        var any = false
        if (info?.usesUsername == true) {
            any = true
            MenuRow(Icons.Outlined.Person, usernameLabel) {
                onDismiss()
                copyCredential(context, item, usernameLabel, nothing, actions.toast) { it.username to false }
            }
        }
        if (info?.usesPassword == true) {
            any = true
            MenuRow(Icons.Outlined.Key, passwordLabel) {
                onDismiss()
                copyCredential(context, item, passwordLabel, nothing, actions.toast) { it.password to true }
            }
        }
        if (item.hasTotp) {
            any = true
            MenuRow(Icons.Outlined.Schedule, codeLabel) {
                onDismiss()
                copyCredential(context, item, codeLabel, nothing, actions.toast) { it.totp.orEmpty() to true }
            }
        }
        if (any) HorizontalDivider(color = Palette.Line)
        MenuRow(
            if (item.favorite) Icons.Outlined.StarOutline else Icons.Outlined.Star,
            stringResource(if (item.favorite) R.string.home_unfavorite else R.string.home_add_favorite),
            tint = FavoriteColor,
        ) {
            onDismiss()
            actions.favorite(item)
        }
        MenuRow(glyphIcon("Tag"), stringResource(R.string.item_add_tag)) {
            onDismiss()
            onTag(Tagging.Add)
        }
        if (item.tags.isNotEmpty()) {
            MenuRow(glyphIcon("Tag"), stringResource(R.string.tag_remove)) {
                onDismiss()
                onTag(Tagging.Remove)
            }
        }
        actions.archive?.let { archive ->
            MenuRow(
                if (item.archived) Icons.Outlined.Unarchive else Icons.Outlined.Archive,
                stringResource(if (item.archived) R.string.unarchive_action else R.string.archive_action),
            ) {
                onDismiss()
                archive(item)
            }
        }
        actions.selection?.let { selection ->
            MenuRow(Icons.Outlined.CheckCircle, stringResource(R.string.select)) {
                onDismiss()
                selection.start(item.id)
            }
        }
        MenuRow(Icons.Outlined.Delete, stringResource(R.string.move_to_trash), tint = Palette.Danger, color = Palette.Danger) {
            onDismiss()
            actions.trash(item)
        }
    }
}

@Composable
internal fun MenuRow(icon: ImageVector, label: String, tint: Color = Palette.Dim, color: Color = Palette.Text, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label, color = color, style = MaterialTheme.typography.bodyLarge) },
        leadingIcon = { Icon(icon, null, tint = tint) },
        onClick = onClick,
    )
}

/** Copying counts as use (bumps "Recently used"). */
internal fun copyCredential(
    context: Context,
    item: Item,
    label: String,
    nothing: String,
    toast: (String) -> Unit,
    pick: (uniffi.keycove_mobile.Credentials) -> Pair<String, Boolean>,
) {
    try {
        val (value, secret) = pick(credentials(item.id, true))
        if (value.isEmpty()) {
            toast(nothing)
        } else {
            Clipboard.copy(context, label, value, secret)
        }
        Session.reload(quiet = true)
    } catch (failed: KeycoveException) {
        toast(failed.message.orEmpty())
    }
}

@Composable
internal fun LiveCode(id: String) {
    val context = LocalContext.current
    var code by remember(id) { mutableStateOf<uniffi.keycove_mobile.TotpCode?>(null) }
    LaunchedEffect(id) {
        while (true) {
            code = try {
                totpCode(id)
            } catch (_: KeycoveException) {
                null
            }
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }
    val current = code ?: return
    val label = stringResource(R.string.one_time_code)
    Row(
        Modifier
            .clip(RoundedCornerShape(10.dp))
            .clickable {
                Clipboard.copy(context, label, current.code, true)
                Session.recordUse(id)
            }
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val low = current.remaining <= 5u
        Text(
            groupCode(current.code),
            fontFamily = GeistMono,
            fontWeight = FontWeight.Medium,
            fontSize = 17.sp,
            color = if (low) Palette.Danger else Palette.Text,
        )
        CountdownRing(current.period.toInt(), low, size = 18.dp)
        Icon(Icons.Outlined.ContentCopy, null, tint = Palette.Mute, modifier = Modifier.size(14.dp))
    }
}
