package dev.xacnio.keycove.ui.tools

import dev.xacnio.keycove.ui.item.GeneratorChoices
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.height
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Constraints
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Remove
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.FormScreen
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.SectionLabel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.PasswordOptions
import uniffi.keycove_mobile.PasswordAnalysis
import uniffi.keycove_mobile.allSymbols
import uniffi.keycove_mobile.generatePasswordWith
import uniffi.keycove_mobile.optionsRating
import uniffi.keycove_mobile.passwordAnalysis
import uniffi.keycove_mobile.passwordBreachCount
import uniffi.keycove_mobile.passwordUseCount
import java.text.NumberFormat
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.ui.text.style.TextAlign
import uniffi.keycove_mobile.symbolPresets
import kotlin.math.roundToInt
import uniffi.keycove_mobile.clampPasswordLength
import uniffi.keycove_mobile.generatorLimits
import android.widget.Toast
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.item.relativeTime
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.GeneratedPassword
import uniffi.keycove_mobile.GeneratorTemplate
import uniffi.keycove_mobile.clearGenerated
import uniffi.keycove_mobile.deleteGeneratorTemplate
import uniffi.keycove_mobile.forgetGenerated
import uniffi.keycove_mobile.generatorHistory
import uniffi.keycove_mobile.generatorHistoryHours
import uniffi.keycove_mobile.saveGeneratorTemplate
import uniffi.keycove_mobile.setGeneratorHistoryHours

/** The lengths the generator takes, the library's (the same on every device). */
private val limits by lazy { generatorLimits() }
private val MIN_LENGTH: Int get() = limits.min.toInt()
private val MAX_LENGTH: Int get() = limits.max.toInt()

private fun generate(options: PasswordOptions): String = try {
    generatePasswordWith(options)
} catch (_: Exception) {
    ""
}

