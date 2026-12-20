package dev.xacnio.keycove.ui.home

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Deselect
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.SelectAll
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.Unarchive
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.TextLift
import dev.xacnio.keycove.ui.item.ChoiceChip
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.bulkApply
import uniffi.keycove_mobile.cleanTag
import uniffi.keycove_mobile.tagsOfItems
import uniffi.keycove_mobile.tagColor
import uniffi.keycove_mobile.tagIcon
import uniffi.keycove_mobile.tagTree
import uniffi.keycove_mobile.queryMatches

/**
 * Many items chosen at once in a list: "Select" on a row's long press starts it, then taps add
 * rows or take them away; leaving it (or taking the last one away) ends it.
 */
@Stable
class Selection {
    var active by mutableStateOf(false)
        private set
    var ids by mutableStateOf<Set<String>>(emptySet())
        private set

    fun start(id: String) {
        active = true
        ids = setOf(id)
    }

    fun toggle(id: String) {
        ids = if (id in ids) ids - id else ids + id
        if (ids.isEmpty()) active = false
    }

    /** Chooses all of [group] (starting the choosing), or lets go of all of them. */
    fun setAll(group: Collection<String>, on: Boolean) {
        ids = if (on) ids + group else ids - group.toSet()
        active = ids.isNotEmpty()
    }

    fun all(items: List<Item>) {
        ids = items.mapTo(LinkedHashSet()) { it.id }
    }

    /** Lets go of every item but keeps choosing (Deselect all), so Select all can follow. */
    fun none() {
        ids = emptySet()
    }

    fun clear() {
        active = false
        ids = emptySet()
    }

    companion object {
        /** Kept through rotation: whether choosing, then the ids. */
        val Saver = listSaver<Selection, String>(
            save = { listOf(if (it.active) "1" else "0") + it.ids },
            restore = { saved ->
                Selection().apply {
                    if (saved.firstOrNull() == "1") {
                        active = true
                        ids = saved.drop(1).toSet()
                    }
                }
            },
        )
    }
}

@Composable
fun rememberSelection(): Selection = rememberSaveable(saver = Selection.Saver) { Selection() }

/**
 * A list's top bar: [normal], or while choosing, the choosing bar in its place (sliding between
 * the two). [visible] is the list as shown; [archived] gives the archive's actions.
 */
@Composable
fun SelectionTopBarSwap(selection: Selection, visible: List<Item>, archived: Boolean = false, normal: @Composable () -> Unit) {
    AnimatedContent(
        targetState = selection.active,
        transitionSpec = {
            (fadeIn(tween(220)) + slideInVertically(tween(220)) { -it / 3 }) togetherWith
                (fadeOut(tween(140)) + slideOutVertically(tween(140)) { -it / 3 }) using
                SizeTransform(clip = false)
        },
        contentAlignment = Alignment.CenterStart,
        label = "selection top bar",
    ) { choosing ->
        if (choosing) SelectionTopBar(selection, visible, archived) else normal()
    }
}

/** Which dialog the bar has up. */
private enum class Asking { AddTag, RemoveTag, Trash }

