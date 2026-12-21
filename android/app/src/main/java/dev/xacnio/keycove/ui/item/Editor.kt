package dev.xacnio.keycove.ui.item

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Science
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
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.SectionLabel
import dev.xacnio.keycove.ui.StrengthBar
import dev.xacnio.keycove.ui.SwitchRow
import dev.xacnio.keycove.ui.home.KindSheet
import dev.xacnio.keycove.ui.home.kindColor
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.CardInfo
import uniffi.keycove_mobile.EditorField
import uniffi.keycove_mobile.FormProblem
import uniffi.keycove_mobile.ItemInput
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.KindInfo
import uniffi.keycove_mobile.cardInfo
import uniffi.keycove_mobile.cardInputOk
import uniffi.keycove_mobile.cardKinds
import uniffi.keycove_mobile.certificateInfo
import uniffi.keycove_mobile.checkRecoveryPhrase
import uniffi.keycove_mobile.connectionCommand
import uniffi.keycove_mobile.defaultPort
import uniffi.keycove_mobile.fieldKinds
import uniffi.keycove_mobile.generateSshKey
import uniffi.keycove_mobile.inspectSshKey
import uniffi.keycove_mobile.itemFull
import uniffi.keycove_mobile.itemProblem
import uniffi.keycove_mobile.keyFileText
import uniffi.keycove_mobile.kindInfo
import uniffi.keycove_mobile.newItem
import uniffi.keycove_mobile.newItemForSite
import uniffi.keycove_mobile.switchItemKind
import uniffi.keycove_mobile.tidyItem
import uniffi.keycove_mobile.passwordRating
import uniffi.keycove_mobile.platforms
import uniffi.keycove_mobile.readJsonKey
import uniffi.keycove_mobile.saveItem
import uniffi.keycove_mobile.siteDomain
import uniffi.keycove_mobile.tagTree
import uniffi.keycove_mobile.tags
import uniffi.keycove_mobile.tidyCardExpiry
import uniffi.keycove_mobile.hostOf

/** Key files bigger than this are refused, as in the library. */
private const val MAX_FILE = 1024 * 1024

/** Groups a card number's digits as its network prints them, keeping the stored digits bare. */
private object CardNumberGrouping : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val digits = text.text
        if (digits.isEmpty() || digits.any { !it.isDigit() }) return TransformedText(text, OffsetMapping.Identity)
        val formatted = runCatching { cardInfo(digits, "").formatted }.getOrDefault(digits)
        if (formatted.count { it.isDigit() } != digits.length) return TransformedText(text, OffsetMapping.Identity)
        val positions = IntArray(digits.length)
        var seen = 0
        formatted.forEachIndexed { index, c -> if (c.isDigit()) positions[seen++] = index }
        val mapping = object : OffsetMapping {
            override fun originalToTransformed(offset: Int): Int = if (offset <= 0) 0 else positions[minOf(offset, digits.length) - 1] + 1
            override fun transformedToOriginal(offset: Int): Int = formatted.take(offset.coerceIn(0, formatted.length)).count { it.isDigit() }
        }
        return TransformedText(AnnotatedString(formatted), mapping)
    }
}

private fun keyboardFor(kind: String, key: String): KeyboardType = when (key) {
    "card.number", "card.expiry", "card.cvv", "card.pin", "value.port" -> KeyboardType.Number
    "url" -> KeyboardType.Uri
    "identity.email", "value.email" -> KeyboardType.Email
    "identity.phone" -> KeyboardType.Phone
    "username" -> if (kind == "login") KeyboardType.Email else KeyboardType.Text
    else -> KeyboardType.Text
}

private fun capitalizationFor(key: String): KeyboardCapitalization = when (key) {
    "title", "identity.full_name", "identity.city", "identity.country", "identity.address", "value.licensed_to", "value.network" -> KeyboardCapitalization.Words
    "card.holder" -> KeyboardCapitalization.Characters
    "notes" -> KeyboardCapitalization.Sentences
    else -> KeyboardCapitalization.None
}

