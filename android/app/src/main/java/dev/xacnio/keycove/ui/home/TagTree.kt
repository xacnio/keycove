package dev.xacnio.keycove.ui.home

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Interests
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Profiles
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.rememberToast
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.TagNode
import uniffi.keycove_mobile.cleanTag
import uniffi.keycove_mobile.deleteTag
import uniffi.keycove_mobile.foldedTags
import uniffi.keycove_mobile.importFoldedTags
import uniffi.keycove_mobile.movedTagPath
import uniffi.keycove_mobile.renameTag
import uniffi.keycove_mobile.toggleFoldedTag
import uniffi.keycove_mobile.shownTags

/**
 * The tags folded shut in the tree: kept on this phone only, per profile, sealed by the vault (the
 * library's local prefs: `foldedTags`), so the tag names aren't in plain storage. Renaming or
 * deleting a tag moves or drops its entries in the library.
 */
private object TagFolds {
    /** Where the folded tags were kept in plain prefs before (moved into the library once). */
    private const val OLD_KEY = "tags_folded"

    fun read(): List<String> {
        val prefs = Profiles.vaultPrefs()
        if (prefs.contains(OLD_KEY)) {
            val old = prefs.getStringSet(OLD_KEY, emptySet()).orEmpty().toList()
            runCatching { importFoldedTags(old) }.onSuccess {
                prefs.edit().remove(OLD_KEY).apply()
                return it
            }
        }
        return runCatching { foldedTags() }.getOrDefault(emptyList())
    }

    fun toggle(path: String): List<String>? = runCatching { toggleFoldedTag(path) }.getOrNull()
}

