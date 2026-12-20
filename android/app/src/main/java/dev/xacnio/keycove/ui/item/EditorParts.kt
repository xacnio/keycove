package dev.xacnio.keycove.ui.item

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Renewals
import dev.xacnio.keycove.ui.settings.rememberNotificationAsk
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.SectionLabel
import dev.xacnio.keycove.ui.fieldColors
import uniffi.keycove_mobile.cleanTag
import uniffi.keycove_mobile.renewalChoices
import uniffi.keycove_mobile.AppLinkInput
import uniffi.keycove_mobile.CustomFieldInput
import uniffi.keycove_mobile.FieldKindInfo
import uniffi.keycove_mobile.PlatformInfo
import uniffi.keycove_mobile.checkCustomField
import uniffi.keycove_mobile.queryMatches

/**
 * The editor's text field: label and hint, an eye for secrets, mono text, several lines, and
 * room for its own buttons ([actions]) after the eye.
 */
@Composable
internal fun EditField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    hint: String? = null,
    secret: Boolean = false,
    mono: Boolean = false,
    multiline: Boolean = false,
    keyboard: KeyboardType = KeyboardType.Text,
    capitalization: KeyboardCapitalization = KeyboardCapitalization.None,
    visual: VisualTransformation = VisualTransformation.None,
    error: String? = null,
    supporting: String? = null,
    onDone: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
) {
    var shown by rememberSaveable { mutableStateOf(false) }
    val masked = secret && !shown
    val type = when {
        !secret || multiline -> keyboard
        keyboard == KeyboardType.Number -> KeyboardType.NumberPassword
        else -> KeyboardType.Password
    }
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label) },
        placeholder = hint?.takeIf { it.isNotEmpty() && it != label }?.let { { Text(it, color = Palette.Mute, maxLines = if (multiline) 3 else 1) } },
        modifier = modifier.fillMaxWidth(),
        singleLine = !multiline,
        minLines = if (multiline) 3 else 1,
        maxLines = if (multiline) 14 else 1,
        shape = FieldShape,
        colors = fieldColors(),
        isError = error != null,
        supportingText = when {
            error != null -> { { Text(error, color = Palette.Danger) } }
            supporting != null -> { { Text(supporting, color = Palette.Mute) } }
            else -> null
        },
        textStyle = if (mono) TextStyle(fontFamily = GeistMono, fontSize = 15.sp, color = Palette.Text) else MaterialTheme.typography.bodyLarge,
        visualTransformation = if (masked) PasswordVisualTransformation() else visual,
        keyboardOptions = KeyboardOptions(
            keyboardType = type,
            imeAction = if (multiline) ImeAction.Default else if (onDone != null) ImeAction.Done else ImeAction.Next,
            autoCorrectEnabled = false,
            capitalization = capitalization,
        ),
        keyboardActions = KeyboardActions(onDone = { onDone?.invoke() }),
        trailingIcon = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (secret) {
                    IconButton(onClick = { shown = !shown }) {
                        Icon(
                            if (shown) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                            stringResource(if (shown) R.string.hide else R.string.show),
                            tint = Palette.Dim,
                        )
                    }
                }
                actions()
            }
        },
    )
}

/** A text button with an icon, for the small actions under a field. */
@Composable
internal fun SmallAction(text: String, icon: androidx.compose.ui.graphics.vector.ImageVector, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier
            .heightIn(min = 40.dp)
            .clip(RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(icon, null, tint = Palette.AccentText, modifier = Modifier.size(18.dp))
        Text(text, color = Palette.AccentText, style = MaterialTheme.typography.labelLarge)
    }
}

/** A short explanation under a control. */
@Composable
internal fun Hint(text: String, color: androidx.compose.ui.graphics.Color = Palette.Mute) {
    Text(text, color = color, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 4.dp))
}

/** The placeholder for a custom field's value, by its kind. */
@Composable
private fun valueHint(kind: String): String = when (kind) {
    "hidden" -> stringResource(R.string.itm_value_hidden)
    "multiline" -> stringResource(R.string.itm_value_multiline)
    "multiline_hidden" -> stringResource(R.string.itm_value_multiline_hidden)
    "url" -> "https://…"
    "email" -> stringResource(R.string.itm_value_email)
    "phone" -> stringResource(R.string.itm_value_phone)
    else -> stringResource(R.string.itm_value)
}

