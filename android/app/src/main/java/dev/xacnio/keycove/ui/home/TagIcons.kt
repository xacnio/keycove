package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.outlined.Check
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.MenuBook
import androidx.compose.material.icons.outlined.AccountBalance
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.CardGiftcard
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.CreditCard
import androidx.compose.material.icons.outlined.CurrencyBitcoin
import androidx.compose.material.icons.outlined.DirectionsCar
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.Flight
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Gavel
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.Inventory2
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Lightbulb
import androidx.compose.material.icons.outlined.LocalHospital
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.MailOutline
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.People
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.PhoneAndroid
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.School
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.ShoppingCart
import androidx.compose.material.icons.outlined.SportsEsports
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.Storage
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material.icons.outlined.Work
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.rememberToast
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.fieldColors
import uniffi.keycove_mobile.cleanTag
import uniffi.keycove_mobile.createTag
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.TagColor
import uniffi.keycove_mobile.setTagColor
import uniffi.keycove_mobile.setTagIcon
import uniffi.keycove_mobile.tagColors
import uniffi.keycove_mobile.tagIconIds

/**
 * A tag's icon by its id (the library's set, `tagIconIds`, the same on every device), drawn with
 * the closest Material icon. No icon, `tag`, or an id a newer version added: the tag glyph.
 */
fun tagGlyph(id: String?): ImageVector = when (id) {
    "star" -> Icons.Outlined.StarOutline
    "heart" -> Icons.Outlined.FavoriteBorder
    "home" -> Icons.Outlined.Home
    "user" -> Icons.Outlined.Person
    "family" -> Icons.Outlined.People
    "work" -> Icons.Outlined.Work
    "school" -> Icons.Outlined.School
    "bank" -> Icons.Outlined.AccountBalance
    "wallet" -> Icons.Outlined.AccountBalanceWallet
    "card" -> Icons.Outlined.CreditCard
    "cart" -> Icons.Outlined.ShoppingCart
    "gift" -> Icons.Outlined.CardGiftcard
    "game" -> Icons.Outlined.SportsEsports
    "music" -> Icons.Outlined.MusicNote
    "film" -> Icons.Outlined.Movie
    "camera" -> Icons.Outlined.PhotoCamera
    "book" -> Icons.AutoMirrored.Outlined.MenuBook
    "chat" -> Icons.Outlined.ChatBubbleOutline
    "mail" -> Icons.Outlined.MailOutline
    "phone" -> Icons.Outlined.PhoneAndroid
    "globe" -> Icons.Outlined.Public
    "cloud" -> Icons.Outlined.Cloud
    "server" -> Icons.Outlined.Dns
    "code" -> Icons.Outlined.Code
    "terminal" -> Icons.Outlined.Terminal
    "database" -> Icons.Outlined.Storage
    "key" -> Icons.Outlined.Key
    "shield" -> Icons.Outlined.Shield
    "lock" -> Icons.Outlined.Lock
    "wifi" -> Icons.Outlined.Wifi
    "home_iot" -> Icons.Outlined.Lightbulb
    "car" -> Icons.Outlined.DirectionsCar
    "plane" -> Icons.Outlined.Flight
    "health" -> Icons.Outlined.LocalHospital
    "government" -> Icons.Outlined.Gavel
    "crypto" -> Icons.Outlined.CurrencyBitcoin
    "folder" -> Icons.Outlined.FolderOpen
    "archive" -> Icons.Outlined.Inventory2
    else -> glyphIcon("Tag")
}

/** The colours a tag's icon can have (the library's palette, the same on every device), in the picker's order; read once. */
private val TagColorList: List<TagColor> by lazy { runCatching { tagColors() }.getOrDefault(emptyList()) }

/** A palette value (0xRRGGBB) as an opaque colour. */
private fun rgb(value: UInt): Color = Color(0xFF000000L or value.toLong())

/**
 * A tag's icon colour (its palette id) in the shade for the theme in use. Null for no colour or
 * an id this version doesn't know: the icon keeps its usual tint then.
 */
fun tagTint(id: String?): Color? {
    if (id.isNullOrEmpty()) return null
    val color = TagColorList.firstOrNull { it.id == id } ?: return null
    return rgb(if (Palette.light) color.light else color.dark)
}

/** The ids a tag's icon can be, in the picker's order; read once. */
private val TagIconIds: List<String> by lazy { runCatching { tagIconIds() }.getOrDefault(emptyList()) }

/**
 * The icons a tag can have, as a grid: the [current] one ringed in the accent, Default (the
 * tag glyph) to take it off. A choice is saved in the vault, which syncs it to the other devices.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TagIconSheet(path: String, current: String?, currentColor: String? = null, onClose: () -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    // `tag` is the default glyph itself: choosing it takes the icon off.
    val shown = current?.takeIf { it != "tag" }
    // Kept here: a colour is saved at once and the sheet stays open for the icon.
    var color by remember(path) { mutableStateOf(currentColor?.takeIf { tagTint(it) != null }) }
    fun paint(picked: String?) {
        if (picked == color) return
        try {
            setTagColor(path, picked)
            color = picked
            // Read again (the tree and the counts carry the colour) and synced soon.
            Session.reload()
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }
    fun choose(picked: String?) {
        val id = picked?.takeIf { it != "tag" }
        onClose()
        if (id == shown) return
        try {
            setTagIcon(path, id)
            // Read again (the tree and the counts carry the icon) and synced soon, as after a rename.
            Session.reload()
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = sheet,
        containerColor = Palette.Surface,
        contentColor = Palette.Text,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(stringResource(R.string.tag_icon_title), style = MaterialTheme.typography.titleLarge)
                    Text("#$path", color = Palette.Mute, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                QuietButton(stringResource(R.string.tag_icon_default), { choose(null) }, color = if (shown == null) Palette.AccentText else Palette.Dim)
            }
            TagColorRow(color, ::paint)
            TagIconGrid(shown, ::choose, tint = tagTint(color))
        }
    }
}

/**
 * Every icon a tag can have, six a row, [current] ringed in the accent (none, or an id this
 * version can't draw: the tag glyph). [onPick] gets the id (`tag` for the default glyph).
 */