/**
 * The top of a list while choosing: leave (X, or back), how many are chosen, Select all (Deselect
 * all when every item shown is chosen), the main actions as icons and the rest behind ⋮.
 * Outside the archive: Add tag and Move to trash, then Favorite (Unfavorite when all are), Remove
 * tag and Archive; in the archive ([archived]): Unarchive and Move to trash, then Favorite, Add
 * tag and Remove tag. Move to trash asks first. Each says how many it changed and ends the
 * choosing. [visible] is the list as shown: only what is chosen there is acted on.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SelectionTopBar(selection: Selection, visible: List<Item>, archived: Boolean = false) {
    BackHandler(enabled = selection.active) { selection.clear() }
    val context = LocalContext.current
    val toast = rememberToast(context)
    val chosen = visible.filter { it.id in selection.ids }
    var asking by remember { mutableStateOf<Asking?>(null) }
    var more by remember { mutableStateOf(false) }
    val allFavorite = chosen.isNotEmpty() && chosen.all { it.favorite }
    val allShown = visible.isNotEmpty() && visible.all { it.id in selection.ids }
    // The chosen items' tags, each once in any case, by name (the library's, whatever the items' state).
    val chosenTags = remember(chosen) {
        runCatching { tagsOfItems(chosen.map { it.id }) }.getOrDefault(emptyList())
    }
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    // The count stays as it was while the bar slides away (the choosing already ended).
    val count = remember { intArrayOf(0) }
    if (selection.active) count[0] = chosen.size

    /**
     * The library's bulk change ([action]: `favorite`, `archive`, `trash`, `add_tag`…) on the
     * chosen items still shown, off the main thread (each item is written and sealed); the toast
     * says how many it really changed (not the ones already so).
     */
    fun act(action: String, tag: String? = null) {
        val ids = chosen.map { it.id }
        if (ids.isEmpty() || busy) return
        busy = true
        scope.launch {
            try {
                val changed = Session.work { bulkApply(ids, action, tag) }.toInt()
                Session.reload()
                toast(context.getString(R.string.bulk_done, changed))
                selection.clear()
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            } finally {
                busy = false
            }
        }
    }

    val enabled = chosen.isNotEmpty() && !busy
    Row(
        Modifier.fillMaxWidth().height(60.dp).padding(start = 4.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = { selection.clear() }) {
            Icon(Icons.Outlined.Close, stringResource(R.string.close), tint = Palette.Dim)
        }
        Text(
            pluralStringResource(R.plurals.selection_count, count[0], count[0]),
            style = MaterialTheme.typography.titleLarge.copy(shadow = TextLift),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(start = 4.dp),
        )
        TopAction(
            if (allShown) Icons.Outlined.Deselect else Icons.Outlined.SelectAll,
            stringResource(if (allShown) R.string.deselect_all else R.string.select_all),
            Palette.Dim,
            visible.isNotEmpty() && !busy,
        ) { if (allShown) selection.none() else selection.all(visible) }
        if (archived) {
            TopAction(Icons.Outlined.Unarchive, stringResource(R.string.unarchive_action), Palette.Dim, enabled) { act("unarchive") }
        } else {
            TopAction(glyphIcon("Tag"), stringResource(R.string.tag_add), Palette.Dim, enabled) { asking = Asking.AddTag }
        }
        TopAction(Icons.Outlined.Delete, stringResource(R.string.bulk_trash), Palette.Danger, enabled) { asking = Asking.Trash }
        Box {
            TopAction(Icons.Outlined.MoreVert, stringResource(R.string.home_more), Palette.Dim, enabled) { more = true }
            DropdownMenu(expanded = more && enabled, onDismissRequest = { more = false }, containerColor = Palette.Raised, shape = RoundedCornerShape(14.dp)) {
                @Composable
                fun entry(icon: ImageVector, tint: Color, label: String, on: Boolean = true, onClick: () -> Unit) {
                    DropdownMenuItem(
                        text = { Text(label, color = if (on) Palette.Text else Palette.Mute) },
                        leadingIcon = { Icon(icon, null, tint = if (on) tint else Palette.Mute.copy(alpha = 0.5f)) },
                        enabled = on,
                        onClick = {
                            more = false
                            onClick()
                        },
                    )
                }
                entry(
                    if (allFavorite) Icons.Outlined.StarOutline else Icons.Outlined.Star,
                    FavoriteColor,
                    stringResource(if (allFavorite) R.string.bulk_unfavorite else R.string.bulk_favorite),
                ) { act(if (allFavorite) "unfavorite" else "favorite") }
                if (archived) {
                    entry(glyphIcon("Tag"), Palette.Dim, stringResource(R.string.tag_add)) { asking = Asking.AddTag }
                }
                entry(glyphIcon("Tag"), Palette.Dim, stringResource(R.string.tag_remove), on = chosenTags.isNotEmpty()) { asking = Asking.RemoveTag }
                if (!archived) {
                    entry(Icons.Outlined.Archive, Palette.Dim, stringResource(R.string.archive_action)) { act("archive") }
                }
            }
        }
    }

    when (asking) {
        Asking.AddTag -> AddTagDialog(onClose = { asking = null }) { tag -> act("add_tag", tag) }
        Asking.RemoveTag -> PickTagDialog(stringResource(R.string.tag_remove), chosenTags, onClose = { asking = null }) { tag ->
            act("remove_tag", tag)
        }
        Asking.Trash -> AlertDialog(
            onDismissRequest = { asking = null },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.bulk_trash)) },
            text = { Text(stringResource(R.string.bulk_trash_confirm, chosen.size)) },
            confirmButton = {
                QuietButton(stringResource(R.string.bulk_trash), {
                    asking = null
                    act("trash")
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { asking = null }, color = Palette.Dim) },
        )
        null -> Unit
    }
}