/** The person's own fields: name and value each, reordered with the arrows. */
@Composable
internal fun CustomFieldsEditor(
    fields: List<CustomFieldInput>,
    kinds: List<FieldKindInfo>,
    onChange: (List<CustomFieldInput>) -> Unit,
    onAdd: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (fields.isNotEmpty()) SectionLabel(stringResource(R.string.itm_custom_fields), Modifier.padding(top = 4.dp))
        fields.forEachIndexed { index, field ->
            val info = kinds.firstOrNull { it.key == field.kind }
            fun update(next: CustomFieldInput) = onChange(fields.toMutableList().also { it[index] = next })
            fun move(by: Int) = onChange(fields.toMutableList().also { java.util.Collections.swap(it, index, index + by) })
            Panel {
                Column(Modifier.padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(fieldKindIcon(field.kind), null, tint = Palette.Mute, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.size(8.dp))
                        Text(info?.label ?: field.kind, color = Palette.Mute, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
                        IconButton(onClick = { move(-1) }, enabled = index > 0) {
                            Icon(Icons.Outlined.ArrowUpward, stringResource(R.string.itm_move_up), tint = if (index > 0) Palette.Dim else Palette.Line)
                        }
                        IconButton(onClick = { move(1) }, enabled = index < fields.lastIndex) {
                            Icon(Icons.Outlined.ArrowDownward, stringResource(R.string.itm_move_down), tint = if (index < fields.lastIndex) Palette.Dim else Palette.Line)
                        }
                        IconButton(onClick = { onChange(fields.toMutableList().also { it.removeAt(index) }) }) {
                            Icon(Icons.Outlined.Delete, stringResource(R.string.itm_remove), tint = Palette.Dim)
                        }
                    }
                    Column(Modifier.padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        EditField(
                            field.name, { update(field.copy(name = it)) }, stringResource(R.string.itm_field_name),
                            capitalization = KeyboardCapitalization.Sentences,
                        )
                        // The library's words, the same text saving would refuse the field with.
                        val problem = remember(field.kind, field.name, field.value) {
                            if (field.value.isBlank()) null else checkCustomField(field.kind, field.name, field.value)
                        }
                        EditField(
                            field.value, { update(field.copy(value = it)) }, valueHint(field.kind),
                            secret = info?.hidden ?: false,
                            multiline = info?.multiline ?: false,
                            mono = info?.hidden ?: false,
                            keyboard = when (field.kind) {
                                "url" -> KeyboardType.Uri
                                "email" -> KeyboardType.Email
                                "phone" -> KeyboardType.Phone
                                else -> KeyboardType.Text
                            },
                            error = problem,
                        )
                    }
                }
            }
        }
        SmallAction(stringResource(R.string.itm_add_field), Icons.Outlined.Add, onAdd)
    }
}

/** The "add a field" sheet's list of kinds. */
@Composable
internal fun FieldKindPicker(kinds: List<FieldKindInfo>, onPick: (FieldKindInfo) -> Unit) {
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp)) {
        Text(
            stringResource(R.string.itm_field_type_q),
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
        )
        kinds.forEach { kind ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 56.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .clickable { onPick(kind) }
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Icon(fieldKindIcon(kind.key), null, tint = Palette.AccentText)
                Text(kind.label, style = MaterialTheme.typography.bodyLarge)
            }
        }
        Spacer(Modifier.height(16.dp))
    }
}