/** A picked file's name and bytes; null bytes when it is too large. */
private fun readPicked(context: Context, uri: Uri): Pair<String, ByteArray?> {
    val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) cursor.getString(0) else null
    }.orEmpty()
    val bytes = context.contentResolver.openInputStream(uri)?.use { stream ->
        val buffer = java.io.ByteArrayOutputStream()
        val chunk = ByteArray(16 * 1024)
        while (true) {
            val read = stream.read(chunk)
            if (read < 0) break
            buffer.write(chunk, 0, read)
            if (buffer.size() > MAX_FILE) return name to null
        }
        buffer.toByteArray()
    } ?: ByteArray(0)
    return name to bytes
}

/** What [saveForm] did: saved (the item's id), or refused for a field the library names. */
internal sealed interface SaveOutcome {
    data class Saved(val id: String) : SaveOutcome
    data class Refused(val problem: FormProblem) : SaveOutcome
}

/**
 * Saves an item form as the editor does: the library checks it first (`itemProblem`, so the
 * failing field can be marked), then saves it (linking a site icon another login has, no
 * network) and the list is read again. Throws [KeycoveException] when saving fails. The
 * floating tab's quick "Add login" sheet saves through this too.
 */
internal suspend fun saveForm(form: ItemInput): SaveOutcome {
    val refused = Session.work { itemProblem(form) }
    if (refused != null) return SaveOutcome.Refused(refused)
    val saved = Session.work { saveItem(form) }
    Session.reload()
    return SaveOutcome.Saved(saved)
}