/**
 * The tags as a tree: each a row a step in under its parent, with how many items it takes in
 * (the ones under it too). A tap opens its list ([onPick] gets the category), the arrow folds
 * the tags under it away, and a long press offers Rename, Icon, New tag inside and Delete.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TagTree(nodes: List<TagNode>, selected: String?, onPick: (String) -> Unit, onOpenMoved: (String) -> Unit = onPick) {
    // The active profile's folds: read again after switching profiles.
    val profile by Profiles.active.collectAsState()
    var folded by remember(profile?.id) { mutableStateOf(TagFolds.read()) }
    val foldedKeys = remember(folded) { folded.map { it.lowercase() }.toSet() }
    var menuFor by remember { mutableStateOf<String?>(null) }
    var renaming by remember { mutableStateOf<String?>(null) }
    var deleting by remember { mutableStateOf<String?>(null) }
    var iconFor by remember { mutableStateOf<TagNode?>(null) }
    var makingIn by remember { mutableStateOf<String?>(null) }
    // A tag shows while none of the tags above it is folded (the library's rule, in any case).
    val shown = remember(nodes, folded) { runCatching { shownTags(nodes, folded) }.getOrDefault(nodes) }
    /** After a rename ([to] the new path) or a delete ([to] empty): the folds again, and the open tag moved along. */
    fun moved(from: String, to: String) {
        folded = TagFolds.read()
        val open = selected?.let(Category::tagOf) ?: return
        val next = runCatching { movedTagPath(open, from, to) }.getOrDefault(open)
        if (next == null) onOpenMoved(Category.ALL) else if (next != open) onOpenMoved(Category.tag(next))
    }
    // With any fold in the tree, the rows without one keep its room at the end, so the counts line up.
    val endPad = if (shown.any { it.hasChildren }) 42.dp else 14.dp
    Column(Modifier.fillMaxWidth().glass(RoundedCornerShape(16.dp)).padding(vertical = 4.dp)) {
        shown.forEach { node ->
            val category = Category.tag(node.path)
            val on = category.equals(selected, ignoreCase = true)
            val open = node.path.lowercase() !in foldedKeys
            Box {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 44.dp)
                        .background(if (on) Palette.Accent.copy(alpha = 0.16f) else Color.Transparent)
                        .combinedClickable(onClick = { onPick(category) }, onLongClick = { menuFor = node.path })
                        // Each level a step in; the fold's chevron sits at the end, so the icons line up.
                        .padding(start = 14.dp + 20.dp * node.depth.toInt().coerceAtMost(6), end = if (node.hasChildren) 4.dp else endPad),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // A tag's own colour stays on its icon when its row is the open one too.
                    Icon(tagGlyph(node.icon), null, tint = tagTint(node.color) ?: if (on) Palette.AccentText else Palette.Dim, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(12.dp))
                    Text(
                        node.name,
                        color = Palette.Text,
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        node.count.toString(),
                        color = if (on) Palette.AccentText else Palette.Mute,
                        fontFamily = GeistMono,
                        style = MaterialTheme.typography.labelMedium,
                    )
                    if (node.hasChildren) {
                        val turn by animateFloatAsState(if (open) 90f else 0f, label = "tag fold")
                        Icon(
                            Icons.Outlined.ChevronRight,
                            null,
                            tint = Palette.Mute,
                            modifier = Modifier
                                .padding(start = 2.dp)
                                .size(36.dp)
                                .clip(CircleShape)
                                .clickable { TagFolds.toggle(node.path)?.let { folded = it } }
                                .padding(8.dp)
                                .rotate(turn),
                        )
                    }
                }
                DropdownMenu(
                    expanded = menuFor == node.path,
                    onDismissRequest = { menuFor = null },
                    offset = DpOffset(56.dp, 0.dp),
                    containerColor = Palette.Raised,
                    shape = RoundedCornerShape(14.dp),
                ) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.tag_rename), color = Palette.Text) },
                        leadingIcon = { Icon(Icons.Outlined.Edit, null, tint = Palette.Dim) },
                        onClick = {
                            menuFor = null
                            renaming = node.path
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.tag_icon), color = Palette.Text) },
                        leadingIcon = { Icon(Icons.Outlined.Interests, null, tint = Palette.Dim) },
                        onClick = {
                            menuFor = null
                            iconFor = node
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.tag_new_inside), color = Palette.Text) },
                        leadingIcon = { Icon(Icons.Outlined.Add, null, tint = Palette.Dim) },
                        onClick = {
                            menuFor = null
                            makingIn = node.path
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.tag_delete), color = Palette.Danger) },
                        leadingIcon = { Icon(Icons.Outlined.Delete, null, tint = Palette.Danger) },
                        onClick = {
                            menuFor = null
                            deleting = node.path
                        },
                    )
                }
            }
        }
    }
    renaming?.let { path -> TagRenameDialog(path, { renaming = null }) { to -> moved(path, to) } }
    deleting?.let { path -> TagDeleteDialog(path, { deleting = null }) { moved(path, "") } }
    iconFor?.let { node -> TagIconSheet(node.path, node.icon, node.color) { iconFor = null } }
    // A tag inside this one: its name starts with the path, the new tag's list opens once made.
    makingIn?.let { parent -> NewTagSheet("$parent/", { makingIn = null }) { path -> onPick(Category.tag(path)) } }
}

/** Renames a tag by its whole path; the tags under it move along. */
@Composable
private fun TagRenameDialog(path: String, onClose: () -> Unit, onRenamed: (String) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val renamed = stringResource(R.string.tag_renamed)
    var name by remember(path) { mutableStateOf(path) }
    fun rename() {
        val target = cleanTag(name)
        onClose()
        if (target.isEmpty() || target == path) return
        try {
            renameTag(path, target)
            Session.reload()
            onRenamed(target)
            toast(renamed)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.tag_rename)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.tag_rename_text), color = Palette.Dim)
                KcField(name, { name = it }, stringResource(R.string.tag_name), imeAction = ImeAction.Done, onDone = ::rename)
                Text(stringResource(R.string.tag_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.save), ::rename) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}

/** Takes a tag (and the tags under it) off every item, asked first; the items stay. */
@Composable
private fun TagDeleteDialog(path: String, onClose: () -> Unit, onDeleted: () -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val deleted = stringResource(R.string.tag_deleted)
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.tag_delete) + ": " + path) },
        text = { Text(stringResource(R.string.tag_delete_text), color = Palette.Dim) },
        confirmButton = {
            QuietButton(stringResource(R.string.tag_delete), {
                onClose()
                try {
                    deleteTag(path)
                    Session.reload()
                    onDeleted()
                    toast(deleted)
                } catch (failed: KeycoveException) {
                    toast(failed.message.orEmpty())
                }
            }, color = Palette.Danger)
        },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}