@Composable
private fun TagIconGrid(current: String?, onPick: (String) -> Unit, tint: Color? = null) {
    val ids = remember { TagIconIds.ifEmpty { listOf("tag") } }
    // An id this version can't draw shows as the tag glyph, ringed: nothing else is.
    val ringed = current?.takeIf { it in ids } ?: "tag"
    val columns = 6
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ids.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { id -> IconChoice(tagGlyph(id), id == ringed, Modifier.weight(1f), tint) { onPick(id) } }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/**
 * The colours a tag's icon can have, as round swatches: Default (the icon's usual tint, no
 * colour) first, then the palette in the theme's shades; the [current] one ringed, with a check.
 * [onPick] gets the palette id, null for Default.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TagColorRow(current: String?, onPick: (String?) -> Unit) {
    // Read here (not the cached list) so the names follow the app's language.
    val palette = remember { runCatching { tagColors() }.getOrDefault(TagColorList) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.tag_color), color = Palette.Dim, style = MaterialTheme.typography.labelLarge)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ColorSwatch(Palette.Dim, stringResource(R.string.tag_color_default), current == null) { onPick(null) }
            palette.forEach { color ->
                ColorSwatch(rgb(if (Palette.light) color.light else color.dark), color.name, current == color.id) { onPick(color.id) }
            }
        }
    }
}

/** One colour to choose: a filled circle, ringed in the text colour with a check when [on]. */
@Composable
private fun ColorSwatch(color: Color, name: String, on: Boolean, onClick: () -> Unit) {
    Box(
        Modifier
            .size(40.dp)
            .clip(CircleShape)
            .selectable(selected = on, role = Role.RadioButton, onClick = onClick)
            .semantics { contentDescription = name }
            .border(2.dp, if (on) Palette.Text else Color.Transparent, CircleShape)
            .padding(5.dp)
            .clip(CircleShape)
            .background(color),
        contentAlignment = Alignment.Center,
    ) {
        // The theme's background reads on every shade: the palette is light on the dark theme, dark on the light one.
        if (on) Icon(Icons.Outlined.Check, null, tint = Palette.Background, modifier = Modifier.size(18.dp))
    }
}

/**
 * "New tag": a tag made on its own, with no item carrying it yet (it stays until deleted, and
 * syncs). Its name ([start] prefills it: `Parent/` for a tag inside another) and, if wanted, an
 * icon. A name already shown as a tag (any case) is refused in place. Made: [onCreated] gets its
 * path, to open its list.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NewTagSheet(start: String = "", onClose: () -> Unit, onCreated: (String) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var name by remember(start) { mutableStateOf(TextFieldValue(start, TextRange(start.length))) }
    var icon by remember { mutableStateOf<String?>(null) }
    var color by remember { mutableStateOf<String?>(null) }
    var exists by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    val path = remember(name.text) { runCatching { cleanTag(name.text) }.getOrDefault(name.text.trim()) }
    fun create() {
        if (path.isEmpty()) return
        try {
            // False: already a tag (from an item or made before), so nothing was added.
            if (!createTag(path)) {
                exists = true
                return
            }
            icon?.let { setTagIcon(path, it) }
            color?.let { setTagColor(path, it) }
            // Read again (the tree and the counts take the new tag in) and synced soon.
            Session.reload()
            onClose()
            onCreated(path)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = sheet,
        containerColor = Palette.Surface,
        contentColor = Palette.Text,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .imePadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.tag_new), style = MaterialTheme.typography.titleLarge)
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                OutlinedTextField(
                    value = name,
                    onValueChange = {
                        if (it.text != name.text) exists = false
                        name = it
                    },
                    label = { Text(stringResource(R.string.tag_name)) },
                    leadingIcon = { Icon(tagGlyph(icon), null, tint = tagTint(color) ?: Palette.Dim, modifier = Modifier.size(20.dp)) },
                    singleLine = true,
                    isError = exists,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { create() }),
                    colors = fieldColors(),
                    shape = FieldShape,
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
                Text(
                    if (exists) stringResource(R.string.tag_exists) else stringResource(R.string.tag_new_hint),
                    color = if (exists) Palette.Danger else Palette.Mute,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(start = 4.dp),
                )
            }
            TagColorRow(color) { color = it }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.tag_icon), color = Palette.Dim, style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
                QuietButton(stringResource(R.string.tag_icon_default), { icon = null }, color = if (icon == null) Palette.AccentText else Palette.Dim)
            }
            TagIconGrid(icon, { picked -> icon = picked.takeIf { it != "tag" } }, tint = tagTint(color))
            PrimaryButton(
                stringResource(R.string.tag_create),
                ::create,
                Modifier.fillMaxWidth().padding(top = 4.dp),
                enabled = path.isNotEmpty() && !exists,
            )
        }
    }
}

@Composable
private fun IconChoice(icon: ImageVector, on: Boolean, modifier: Modifier, tint: Color? = null, onClick: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Box(
        modifier
            .aspectRatio(1f)
            .clip(shape)
            .background(if (on) Palette.Accent.copy(alpha = 0.16f) else Palette.Field)
            .border(if (on) 2.dp else 1.dp, if (on) Palette.Accent else Palette.Line, shape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, null, tint = tint ?: if (on) Palette.AccentText else Palette.Dim, modifier = Modifier.size(22.dp))
    }
}