/**
 * The editor for every kind, driven by the kind's `EditorField`s as the desktop's form is:
 * a new item of [kind] when [id] is null, otherwise the saved item.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ItemEditor(
    id: String?,
    kind: String?,
    onDone: (String?) -> Unit,
    site: String? = null,
    preset: ItemInput? = null,
    tag: String? = null,
    favorite: Boolean = false,
) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    var form by remember { mutableStateOf<ItemInput?>(null) }
    var original by remember { mutableStateOf<ItemInput?>(null) }
    var loadError by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    // The field the library refused the form for (`FormProblem.key`), marked under it.
    var problem by remember { mutableStateOf<FormProblem?>(null) }
    var busy by remember { mutableStateOf(false) }
    var generator by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<String?>(null) }
    var confirmDiscard by remember { mutableStateOf(false) }
    var autoTitle by remember { mutableStateOf<String?>(null) }
    var working by remember { mutableStateOf(false) }
    LaunchedEffect(id, kind) {
        try {
            // Another account for a site: the library names it as the site's logins and gives it their address.
            val start = Session.work {
                tidyItem(
                    when {
                        id != null -> itemFull(id).input
                        site != null -> newItemForSite(site)
                        // A new item filled in by whoever opened the editor (the floating tab's "Add login").
                        preset != null -> preset
                        // From a tag's list: the new item carries that tag; from Favorites it starts as one.
                        else -> newItem(kind ?: "login").let { item -> if (tag == null) item else item.copy(tags = item.tags + tag) }
                            .let { item -> if (favorite) item.copy(favorite = true) else item }
                    },
                )
            }
            form = start
            original = start
        } catch (failed: KeycoveException) {
            loadError = failed.message
        }
    }
    val fieldKinds = remember { fieldKinds() }
    val platforms = remember { platforms() }
    // Every tag path in use, the levels above them too (`Work` for `Work/Servers`), to suggest while typing.
    val knownTags = remember {
        val paths = runCatching { tagTree().map { it.path } }.getOrDefault(emptyList()) + runCatching { tags() }.getOrDefault(emptyList())
        paths.distinctBy { it.lowercase() }
    }
    // Compared as saving would keep them (the library's tidying), so stray spaces aren't "changes".
    val tidyForm = remember(form) { form?.let { runCatching { tidyItem(it) }.getOrDefault(it) } }
    val tidyOriginal = remember(original) { original?.let { runCatching { tidyItem(it) }.getOrDefault(it) } }
    val dirty = form != null && tidyForm != tidyOriginal
    val leave = {
        if (dirty) confirmDiscard = true else onDone(null)
    }
    BackHandler(onBack = leave)

    var fileFor by remember { mutableStateOf<String?>(null) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val key = fileFor
        fileFor = null
        if (uri == null || key == null) return@rememberLauncherForActivityResult
        val certificate = form?.kind == "certificate" && key != "value.private_key"
        scope.launch {
            try {
                val (name, bytes) = Session.work { readPicked(context, uri) }
                if (bytes == null) {
                    toast(context.getString(R.string.itm_file_too_large))
                    return@launch
                }
                val extension = name.substringAfterLast('.', "").lowercase()
                val text = Session.work { keyFileText(bytes, extension, certificate) }
                form = form?.write(key, text)
            } catch (failed: KeycoveException) {
                toast(context.getString(R.string.itm_file_failed, failed.message.orEmpty()))
            } catch (failed: Exception) {
                toast(context.getString(R.string.itm_file_failed, failed.message.orEmpty()))
            }
        }
    }

    fun switchKind(next: String) {
        val current = form ?: return
        if (current.kind == next) return
        val clean = tidyForm == tidyOriginal
        // The library keeps what the new kind has a place for (title, notes, own fields, tags…).
        val moved = runCatching { switchItemKind(current, next) }.getOrNull() ?: return
        form = moved
        if (clean) original = moved
        autoTitle = null
        error = null
        problem = null
    }

    // The library checks the form (own fields included) and says what is wrong, in its own words.
    fun save() {
        val current = form ?: return
        busy = true
        error = null
        problem = null
        scope.launch {
            try {
                when (val outcome = saveForm(current)) {
                    is SaveOutcome.Refused -> {
                        problem = outcome.problem
                        error = outcome.problem.message
                        busy = false
                    }
                    is SaveOutcome.Saved -> onDone(outcome.id)
                }
            } catch (failed: KeycoveException) {
                error = failed.message
                busy = false
            }
        }
    }

    Box(Modifier.fillMaxSize()) {
        Backdrop {
            Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
                ItemTopBar(leave, stringResource(if (id == null) R.string.itm_new_item else R.string.itm_edit_item))
                val current = form
                if (current == null) {
                    Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                        if (loadError != null) {
                            Text(loadError.orEmpty(), color = Palette.Dim, modifier = Modifier.padding(32.dp))
                        } else {
                            CircularProgressIndicator(color = Palette.Accent)
                        }
                    }
                    return@Column
                }
                val info = remember(current.kind) { kindInfo(current.kind) }
                Column(
                    Modifier
                        .fillMaxWidth()
                        .weight(1f)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (id == null && info != null) KindButton(info) { sheet = "kind" }
                    if (info != null) {
                        EditorFields(
                            form = current,
                            info = info,
                            onForm = {
                                form = it
                                error = null
                                problem = null
                            },
                            autoTitle = autoTitle,
                            onAutoTitle = { autoTitle = it },
                            onGenerate = { generator = true },
                            onLoadFile = { key ->
                                fileFor = key
                                picker.launch(arrayOf("*/*"))
                            },
                            onSheet = { sheet = it },
                            fieldKinds = fieldKinds,
                            platforms = platforms,
                            knownTags = knownTags,
                            working = working,
                            problem = problem,
                            onSshKey = { type ->
                                working = true
                                scope.launch {
                                    try {
                                        val made = Session.work { generateSshKey(type, current.title.trim(), current.password) }
                                        form = form?.write("value.private_key", made.privateKey)?.write("value.public_key", made.info.publicKey)
                                    } catch (failed: KeycoveException) {
                                        toast(failed.message.orEmpty())
                                    } finally {
                                        working = false
                                    }
                                }
                            },
                        )
                    }
                    Spacer(Modifier.height(16.dp))
                }
                HorizontalDivider(color = Palette.Line, thickness = 1.dp)
                Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    error?.let { Banner(it, Palette.Danger, Icons.Outlined.ErrorOutline) }
                    PrimaryButton(stringResource(R.string.save), ::save, Modifier.fillMaxWidth(), busy = busy)
                }
            }
        }
        when (sheet) {
            "kind" -> KindSheet(form?.kind.orEmpty(), onPick = ::switchKind, onClosed = { sheet = null })
            "field" -> BottomSheet(onClosed = { sheet = null }) { close ->
                FieldKindPicker(fieldKinds) { picked ->
                    form = form?.let { it.copy(customFields = it.customFields + uniffi.keycove_mobile.CustomFieldInput("", "", picked.key)) }
                    close()
                }
            }
            "app" -> BottomSheet(onClosed = { sheet = null }, height = 0.85f) { close ->
                AddAppSheet(form?.apps.orEmpty(), platforms) { link ->
                    form = form?.withApp(link)
                    close()
                }
            }
        }
    }
    if (generator) {
        PasswordGeneratorSheet(onDismiss = { generator = false }) { password ->
            form = form?.copy(password = password)
            generator = false
        }
    }
    if (confirmDiscard) {
        AlertDialog(
            onDismissRequest = { confirmDiscard = false },
            title = { Text(stringResource(R.string.itm_discard_q)) },
            text = { Text(stringResource(R.string.itm_discard_text)) },
            confirmButton = {
                QuietButton(stringResource(R.string.itm_discard), {
                    confirmDiscard = false
                    onDone(null)
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.itm_keep_editing), { confirmDiscard = false }, color = Palette.Dim) },
            containerColor = Palette.Surface,
        )
    }
}