/** The password generator on its own, like the desktop's. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun GeneratorScreen(onBack: (() -> Unit)?) {
    val context = LocalContext.current
    var options by remember { mutableStateOf(GeneratorChoices.load()) }
    var password by remember { mutableStateOf(generate(options)) }
    var copied by remember { mutableStateOf(false) }
    // When the current password started settling out of random glyphs.
    var scrambleStart by remember { mutableLongStateOf(0L) }
    val rating = remember(options) { optionsRating(options) }
    val symbols = remember { allSymbols() }
    val presets = remember { symbolPresets() }

    fun regenerate() {
        password = generate(options)
        copied = false
        scrambleStart = System.currentTimeMillis()
    }

    fun change(edit: (PasswordOptions) -> PasswordOptions) {
        val next = edit(options).let { it.copy(length = clampPasswordLength(it.length)) }
        // At least one kind of character, and at least one symbol when symbols are on.
        if (!(next.lowercase || next.uppercase || next.digits || next.symbols)) return
        if (next.symbols && next.symbolChars.isEmpty()) return
        if (next == options) return
        options = next
        GeneratorChoices.save(next)
        regenerate()
    }

    // The sheet over the lower half, if one is up: "chars", "symbols", "history", "templates" or
    // "check". The password stays in sight above it and changes as the choices do.
    var sheet by remember { mutableStateOf<String?>(null) }

    // The vault's history and templates (synced): read again after a change here or a sync round
    // that merged another device's, and each minute for the times shown (expired ones drop out).
    val scope = rememberCoroutineScope()
    val revision by GeneratorChoices.revision.collectAsState()
    var minute by remember { mutableIntStateOf(0) }
    var history by remember { mutableStateOf<List<GeneratedPassword>>(emptyList()) }
    var hours by remember { mutableStateOf(Session.defaults.generatorHistoryHours) }
    var templates by remember { mutableStateOf<List<GeneratorTemplate>>(emptyList()) }
    var matching by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(60_000)
            minute++
        }
    }
    LaunchedEffect(revision, minute) {
        withContext(Dispatchers.IO) {
            Pair(runCatching { generatorHistory() }.getOrDefault(emptyList()), generatorHistoryHours())
        }.let { (list, kept) ->
            history = list
            hours = kept
        }
    }
    LaunchedEffect(revision) { templates = GeneratorChoices.templates() }
    LaunchedEffect(options, templates) { matching = if (templates.isEmpty()) null else GeneratorChoices.matching(options) }

    /** A change to the history or the templates; a refusal (a name taken, too many) is said in a toast. */
    fun edit(change: () -> Unit, after: () -> Unit = {}) {
        scope.launch {
            try {
                GeneratorChoices.edit(change)
                after()
            } catch (failed: Exception) {
                Toast.makeText(context, failed.message.orEmpty(), Toast.LENGTH_LONG).show()
            }
        }
    }

    FormScreen(stringResource(R.string.tools_gen_title), onBack, scrollable = false) {
        // The password, decoding out of random glyphs after each change, with its length under it.
        // The whole page fits on the screen: the choices that take room open in sheets.
        Panel {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                ScrambledPassword(password, scrambleStart, options, symbols)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Meter(rating.fraction, scoreColor(rating.score.toInt()), Modifier.weight(1f))
                    Text(rating.label, color = scoreColor(rating.score.toInt()), style = MaterialTheme.typography.labelMedium, maxLines = 1)
                    // "84 bits · centuries": the time to crack it from a fast-hash leak, on the same
                    // line so the page still fits without scrolling.
                    val bits = pluralStringResource(R.plurals.tools_gen_bits, rating.bits.roundToInt(), rating.bits.roundToInt())
                    Text(
                        if (rating.crackTime.isEmpty()) bits else "$bits · ${rating.crackTime}",
                        color = Palette.Mute,
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = GeistMono,
                        maxLines = 1,
                    )
                }
                Column {
                    // "Length 20" and the common lengths over the slider, with a step either way at its ends.
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.tools_gen_length), color = Palette.Dim, style = MaterialTheme.typography.labelLarge)
                        Text(
                            options.length.toString(),
                            modifier = Modifier.padding(start = 8.dp),
                            fontFamily = GeistMono,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 20.sp,
                        )
                        Box(Modifier.weight(1f))
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            for (preset in listOf(16, 20, 32)) {
                                Choice(preset.toString(), options.length.toInt() == preset, { change { it.copy(length = preset.toUInt()) } }, mono = true)
                            }
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        IconButton(
                            onClick = { change { it.copy(length = it.length - 1u) } },
                            enabled = options.length.toInt() > MIN_LENGTH,
                            modifier = Modifier.size(40.dp),
                        ) {
                            Icon(Icons.Outlined.Remove, stringResource(R.string.tools_gen_shorter), tint = Palette.Dim)
                        }
                        Slider(
                            value = options.length.toFloat(),
                            onValueChange = { value ->
                                val length = value.roundToInt()
                                if (length != options.length.toInt()) change { it.copy(length = length.toUInt()) }
                            },
                            modifier = Modifier.weight(1f).height(40.dp),
                            valueRange = MIN_LENGTH.toFloat()..MAX_LENGTH.toFloat(),
                            steps = MAX_LENGTH - MIN_LENGTH - 1,
                            colors = SliderDefaults.colors(
                                thumbColor = Palette.Accent,
                                activeTrackColor = Palette.Accent,
                                inactiveTrackColor = Palette.Line,
                                activeTickColor = androidx.compose.ui.graphics.Color.Transparent,
                                inactiveTickColor = androidx.compose.ui.graphics.Color.Transparent,
                            ),
                        )
                        IconButton(
                            onClick = { change { it.copy(length = it.length + 1u) } },
                            enabled = options.length.toInt() < MAX_LENGTH,
                            modifier = Modifier.size(40.dp),
                        ) {
                            Icon(Icons.Outlined.Add, stringResource(R.string.tools_gen_longer), tint = Palette.Dim)
                        }
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    SecondaryButton(
                        stringResource(R.string.tools_gen_regenerate),
                        onClick = ::regenerate,
                        modifier = Modifier.weight(1f),
                        icon = Icons.Outlined.Refresh,
                    )
                    PrimaryButton(
                        stringResource(if (copied) R.string.copied else R.string.tools_gen_copy),
                        onClick = {
                            if (password.isNotEmpty()) {
                                Clipboard.copy(context, context.getString(R.string.tools_gen_title), password, secret = true)
                                GeneratorChoices.remember(password)
                                copied = true
                            }
                        },
                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                    )
                }
            }
        }

        // Two by two, then the checker: the whole page fits without scrolling. Each line takes an
        // equal share of what room is left and no more than it needs, so on a short screen (or
        // with big type) the lines get shorter instead of the page scrolling.
        Panel(Modifier.weight(1f, fill = false)) {
            Column {
                val chosen = options.symbolChars.toSet()
                val preset = presets.firstOrNull { it.chars.toSet() == chosen }?.name
                val count = pluralStringResource(R.plurals.tools_gen_symbol_count, chosen.size, chosen.size)
                val template = templates.firstOrNull { it.id == matching }?.name ?: stringResource(R.string.tools_gen_template_custom)
                val kept = keepLabel(hours.toInt())
                val historyShown = if (hours.toInt() == 0) kept else pluralStringResource(R.plurals.tools_gen_history_count, history.size, history.size) + " · " + kept
                TileLine(Modifier.weight(1f, fill = false)) {
                    HalfRow(stringResource(R.string.tools_gen_characters), charactersSummary(options), Modifier.weight(1f)) { sheet = "chars" }
                    TileDivider()
                    HalfRow(stringResource(R.string.tools_gen_templates), template, Modifier.weight(1f)) { sheet = "templates" }
                }
                Rule()
                TileLine(Modifier.weight(1f, fill = false)) {
                    HalfRow(
                        stringResource(R.string.tools_gen_special),
                        if (options.symbols) listOfNotNull(preset, count).joinToString(" · ") else "—",
                        Modifier.weight(1f),
                        enabled = options.symbols,
                    ) { sheet = "symbols" }
                    TileDivider()
                    HalfRow(stringResource(R.string.tools_gen_history), historyShown, Modifier.weight(1f)) { sheet = "history" }
                }
                Rule()
                TileLine(Modifier.weight(1f, fill = false)) {
                    HalfRow(stringResource(R.string.tools_gen_check_title), stringResource(R.string.tools_gen_check_text), Modifier.weight(1f)) { sheet = "check" }
                }
            }
        }
    }

    when (sheet) {
        "chars" -> GeneratorSheet(stringResource(R.string.tools_gen_characters), { sheet = null }) {
            Panel {
                SwitchRow(stringResource(R.string.tools_gen_lower), options.lowercase, { on -> change { it.copy(lowercase = on) } })
                Rule()
                SwitchRow(stringResource(R.string.tools_gen_upper), options.uppercase, { on -> change { it.copy(uppercase = on) } })
                Rule()
                SwitchRow(stringResource(R.string.tools_gen_digits), options.digits, { on -> change { it.copy(digits = on) } })
                Rule()
                SwitchRow(stringResource(R.string.tools_gen_symbols), options.symbols, { on -> change { it.copy(symbols = on) } })
                Rule()
                SwitchRow(
                    stringResource(R.string.tools_gen_ambiguous),
                    options.avoidAmbiguous,
                    { on -> change { it.copy(avoidAmbiguous = on) } },
                    hint = stringResource(R.string.tools_gen_ambiguous_hint),
                )
            }
        }
        "symbols" -> GeneratorSheet(stringResource(R.string.tools_gen_special), { sheet = null }) {
            val chosen = options.symbolChars.toSet()
            // The chosen symbols side by side, to edit by typing: anything else typed is dropped.
            var typed by remember { mutableStateOf(options.symbolChars) }
            LaunchedEffect(options.symbolChars) {
                if (typed.toSet() != chosen) typed = options.symbolChars
            }
            KcField(
                typed,
                { text ->
                    typed = text.filter { it in symbols }
                    val next = typed.toSet()
                    if (next.isNotEmpty() && next != chosen) change { it.copy(symbolChars = inOrder(symbols, next)) }
                },
                stringResource(R.string.tools_gen_characters),
                mono = true,
                keyboardType = androidx.compose.ui.text.input.KeyboardType.Password,
                imeAction = androidx.compose.ui.text.input.ImeAction.Done,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (preset in presets) {
                    val on = preset.chars.toSet() == chosen
                    Choice(preset.name, on, { change { it.copy(symbolChars = inOrder(symbols, preset.chars.toSet())) } })
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (symbol in symbols) {
                    val on = symbol in chosen
                    SymbolKey(symbol, on) {
                        val next = if (on) chosen - symbol else chosen + symbol
                        if (next.isNotEmpty()) change { it.copy(symbolChars = inOrder(symbols, next)) }
                    }
                }
            }
            Text(
                pluralStringResource(R.plurals.tools_gen_symbol_count, chosen.size, chosen.size) + " · " + stringResource(R.string.tools_gen_symbols_hint),
                color = Palette.Mute,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        "history" -> GeneratorSheet(stringResource(R.string.tools_gen_history), { sheet = null }) {
            Text(stringResource(R.string.tools_gen_history_keep), color = Palette.Dim, style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (choice in Session.defaults.generatorHistoryChoices) {
                    Choice(keepLabel(choice.toInt()), hours == choice, {
                        if (hours != choice) edit({ setGeneratorHistoryHours(choice) })
                    })
                }
            }
            if (history.isEmpty()) {
                if (hours.toInt() != 0) {
                    Text(stringResource(R.string.tools_gen_history_empty), color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
                }
            } else {
                // Masked until tapped; copying from here keeps the entry where it is.
                var revealed by remember { mutableStateOf(setOf<String>()) }
                var copiedId by remember { mutableStateOf<String?>(null) }
                Panel {
                    history.forEachIndexed { index, entry ->
                        if (index > 0) Rule()
                        HistoryRow(
                            entry,
                            shown = entry.id in revealed,
                            copied = entry.id == copiedId,
                            onToggle = { revealed = if (entry.id in revealed) revealed - entry.id else revealed + entry.id },
                            onCopy = {
                                Clipboard.copy(context, context.getString(R.string.tools_gen_history), entry.password, secret = true)
                                copiedId = entry.id
                            },
                            onRemove = { edit({ forgetGenerated(entry.id) }) },
                        )
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        pluralStringResource(R.plurals.tools_gen_history_count, history.size, history.size),
                        color = Palette.Mute,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.weight(1f),
                    )
                    SecondaryButton(
                        stringResource(R.string.tools_gen_history_clear),
                        onClick = { edit({ clearGenerated() }) },
                        color = Palette.Danger,
                    )
                }
            }
            Text(stringResource(R.string.tools_gen_history_note), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
        "templates" -> GeneratorSheet(stringResource(R.string.tools_gen_templates), { sheet = null }) {
            if (templates.isEmpty()) {
                Text(stringResource(R.string.tools_gen_templates_empty), color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
            } else {
                Panel {
                    templates.forEachIndexed { index, template ->
                        if (index > 0) Rule()
                        TemplateRow(
                            template,
                            selected = template.id == matching,
                            onApply = {
                                change { template.options }
                                sheet = null
                            },
                            onDelete = { edit({ deleteGeneratorTemplate(template.id) }) },
                        )
                    }
                }
            }
            // The choices as they are now, under a name; a name already used is saved over.
            var name by remember { mutableStateOf("") }
            val saved = stringResource(R.string.tools_gen_template_saved)
            fun save() {
                val trimmed = name.trim()
                if (trimmed.isEmpty()) return
                val current = options
                edit({ saveGeneratorTemplate(trimmed, current) }) {
                    name = ""
                    Toast.makeText(context, saved, Toast.LENGTH_SHORT).show()
                }
            }
            KcField(
                name,
                { name = it },
                stringResource(R.string.tools_gen_template_name),
                imeAction = androidx.compose.ui.text.input.ImeAction.Done,
                onDone = ::save,
            )
            PrimaryButton(
                stringResource(R.string.tools_gen_template_save),
                onClick = ::save,
                modifier = Modifier.fillMaxWidth(),
                enabled = name.isNotBlank(),
            )
        }
        "check" -> GeneratorSheet(stringResource(R.string.tools_gen_check_title), { sheet = null }) {
            PasswordChecker()
        }
    }
}

/** How long the history keeps a password: 1, 24, 168 or 720 hours, or 0 (off). */
@Composable
private fun keepLabel(hours: Int): String = when (hours) {
    0 -> stringResource(R.string.tools_gen_history_keep_off)
    1 -> stringResource(R.string.tools_gen_history_keep_1h)
    24 -> stringResource(R.string.tools_gen_history_keep_24h)
    168 -> stringResource(R.string.tools_gen_history_keep_7d)
    720 -> stringResource(R.string.tools_gen_history_keep_30d)
    else -> "$hours h"
}

/** A line of the rows panel: tiles side by side, as tall as the tallest. */
@Composable
private fun TileLine(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    Row(modifier.fillMaxWidth().height(IntrinsicSize.Min), content = content)
}

/** The thin rule between two tiles of a line. */
@Composable
private fun TileDivider() {
    Box(Modifier.width(1.dp).fillMaxHeight().padding(vertical = 12.dp).background(Palette.Line))
}

/** A tile of the rows panel: a title, what is chosen under it, a chevron. */
@Composable
private fun HalfRow(title: String, shown: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    Row(
        modifier
            .fillMaxHeight()
            .clickable(enabled = enabled, onClick = onClick)
            .padding(start = 16.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, color = if (enabled) Palette.Text else Palette.Mute, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(shown, color = Palette.Mute, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute, modifier = Modifier.size(20.dp))
    }
}

/** A password from the history: dots until tapped, how long ago, copy and remove. */
@Composable
private fun HistoryRow(
    entry: GeneratedPassword,
    shown: Boolean,
    copied: Boolean,
    onToggle: () -> Unit,
    onCopy: () -> Unit,
    onRemove: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onToggle)
            .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                if (shown) entry.password else "•".repeat(entry.password.length.coerceAtMost(16)),
                fontFamily = GeistMono,
                style = MaterialTheme.typography.bodyMedium,
                color = Palette.Text,
                maxLines = if (shown) 3 else 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(relativeTime(entry.atMs), color = Palette.Mute, style = MaterialTheme.typography.labelSmall)
        }
        IconButton(onClick = onCopy) {
            Icon(
                if (copied) Icons.Outlined.Check else Icons.Outlined.ContentCopy,
                stringResource(if (copied) R.string.copied else R.string.copy),
                tint = if (copied) Palette.Success else Palette.AccentText,
                modifier = Modifier.size(20.dp),
            )
        }
        IconButton(onClick = onRemove) {
            Icon(Icons.Outlined.DeleteOutline, stringResource(R.string.remove), tint = Palette.Mute, modifier = Modifier.size(20.dp))
        }
    }
}

/** A saved template: its name and choices in short; tapping applies it. */
@Composable
private fun TemplateRow(template: GeneratorTemplate, selected: Boolean, onApply: () -> Unit, onDelete: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onApply)
            .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(template.name, style = MaterialTheme.typography.bodyLarge, color = Palette.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                listOf(template.options.length.toString(), charactersSummary(template.options)).joinToString(" · "),
                color = Palette.Mute,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (selected) Icon(Icons.Outlined.Check, null, tint = Palette.AccentText, modifier = Modifier.size(20.dp))
        IconButton(onClick = onDelete) {
            Icon(Icons.Outlined.DeleteOutline, stringResource(R.string.tools_gen_template_delete), tint = Palette.Mute, modifier = Modifier.size(20.dp))
        }
    }
}

/** The kinds of character on, in short: "a–z · A–Z · 0–9 · !@#". */
private fun charactersSummary(options: PasswordOptions): String = buildList {
    if (options.lowercase) add("a–z")
    if (options.uppercase) add("A–Z")
    if (options.digits) add("0–9")
    if (options.symbols) add(options.symbolChars.take(3))
}.joinToString(" · ")

/**
 * A sheet that rises only as high as its content, with a light shade, so the password above it
 * stays readable while the choices in it change.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun GeneratorSheet(title: String, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = Palette.Surface,
        contentColor = Palette.Text,
        scrimColor = Color.Black.copy(alpha = if (Palette.light) 0.12f else 0.3f),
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
            Text(title, style = MaterialTheme.typography.titleMedium)
            content()
        }
    }
}

/** [chosen] in the order the full symbol list has them. */
private fun inOrder(all: String, chosen: Set<Char>): String = all.filter { it in chosen }

@Composable
private fun SymbolKey(symbol: Char, on: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(8.dp)
    Box(
        Modifier
            .size(40.dp)
            .clip(shape)
            .background(if (on) Palette.Raised else Palette.Background.copy(alpha = 0.4f))
            .border(1.dp, if (on) Palette.Line else Palette.Line.copy(alpha = 0.4f), shape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(symbol.toString(), fontFamily = GeistMono, fontSize = 17.sp, color = if (on) Palette.Text else Palette.Mute.copy(alpha = 0.5f))
    }
}

/** How long a password of [length] characters takes to settle, as on the desktop. */
private fun scrambleMillis(length: Int): Long = (160L + 10L * length).coerceAtMost(560L)

/** The password in big type: digits in the accent, symbols in amber, settling left to right. */
@Composable
private fun ScrambledPassword(password: String, start: Long, options: PasswordOptions, symbols: String) {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    val total = scrambleMillis(password.length)
    LaunchedEffect(start) {
        while (System.currentTimeMillis() - start < total) {
            now = System.currentTimeMillis()
            delay(30)
        }
        now = System.currentTimeMillis()
    }
    val elapsed = now - start
    val settled = if (start == 0L || elapsed >= total) {
        password.length
    } else {
        val progress = elapsed.toFloat() / total
        ((1f - (1f - progress) * (1f - progress)) * password.length).toInt()
    }
    val pool = remember(options, symbols) { glyphPool(options) }
    val frame = elapsed / 45
    val accent = Palette.AccentText
    val text: AnnotatedString = buildAnnotatedString {
        password.forEachIndexed { index, c ->
            if (index >= settled) {
                withStyle(SpanStyle(color = Palette.Mute)) { append(glyph(pool, index, frame)) }
            } else {
                val color = when {
                    c.isDigit() -> accent
                    c.isLetter() -> Palette.Text
                    else -> Palette.Warn
                }
                withStyle(SpanStyle(color = color)) { append(c) }
            }
        }
    }
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(
        Modifier
            .fillMaxWidth()
            .height(PasswordBoxHeight)
            .clip(FieldShape)
            .background(Palette.Background.copy(alpha = 0.6f))
            .border(1.dp, Palette.Line, FieldShape)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        // The biggest type the whole password fits in, so the box never changes height as it grows.
        val width = constraints.maxWidth
        val room = constraints.maxHeight
        // Sized for the length (so it stays put between passwords), and for this password too in case
        // its symbols break the lines earlier.
        val size = remember(password, width, room) {
            val sample = "W".repeat(password.length.coerceAtLeast(1))
            (21 downTo 10).firstOrNull { size ->
                listOf(sample, password).all { shown ->
                    measurer.measure(shown, passwordStyle(size), constraints = Constraints(maxWidth = width)).size.height <= room
                }
            } ?: 10
        }
        Text(text, style = passwordStyle(size), modifier = Modifier.fillMaxWidth())
    }
}

/** The box the password sits in: two lines of the biggest type, more lines of smaller type. */
private val PasswordBoxHeight = 84.dp

private fun passwordStyle(size: Int) = TextStyle(
    fontFamily = GeistMono,
    fontWeight = FontWeight.Medium,
    fontSize = size.sp,
    lineHeight = (size * 1.35f).sp,
    letterSpacing = (size / 42f).sp,
)

private fun glyphPool(options: PasswordOptions): String = buildString {
    if (options.lowercase) append("abcdefghijkmnopqrstuvwxyz")
    if (options.uppercase) append("ABCDEFGHJKLMNPQRSTUVWXYZ")
    if (options.digits) append("23456789")
    if (options.symbols) append(options.symbolChars)
    if (isEmpty()) append('#')
}

/** A throwaway glyph for position [index] at [frame]: decoration only, never the password. */
private fun glyph(pool: String, index: Int, frame: Long): Char {
    var x = (frame shl 20) xor (index.toLong() * -0x61c8864680b583ebL) xor -0x2e4ab5cd2e6d12fdL
    x = x xor (x ushr 30)
    x *= -0x40a7b892e31b1a47L
    x = x xor (x ushr 27)
    x *= -0x6b2fb644ecceee15L
    x = x xor (x ushr 31)
    return pool[java.lang.Long.remainderUnsigned(x, pool.length.toLong()).toInt()]
}

/** Where the "Check breaches" button is: not pressed yet, looking, or what it found. */
private sealed interface BreachCheck {
    data object Idle : BreachCheck
    data object Checking : BreachCheck
    data class Found(val count: Long) : BreachCheck
    data object Clear : BreachCheck
    data class Failed(val reason: String) : BreachCheck
}

/**
 * Rates a password typed in, the way the vault rates saved ones: how long it takes to crack, what
 * makes it weak, and whether the vault already uses it. Breaches are looked up only on the button,
 * never as it is typed.
 */
@Composable
private fun PasswordChecker() {
    var typed by remember { mutableStateOf("") }
    var analysis by remember { mutableStateOf<PasswordAnalysis?>(null) }
    var uses by remember { mutableStateOf<Int?>(null) }
    var breach by remember { mutableStateOf<BreachCheck>(BreachCheck.Idle) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(typed) {
        // A breach result was for the text before: it goes as soon as the text changes.
        breach = BreachCheck.Idle
        if (typed.isEmpty()) {
            analysis = null
            uses = null
            return@LaunchedEffect
        }
        delay(150)
        analysis = withContext(Dispatchers.Default) { passwordAnalysis(typed) }
        uses = withContext(Dispatchers.IO) { runCatching { passwordUseCount(typed).toInt() }.getOrNull() }
    }
    fun checkBreaches() {
        val checked = typed
        if (checked.isEmpty() || breach == BreachCheck.Checking) return
        breach = BreachCheck.Checking
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                try {
                    val count = passwordBreachCount(checked).toLong()
                    if (count > 0) BreachCheck.Found(count) else BreachCheck.Clear
                } catch (failed: Exception) {
                    BreachCheck.Failed(failed.message.orEmpty())
                }
            }
            // Typed over while it looked: the answer is for another password.
            if (typed == checked) breach = result
        }
    }

    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(stringResource(R.string.tools_gen_check_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            KcField(typed, { typed = it }, stringResource(R.string.tools_gen_check_field), secret = true, imeAction = androidx.compose.ui.text.input.ImeAction.Done)
            val shown = analysis?.rating
            if (shown != null && typed.isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Meter(shown.fraction, scoreColor(shown.score.toInt()), Modifier.weight(1f))
                    if (shown.score >= 3u) Icon(Icons.Outlined.Check, null, tint = Palette.Success, modifier = Modifier.size(16.dp))
                    Text(shown.label, color = scoreColor(shown.score.toInt()), style = MaterialTheme.typography.labelMedium)
                    Text(
                        pluralStringResource(R.plurals.tools_gen_bits, shown.bits.roundToInt(), shown.bits.roundToInt()),
                        color = Palette.Mute,
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = GeistMono,
                    )
                }
            }
        }
    }

    val result = analysis
    if (result == null || typed.isEmpty()) return

    CheckerSection(stringResource(R.string.tools_gen_crack_title)) {
        CrackRow(stringResource(R.string.tools_gen_crack_online), result.crackOnline)
        CrackRow(stringResource(R.string.tools_gen_crack_slow), result.crackOfflineSlow)
        CrackRow(stringResource(R.string.tools_gen_crack_fast), result.crackOfflineFast)
    }

    CheckerSection(stringResource(R.string.tools_gen_findings_title)) {
        if (result.findings.isEmpty()) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Outlined.Check, null, tint = Palette.Success, modifier = Modifier.size(16.dp))
                Text(stringResource(R.string.tools_gen_no_findings), color = Palette.Text, style = MaterialTheme.typography.bodyMedium)
            }
        } else {
            for (finding in result.findings) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("•", color = Palette.Warn, style = MaterialTheme.typography.bodyMedium)
                    Text(finding, color = Palette.Text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                }
            }
        }
    }

    CheckerSection(stringResource(R.string.tools_gen_risk_title)) {
        val used = uses
        if (used != null) {
            Text(
                if (used > 0) pluralStringResource(R.plurals.tools_gen_reused, used, used) else stringResource(R.string.tools_gen_not_reused),
                color = if (used > 0) Palette.Warn else Palette.Text,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        SecondaryButton(
            stringResource(R.string.tools_gen_breach_check),
            onClick = ::checkBreaches,
            modifier = Modifier.fillMaxWidth(),
            icon = Icons.Outlined.Search,
            enabled = breach != BreachCheck.Checking,
        )
        Text(stringResource(R.string.tools_gen_breach_privacy), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        when (val state = breach) {
            BreachCheck.Idle -> {}
            BreachCheck.Checking -> CircularProgressIndicator(Modifier.size(20.dp), color = Palette.Accent, strokeWidth = 2.dp)
            is BreachCheck.Found -> {
                val quantity = state.count.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
                // The count with its digits grouped ("1.234.567"), in place of the bare number.
                val text = pluralStringResource(R.plurals.tools_gen_breach_found, quantity, state.count)
                    .replace(state.count.toString(), NumberFormat.getIntegerInstance().format(state.count))
                Text(text, color = Palette.Danger, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            }
            BreachCheck.Clear -> Text(stringResource(R.string.tools_gen_breach_clear), color = Palette.Success, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            is BreachCheck.Failed -> Text(stringResource(R.string.tools_gen_breach_failed, state.reason), color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** A titled panel of the checker. */
@Composable
private fun CheckerSection(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column {
        SectionLabel(title)
        Panel {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp), content = content)
        }
    }
}

/** One attack: what it is on the left, how long it takes on the right. */
@Composable
private fun CrackRow(scenario: String, time: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(scenario, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        Text(time, color = Palette.Text, style = MaterialTheme.typography.bodyMedium, fontFamily = GeistMono, textAlign = TextAlign.End)
    }
}