/** Tags as chips, with a field to add more and the vault's other tags as suggestions. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TagsEditor(tags: List<String>, known: List<String>, onChange: (List<String>) -> Unit) {
    var typed by rememberSaveable { mutableStateOf("") }
    fun add(tag: String) {
        // Cleaned as the library keeps it: `Work / Servers` becomes `Work/Servers`.
        val clean = cleanTag(tag.trim().removePrefix("#"))
        if (clean.isNotEmpty() && tags.none { it.equals(clean, ignoreCase = true) }) onChange(tags + clean)
        typed = ""
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionLabel(stringResource(R.string.itm_tags), Modifier.padding(top = 4.dp))
        if (tags.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                tags.forEach { tag ->
                    Row(
                        Modifier
                            .heightIn(min = 36.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(Palette.Accent.copy(alpha = 0.16f))
                            .clickable { onChange(tags - tag) }
                            .padding(start = 12.dp, end = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text("#$tag", style = MaterialTheme.typography.labelLarge)
                        Icon(Icons.Outlined.Close, stringResource(R.string.itm_remove), tint = Palette.Dim, modifier = Modifier.size(16.dp))
                    }
                }
            }
        }
        EditField(
            typed, { text -> if (text.endsWith(",")) add(text.dropLast(1)) else typed = text },
            stringResource(R.string.itm_add_tag),
            onDone = { add(typed) },
            actions = {
                if (typed.isNotBlank()) {
                    IconButton(onClick = { add(typed) }) { Icon(Icons.Outlined.Add, stringResource(R.string.itm_add), tint = Palette.AccentText) }
                }
            },
        )
        Hint(stringResource(R.string.tag_hint))
        val suggestions = known.filter { tag -> tags.none { it.equals(tag, ignoreCase = true) } && queryMatches(typed, listOf(tag)) }.take(10)
        if (suggestions.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                suggestions.forEach { tag -> ChoiceChip("#$tag", false, { add(tag) }) }
            }
        }
    }
}

/**
 * The renewal reminder: off, or every so many days (the library's choices). Every kind has it;
 * changing the password starts the count again.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun RenewalChoice(days: UInt?, onChange: (UInt?) -> Unit) {
    val choices = remember { renewalChoices() }
    val context = LocalContext.current
    // The first reminder set while renewal notifications are on: Android 13+ asks to allow them.
    val ask = rememberNotificationAsk()
    fun choose(every: UInt?) {
        onChange(every)
        if (every != null && Renewals.shouldAskForItem(context)) ask()
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionLabel(stringResource(R.string.renewal), Modifier.padding(top = 4.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ChoiceChip(stringResource(R.string.renewal_off), days == null, { choose(null) })
            // A value set elsewhere that is not one of the choices still shows, chosen.
            (choices + listOfNotNull(days?.takeIf { it !in choices })).forEach { every ->
                ChoiceChip(stringResource(R.string.renewal_every, every.toInt()), days == every, { choose(every) })
            }
        }
        Hint(stringResource(R.string.renewal_hint))
    }
}

/** A login's app links: listed, removed with the cross; added in a sheet. */
@Composable
internal fun AppsEditor(apps: List<AppLinkInput>, platforms: List<PlatformInfo>, onChange: (List<AppLinkInput>) -> Unit, onAdd: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        SectionLabel(stringResource(R.string.itm_apps), Modifier.padding(top = 4.dp))
        Hint(stringResource(R.string.itm_apps_text))
        if (apps.isNotEmpty()) {
            Panel {
                apps.forEachIndexed { index, link ->
                    val platform = platforms.firstOrNull { it.key == link.platform }
                    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                            Text(link.name.ifBlank { link.id.ifBlank { link.title } }, style = MaterialTheme.typography.bodyLarge)
                            val parts = listOfNotNull(
                                platform?.label ?: link.platform,
                                link.id.takeIf { it.isNotBlank() && link.name.isNotBlank() },
                                link.title.takeIf { it.isNotBlank() }?.let { stringResource(R.string.itm_title_contains, it) },
                            )
                            Text(parts.joinToString(" · "), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                        }
                        IconButton(onClick = { onChange(apps.toMutableList().also { it.removeAt(index) }) }) {
                            Icon(Icons.Outlined.Close, stringResource(R.string.itm_remove), tint = Palette.Dim)
                        }
                    }
                }
            }
        }
        SmallAction(stringResource(R.string.itm_add_app), Icons.Outlined.Add, onAdd)
    }
}

/** The sheet that adds an app link: platform, its app ID, a window title (desktop), a name. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AddAppForm(platforms: List<PlatformInfo>, onAdd: (AppLinkInput) -> Unit) {
    var platform by remember { mutableStateOf(platforms.firstOrNull { it.key == "android" } ?: platforms.firstOrNull()) }
    var id by remember { mutableStateOf("") }
    var title by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    val needId = stringResource(R.string.itm_app_id_needed)
    val needIdOrTitle = stringResource(R.string.itm_app_id_or_title)
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.itm_add_app), style = MaterialTheme.typography.titleMedium)
        SectionLabel(stringResource(R.string.itm_platform))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            platforms.forEach { option ->
                ChoiceChip(option.label, platform?.key == option.key, {
                    platform = option
                    error = null
                })
            }
        }
        val current = platform
        EditField(id, { id = it.trim(); error = null }, current?.idLabel ?: "ID", hint = current?.idExample, mono = true, error = error)
        if (current?.hasWindows == true) {
            EditField(title, { title = it; error = null }, stringResource(R.string.itm_app_title), hint = stringResource(R.string.itm_app_title_hint))
            Hint(stringResource(R.string.itm_app_title_text))
        }
        EditField(name, { name = it }, stringResource(R.string.itm_app_name), hint = stringResource(R.string.itm_app_name_hint), capitalization = KeyboardCapitalization.Words)
        PrimaryButton(stringResource(R.string.itm_add), {
            val windows = current?.hasWindows == true
            when {
                current == null -> Unit
                id.isBlank() && (!windows || title.isBlank()) -> error = if (windows) needIdOrTitle else needId
                else -> onAdd(AppLinkInput(current.key, id.trim(), if (windows) title.trim() else "", name.trim()))
            }
        }, Modifier.fillMaxWidth())
        Spacer(Modifier.height(12.dp))
    }
}
