package dev.xacnio.keycove.ui.item

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.SwitchRow
import uniffi.keycove_mobile.PasswordOptions
import uniffi.keycove_mobile.generatePasswordWith
import uniffi.keycove_mobile.generatorOptions
import uniffi.keycove_mobile.setGeneratorOptions
import java.util.concurrent.Executors
import uniffi.keycove_mobile.optionsRating
import uniffi.keycove_mobile.passwordOptions
import uniffi.keycove_mobile.symbolPresets
import uniffi.keycove_mobile.generatorLimits
import uniffi.keycove_mobile.GeneratorTemplate
import uniffi.keycove_mobile.generatorTemplateMatching
import uniffi.keycove_mobile.generatorTemplates
import uniffi.keycove_mobile.rememberGenerated
import dev.xacnio.keycove.sync.CloudSync
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext

/** The colour of a `Rating.level`. */
internal fun ratingColor(level: String): Color = when (level) {
    "very_weak", "weak" -> Palette.Danger
    "fair" -> Palette.Warn
    else -> Palette.Success
}

/** A thin meter filled to [fraction]. */
@Composable
internal fun Meter(fraction: Float, color: Color, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(5.dp).clip(RoundedCornerShape(3.dp)).background(Palette.Line)) {
        Box(Modifier.fillMaxWidth(fraction.coerceIn(0.02f, 1f)).height(5.dp).clip(RoundedCornerShape(3.dp)).background(color))
    }
}

/**
 * The generator's choices, the same for the tools screen and the editor's sheet: kept per profile
 * by the library (`generatorOptions`, a plain file: they hold no secret), normalized there (the
 * length within range, a kind of character on, symbols to pick from).
 */
object GeneratorChoices {
    /** Where the tools screen kept them before, for every profile (moved to the open one once). */
    private val OLD_KEYS = listOf("gen_length", "gen_lower", "gen_upper", "gen_digits", "gen_symbols", "gen_symbol_chars", "gen_ambiguous")

    /** Writes in order, off the main thread (a slider moves many times). */
    private val writer = Executors.newSingleThreadExecutor()

    fun load(): PasswordOptions {
        migrate()
        return runCatching { generatorOptions() }.getOrElse { passwordOptions() }
    }

    fun save(options: PasswordOptions) {
        writer.execute { runCatching { setGeneratorOptions(options) } }
    }

    private val _revision = MutableStateFlow(0)

    /**
     * Goes up when the vault's generator history or templates changed: edited on this phone, or
     * merged in from another device by a sync round. Open screens list them again on it.
     */
    val revision: StateFlow<Int> = _revision

    /** The history or the templates changed: the open screens list them again. */
    fun changed() {
        _revision.update { it + 1 }
    }

    /**
     * Keeps [password] in the vault's generator history: call it when a generated password is
     * copied or used, not on every regenerate. Nothing happens while the history is off.
     */
    fun remember(password: String) {
        if (password.isEmpty()) return
        writer.execute {
            if (runCatching { rememberGenerated(password) }.getOrDefault(false)) {
                changed()
                CloudSync.soon()
            }
        }
    }

    /** Runs a change to the history or the templates off the main thread, then syncs and refreshes. */
    suspend fun <T> edit(change: () -> T): T {
        val result = withContext(Dispatchers.IO) { change() }
        changed()
        CloudSync.soon()
        return result
    }

    /** The vault's templates, by name; none while it is locked. */
    suspend fun templates(): List<GeneratorTemplate> =
        withContext(Dispatchers.IO) { runCatching { generatorTemplates() }.getOrDefault(emptyList()) }

    /** The id of the template [options] are, if any (symbol order and unused symbols aside). */
    suspend fun matching(options: PasswordOptions): String? =
        withContext(Dispatchers.IO) { runCatching { generatorTemplateMatching(options) }.getOrNull() }

    private fun migrate() {
        val prefs = Session.prefs()
        if (!prefs.contains("gen_length")) return
        val defaults = passwordOptions()
        val old = PasswordOptions(
            length = prefs.getInt("gen_length", defaults.length.toInt()).coerceAtLeast(0).toUInt(),
            lowercase = prefs.getBoolean("gen_lower", defaults.lowercase),
            uppercase = prefs.getBoolean("gen_upper", defaults.uppercase),
            digits = prefs.getBoolean("gen_digits", defaults.digits),
            symbols = prefs.getBoolean("gen_symbols", defaults.symbols),
            symbolChars = prefs.getString("gen_symbol_chars", null)?.takeIf { it.isNotEmpty() } ?: defaults.symbolChars,
            avoidAmbiguous = prefs.getBoolean("gen_ambiguous", defaults.avoidAmbiguous),
        )
        runCatching { setGeneratorOptions(old) }.onSuccess {
            prefs.edit().apply { OLD_KEYS.forEach(::remove) }.apply()
        }
    }
}