/** One icon action of the choosing bar, its name as a tooltip (on a long press) and for TalkBack. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TopAction(icon: ImageVector, label: String, tint: Color, enabled: Boolean, onClick: () -> Unit) {
    TooltipBox(
        positionProvider = TooltipDefaults.rememberPlainTooltipPositionProvider(),
        tooltip = { PlainTooltip { Text(label) } },
        state = rememberTooltipState(),
    ) {
        IconButton(onClick = onClick, enabled = enabled) {
            Icon(icon, contentDescription = label, tint = if (enabled) tint else Palette.Mute.copy(alpha = 0.5f))
        }
    }
}

/** A tag to add to the chosen items: one of the tags in use, or a new one typed (paths with `/`). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AddTagDialog(onClose: () -> Unit, onPick: (String) -> Unit) {
    val tree = remember { runCatching { tagTree() }.getOrDefault(emptyList()) }
    val known = remember(tree) { tree.map { it.path } }
    val icons = remember(tree) { tree.associate { it.path to it.icon } }
    val colors = remember(tree) { tree.associate { it.path to it.color } }
    var typed by remember { mutableStateOf("") }
    val matching = known.filter { queryMatches(typed, listOf(it)) }
    fun add(tag: String) {
        val clean = cleanTag(tag.trim().removePrefix("#"))
        if (clean.isEmpty()) return
        onClose()
        onPick(clean)
    }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.tag_add)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.bulk_pick_tag), color = Palette.Dim)
                KcField(typed, { typed = it }, stringResource(R.string.tag_name), imeAction = ImeAction.Done, onDone = { add(typed) })
                Text(stringResource(R.string.tag_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                if (matching.isNotEmpty()) {
                    FlowRow(
                        Modifier.heightIn(max = 220.dp).verticalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        matching.forEach { tag -> ChoiceChip(tag, false, { add(tag) }, icon = tagGlyph(icons[tag]), iconTint = tagTint(colors[tag])) }
                    }
                }
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.tag_add), { add(typed) }) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}

/** One of [tags] to take off the chosen items. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PickTagDialog(title: String, tags: List<String>, onClose: () -> Unit, onPick: (String) -> Unit) {
    val icons = remember(tags) { tags.associateWith { runCatching { tagIcon(it) }.getOrNull() } }
    val colors = remember(tags) { tags.associateWith { runCatching { tagColor(it) }.getOrNull() } }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(title) },
        text = {
            FlowRow(
                Modifier.heightIn(max = 280.dp).verticalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                tags.forEach { tag ->
                    ChoiceChip(tag, false, {
                        onClose()
                        onPick(tag)
                    }, icon = tagGlyph(icons[tag]), iconTint = tagTint(colors[tag]))
                }
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}

/** The round mark at the end of a row while choosing: filled with a check when chosen. */
@Composable
internal fun SelectMark(chosen: Boolean) {
    Box(
        Modifier
            .padding(end = 6.dp)
            .size(24.dp)
            .clip(CircleShape)
            .background(if (chosen) Palette.Accent else Color.Transparent)
            .border(2.dp, if (chosen) Palette.Accent else Palette.Mute, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        if (chosen) Icon(Icons.Outlined.Check, null, tint = Color.White, modifier = Modifier.size(16.dp))
    }
}