/** What a new item is: its kind's glyph and name; a tap brings up every kind in a sheet. */
@Composable
private fun KindButton(info: KindInfo, onClick: () -> Unit) {
    val shape = RoundedCornerShape(16.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .glass(shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(glyphIcon(info.glyph), null, tint = Palette.Dim, modifier = Modifier.padding(horizontal = 4.dp).size(22.dp))
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.itm_kind), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
            Text(info.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(stringResource(R.string.itm_change_kind), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge)
        Icon(Icons.Outlined.ExpandMore, null, tint = Palette.AccentText, modifier = Modifier.size(20.dp))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EditorFields(
    form: ItemInput,
    info: KindInfo,
    onForm: (ItemInput) -> Unit,
    autoTitle: String?,
    onAutoTitle: (String?) -> Unit,
    onGenerate: () -> Unit,
    onLoadFile: (String) -> Unit,
    onSheet: (String) -> Unit,
    fieldKinds: List<uniffi.keycove_mobile.FieldKindInfo>,
    platforms: List<uniffi.keycove_mobile.PlatformInfo>,
    knownTags: List<String>,
    working: Boolean,
    problem: FormProblem?,
    onSshKey: (String) -> Unit,
) {
    val protocol = form.read("value.protocol")
    val digits = form.card.number
    val found: CardInfo? = if (info.usesCard) remember(digits, form.title) { cardInfo(digits, form.title) } else null
    val kindOptions = remember { cardKinds() }
    for (field in info.fields) {
        if (field.protocols.isNotEmpty() && protocol !in field.protocols) continue
        val marked = problem?.takeIf { it.key == field.key }?.message
        key(form.kind, field.key) { FormRow(field, form, info, onForm, autoTitle, onAutoTitle, onGenerate, onLoadFile, onSheet, fieldKinds, platforms, knownTags, working, onSshKey, found, kindOptions, protocol, marked) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FormRow(
    field: EditorField,
    form: ItemInput,
    info: KindInfo,
    onForm: (ItemInput) -> Unit,
    autoTitle: String?,
    onAutoTitle: (String?) -> Unit,
    onGenerate: () -> Unit,
    onLoadFile: (String) -> Unit,
    onSheet: (String) -> Unit,
    fieldKinds: List<uniffi.keycove_mobile.FieldKindInfo>,
    platforms: List<uniffi.keycove_mobile.PlatformInfo>,
    knownTags: List<String>,
    working: Boolean,
    onSshKey: (String) -> Unit,
    found: CardInfo?,
    kindOptions: List<uniffi.keycove_mobile.CardKindOption>,
    protocol: String,
    /** What the library refused this field for, shown under it. */
    marked: String?,
) {
    when {
        field.key == "notes" -> {
            if (form.kind == "server") ConnectionPreview(form)
            CustomFieldsEditor(form.customFields, fieldKinds, { onForm(form.copy(customFields = it)) }, { onSheet("field") })
            ValueField(field, form, onForm, null, onGenerate, onLoadFile, marked)
            TagsEditor(form.tags, knownTags) { onForm(form.copy(tags = it)) }
            RenewalChoice(form.renewEveryDays) { onForm(form.copy(renewEveryDays = it)) }
        }
        // A long list (a server's protocol) is a menu, grouped, rather than a wall of chips.
        field.style == "choice" && field.options.size > 4 -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionLabel(field.label, Modifier.padding(top = 4.dp))
            ChoiceMenu(field, form.read(field.key)) { onForm(form.write(field.key, it)) }
        }
        field.style == "choice" -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionLabel(field.label, Modifier.padding(top = 4.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                field.options.forEach { option ->
                    ChoiceChip(option.label, form.read(field.key) == option.key, { onForm(form.write(field.key, option.key)) })
                }
            }
        }
        field.key == "url" -> {
            UrlsEditor(field, form, onForm)
            marked?.let { Hint(it, Palette.Danger) }
            if (info.usesUrlMatch) UrlMatchChoice(form, onForm)
            if (info.usesAutofill) {
                SwitchRow(
                    stringResource(R.string.itm_autofill),
                    form.autofill,
                    stringResource(if (form.autofill) R.string.itm_autofill_on_text else R.string.itm_autofill_off_text),
                ) { onForm(form.copy(autofill = it)) }
            }
            if (info.usesApps) AppsEditor(form.apps, platforms, { onForm(form.copy(apps = it)) }, { onSheet("app") })
        }
        field.key == "card.number" && found != null -> {
            CardPreview(form, found, kindOptions)
            ValueField(field, form, { next ->
                // A title the number filled in follows the number until it is typed over.
                val suggested = runCatching { cardInfo(next.card.number, "").suggestedTitle }.getOrNull()
                val title = next.title
                if (title.isEmpty() || title == autoTitle) {
                    onAutoTitle(suggested)
                    onForm(next.copy(title = suggested ?: if (title == autoTitle) "" else title))
                } else {
                    onForm(next)
                }
            }, null, onGenerate, onLoadFile, marked)
            found.warning?.let { Hint(it, Palette.Warn) }
            CardTypeChoice(form, found, kindOptions, onForm)
        }
        field.key == "title" -> {
            ValueField(field, form, onForm, null, onGenerate, onLoadFile, marked)
            if (info.usesCard && autoTitle != null && form.title == autoTitle) Hint(stringResource(R.string.itm_title_from_card))
        }
        else -> {
            val hint = if (field.key == "value.port") defaultPort(protocol)?.toString() else null
            ValueField(field, form, onForm, hint, onGenerate, onLoadFile, marked)
            FieldExtras(field, form, working, onSshKey)
        }
    }
}

/** One text field of the form, with its filter, keyboard and buttons. */
@Composable
private fun ValueField(
    field: EditorField,
    form: ItemInput,
    onForm: (ItemInput) -> Unit,
    hint: String?,
    onGenerate: () -> Unit,
    onLoadFile: (String) -> Unit,
    error: String? = null,
) {
    val value = form.read(field.key)
    Column {
        EditField(
            value = value,
            onChange = change@{ typed ->
                val text = when (field.input) {
                    "" -> if (field.key == "value.port") typed.filter { it.isDigit() }.take(5) else typed
                    "card_number" -> if (cardInputOk(field.input, typed)) typed.filter { it.isDigit() } else return@change
                    "card_expiry" -> if (cardInputOk(field.input, typed)) tidyCardExpiry(typed, typed.length > value.length) ?: typed else return@change
                    else -> if (cardInputOk(field.input, typed)) typed else return@change
                }
                onForm(form.write(field.key, text))
            },
            label = field.label,
            hint = hint ?: field.hint,
            secret = field.hidden,
            mono = field.mono,
            multiline = field.multiline,
            keyboard = keyboardFor(form.kind, field.key),
            capitalization = capitalizationFor(field.key),
            visual = if (field.input == "card_number") CardNumberGrouping else VisualTransformation.None,
            error = error,
            actions = {
                if (field.generate) {
                    IconButton(onClick = onGenerate) { Icon(Icons.Outlined.AutoAwesome, stringResource(R.string.generate), tint = Palette.AccentText) }
                }
            },
        )
        if (field.loadsFile) {
            SmallAction(stringResource(R.string.itm_load_file), Icons.Outlined.FolderOpen, { onLoadFile(field.key) })
        }
        if (field.key == "password" && value.isNotEmpty() && form.kind !in setOf("wallet", "certificate", "ssh_key")) {
            val rating = remember(value) { passwordRating(value) }
            StrengthBar(rating, Modifier.padding(top = 6.dp, start = 4.dp, end = 4.dp))
        }
    }
}

/** What Keycove reads from a value while it is typed: key type, phrase check, certificate. */
@Composable
private fun FieldExtras(field: EditorField, form: ItemInput, working: Boolean, onSshKey: (String) -> Unit) {
    val value = form.read(field.key)
    when {
        form.kind == "ssh_key" && field.key == "value.private_key" -> {
            if (value.isBlank()) {
                if (working) {
                    Hint(stringResource(R.string.itm_working))
                } else {
                    FlowRowActions {
                        SmallAction(stringResource(R.string.itm_ssh_ed25519), Icons.Outlined.Key, { onSshKey("ed25519") })
                        SmallAction(stringResource(R.string.itm_ssh_pq), Icons.Outlined.Science, { onSshKey("post_quantum") })
                    }
                    Hint(stringResource(R.string.itm_ssh_pq_text))
                }
            } else {
                val passphrase = form.password
                val ssh by produceState<uniffi.keycove_mobile.SshKeyInfo?>(null, value, passphrase) {
                    delay(300)
                    this.value = runCatching { Session.work { inspectSshKey(value, passphrase) } }.getOrNull()
                }
                ssh?.let { key ->
                    when {
                        key.unreadable -> Hint(stringResource(R.string.itm_ssh_unreadable), Palette.Warn)
                        key.fingerprint.isEmpty() && key.encrypted -> Hint(stringResource(R.string.itm_ssh_encrypted), Palette.Warn)
                        else -> Hint(listOf(key.keyType, key.fingerprint).filter { it.isNotEmpty() }.joinToString(" · "), Palette.Dim)
                    }
                }
            }
        }
        form.kind == "wallet" && field.key == "value.seed" && value.isNotBlank() -> {
            val check = remember(value) { checkRecoveryPhrase(value) }
            val message = check.message
            if (check.state != "not_english" && message != null) Hint(message, if (check.state == "valid") Palette.Success else Palette.Warn)
        }
        form.kind == "api_key" && field.key == "value.json" && value.isNotBlank() -> {
            val read = remember(value) { runCatching { readJsonKey(value) } }
            val key = read.getOrNull()
            when {
                read.isFailure -> Hint((read.exceptionOrNull() as? KeycoveException)?.message.orEmpty(), Palette.Warn)
                key != null -> Hint(listOf(key.kind, key.project, key.account).filter { it.isNotEmpty() }.joinToString(" · "), Palette.Dim)
            }
        }
        form.kind == "certificate" && field.key == "value.certificate" && value.isNotBlank() -> {
            val chain = form.read("value.chain")
            val privateKey = form.read("value.private_key")
            val password = form.password
            val cert by produceState<uniffi.keycove_mobile.CertificateInfo?>(null, value, chain, privateKey, password) {
                delay(300)
                this.value = runCatching { Session.work { certificateInfo(value, chain, privateKey, password) } }.getOrNull()
            }
            cert?.let { info ->
                val problem = info.error
                if (problem != null) {
                    Hint(problem, Palette.Warn)
                } else {
                    Column(Modifier.padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(info.subject, style = MaterialTheme.typography.bodyMedium)
                        val color = when (info.validity) {
                            "valid" -> Palette.Success
                            "expired" -> Palette.Danger
                            else -> Palette.Warn
                        }
                        Text(info.validityLabel, color = color, style = MaterialTheme.typography.bodySmall)
                        info.keyCheckLabel?.let { label ->
                            val keyColor = when (info.keyCheck) {
                                "matches" -> Palette.Success
                                "mismatch" -> Palette.Danger
                                "needs_password" -> Palette.Warn
                                else -> Palette.Mute
                            }
                            Text(label, color = keyColor, style = MaterialTheme.typography.bodySmall)
                        }
                        if (info.names.isNotEmpty()) Text(info.names.joinToString(", "), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FlowRowActions(content: @Composable () -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) { content() }
}

/** The command that opens the server, as it will be saved. */
@Composable
private fun ConnectionPreview(form: ItemInput) {
    val command = remember(form) {
        connectionCommand(
            form.read("value.protocol"),
            form.read("value.host"),
            form.read("value.port").toIntOrNull()?.takeIf { it in 1..65535 }?.toUShort(),
            form.username,
            form.read("value.database"),
        )
    }
    if (command.isNullOrBlank()) return
    Column(Modifier.padding(horizontal = 4.dp)) {
        Text(stringResource(R.string.itm_connection), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        Text(command, fontFamily = GeistMono, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
    }
}

/** A login's addresses, one field each. */
@Composable
private fun UrlsEditor(field: EditorField, form: ItemInput, onForm: (ItemInput) -> Unit) {
    val urls = form.urls.ifEmpty { listOf("") }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        urls.forEachIndexed { index, url ->
            EditField(
                value = url,
                onChange = { typed -> onForm(form.copy(urls = urls.toMutableList().also { it[index] = typed.trim() })) },
                label = field.label,
                hint = field.hint,
                keyboard = KeyboardType.Uri,
                actions = {
                    if (urls.size > 1 || url.isNotEmpty()) {
                        IconButton(onClick = { onForm(form.copy(urls = urls.toMutableList().also { it.removeAt(index) })) }) {
                            Icon(Icons.Outlined.Close, stringResource(R.string.itm_remove), tint = Palette.Dim)
                        }
                    }
                },
            )
        }
        if (urls.last().isNotBlank()) {
            SmallAction(stringResource(R.string.itm_add_website), Icons.Outlined.Add, { onForm(form.copy(urls = urls + "")) })
        }
    }
}

/** Browser matching for a login: whole domain, this host, or pages under the exact address. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun UrlMatchChoice(form: ItemInput, onForm: (ItemInput) -> Unit) {
    val first = form.urls.firstOrNull { it.isNotBlank() }.orEmpty()
    val domain = remember(first) { if (first.isEmpty()) "" else runCatching { siteDomain(first) }.getOrDefault("") }
    val host = remember(first) { hostOf(first) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionLabel(stringResource(R.string.itm_browser_matching), Modifier.padding(top = 4.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("domain" to R.string.itm_match_domain, "host" to R.string.itm_match_host, "url" to R.string.itm_match_url).forEach { (key, label) ->
                ChoiceChip(stringResource(label), form.urlMatch == key, { onForm(form.copy(urlMatch = key)) })
            }
        }
        Hint(
            when (form.urlMatch) {
                "host" -> if (host.isNotEmpty()) stringResource(R.string.itm_match_host_text, host) else stringResource(R.string.itm_match_host_any)
                "url" -> stringResource(R.string.itm_match_url_text)
                else -> if (domain.isNotEmpty()) stringResource(R.string.itm_match_domain_text, domain) else stringResource(R.string.itm_match_domain_any)
            },
        )
    }
}

/** The card's picture, drawn live from what is typed. */
@Composable
private fun CardPreview(form: ItemInput, found: CardInfo, kindOptions: List<uniffi.keycove_mobile.CardKindOption>) {
    val kind = form.card.kind ?: found.kind
    val virtual = form.card.virtualCard ?: found.virtualCard
    val parts = listOfNotNull(
        found.product,
        kindOptions.firstOrNull { it.key == kind }?.label ?: found.kindLabel,
        if (found.business) stringResource(R.string.itm_business) else null,
        if (virtual) stringResource(R.string.itm_virtual) else null,
    )
    val look = CardLook(found.colors, found.issuer, parts.joinToString(" · "), found.network, found.networkKey)
    CardFront(look, form.card.number, found.formatted, form.card.holder, form.card.expiry, reveal = true, modifier = Modifier.padding(bottom = 4.dp))
}

/** The card's kind and the virtual switch: read from the number, open to correction. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CardTypeChoice(form: ItemInput, found: CardInfo, kindOptions: List<uniffi.keycove_mobile.CardKindOption>, onForm: (ItemInput) -> Unit) {
    val kind = form.card.kind ?: found.kind
    val virtual = form.card.virtualCard ?: found.virtualCard
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionLabel(stringResource(R.string.itm_card_type), Modifier.padding(top = 4.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            kindOptions.forEach { option ->
                ChoiceChip(option.label, kind == option.key, {
                    // Kept only where it differs from what the number says.
                    onForm(form.copy(card = form.card.copy(kind = option.key.takeIf { it != found.kind })))
                })
            }
        }
        SwitchRow(stringResource(R.string.itm_virtual_card), virtual) { on ->
            onForm(form.copy(card = form.card.copy(virtualCard = on.takeIf { it != found.virtualCard })))
        }
        if (form.card.kind == null && form.card.virtualCard == null && (found.kind != null || found.virtualCard)) {
            Hint(stringResource(R.string.itm_card_detected))
        }
    }
}