/**
 * The password generator as a bottom sheet: length, character sets, symbols and a strength
 * rating of the settings, as on the desktop.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun PasswordGeneratorSheet(onDismiss: () -> Unit, onUse: (String) -> Unit) {
    val context = LocalContext.current
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var options by remember { mutableStateOf(GeneratorChoices.load()) }
    var seed by remember { mutableIntStateOf(0) }
    val password = remember(options, seed) { runCatching { generatePasswordWith(options) }.getOrDefault("") }
    val rating = remember(options) { optionsRating(options) }
    val presets = remember { symbolPresets() }
    val limits = remember { generatorLimits() }
    fun change(next: PasswordOptions) {
        // At least one kind of character stays on.
        if (!next.lowercase && !next.uppercase && !next.digits && !next.symbols) return
        options = next
        GeneratorChoices.save(next)
    }
    // The person's templates, to apply in one tap; the one the choices are now is marked.
    val revision by GeneratorChoices.revision.collectAsState()
    var templates by remember { mutableStateOf<List<GeneratorTemplate>>(emptyList()) }
    var matching by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(revision) { templates = GeneratorChoices.templates() }
    LaunchedEffect(options, templates) { matching = if (templates.isEmpty()) null else GeneratorChoices.matching(options) }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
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
            Text(stringResource(R.string.itm_generator_title), style = MaterialTheme.typography.titleLarge)
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(FieldShape)
                    .background(Palette.Field)
                    .clickable { seed++ }
                    .padding(start = 14.dp, top = 6.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(password, fontFamily = GeistMono, fontSize = 17.sp, modifier = Modifier.weight(1f).padding(vertical = 8.dp))
                IconButton(onClick = { seed++ }) { Icon(Icons.Outlined.Refresh, stringResource(R.string.regenerate), tint = Palette.Dim) }
                IconButton(onClick = {
                    Clipboard.copy(context, "Password", password, secret = true)
                    GeneratorChoices.remember(password)
                }) {
                    Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy), tint = Palette.AccentText)
                }
            }
            if (templates.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    ChoiceChip(stringResource(R.string.tools_gen_template_custom), matching == null, {})
                    templates.forEach { template ->
                        ChoiceChip(template.name, template.id == matching, { change(template.options) })
                    }
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Meter(rating.fraction, ratingColor(rating.level))
                val strength = stringResource(R.string.itm_bits, rating.label, rating.bits.toInt())
                Text(
                    if (rating.crackTime.isEmpty()) strength else strength + " · " + stringResource(R.string.tools_gen_crack_short, rating.crackTime),
                    color = ratingColor(rating.level),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.length), modifier = Modifier.weight(1f))
                Text(options.length.toString(), fontWeight = FontWeight.SemiBold)
            }
            Slider(
                value = options.length.toFloat(),
                onValueChange = { change(options.copy(length = it.toInt().toUInt())) },
                valueRange = limits.min.toFloat()..limits.max.toFloat(),
                colors = SliderDefaults.colors(thumbColor = Palette.Accent, activeTrackColor = Palette.Accent),
            )
            SwitchRow(stringResource(R.string.itm_lowercase), options.lowercase) { change(options.copy(lowercase = it)) }
            SwitchRow(stringResource(R.string.itm_uppercase), options.uppercase) { change(options.copy(uppercase = it)) }
            SwitchRow(stringResource(R.string.numbers), options.digits) { change(options.copy(digits = it)) }
            SwitchRow(stringResource(R.string.symbols), options.symbols) { change(options.copy(symbols = it)) }
            if (options.symbols && presets.isNotEmpty()) {
                Text(stringResource(R.string.itm_symbol_set), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    presets.forEach { preset ->
                        ChoiceChip(preset.name, options.symbolChars == preset.chars, { change(options.copy(symbolChars = preset.chars)) })
                    }
                }
                Text(options.symbolChars, fontFamily = GeistMono, color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            }
            SwitchRow(stringResource(R.string.itm_avoid_ambiguous), options.avoidAmbiguous, stringResource(R.string.itm_avoid_ambiguous_text)) {
                change(options.copy(avoidAmbiguous = it))
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                QuietButton(stringResource(R.string.regenerate), { seed++ }, color = Palette.Dim)
                PrimaryButton(stringResource(R.string.use_password_this), {
                    GeneratorChoices.remember(password)
                    onUse(password)
                }, Modifier.weight(1f), enabled = password.isNotEmpty())
            }
        }
    }
}
