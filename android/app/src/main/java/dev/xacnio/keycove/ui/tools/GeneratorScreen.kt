package dev.xacnio.keycove.ui.tools

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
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
import dev.xacnio.keycove.Session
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
import uniffi.keycove_mobile.Rating
import uniffi.keycove_mobile.allSymbols
import uniffi.keycove_mobile.generatePasswordWith
import uniffi.keycove_mobile.optionsRating
import uniffi.keycove_mobile.passwordOptions
import uniffi.keycove_mobile.passwordRating
import uniffi.keycove_mobile.symbolPresets
import kotlin.math.roundToInt

private const val MIN_LENGTH = 8
private const val MAX_LENGTH = 64

/** The generator's choices, remembered between visits (they hold no secret). */
private object GeneratorPrefs {
    fun load(): PasswordOptions {
        val defaults = passwordOptions()
        val prefs = Session.prefs()
        if (!prefs.contains("gen_length")) return defaults
        return PasswordOptions(
            length = prefs.getInt("gen_length", defaults.length.toInt()).coerceIn(MIN_LENGTH, MAX_LENGTH).toUInt(),
            lowercase = prefs.getBoolean("gen_lower", defaults.lowercase),
            uppercase = prefs.getBoolean("gen_upper", defaults.uppercase),
            digits = prefs.getBoolean("gen_digits", defaults.digits),
            symbols = prefs.getBoolean("gen_symbols", defaults.symbols),
            symbolChars = prefs.getString("gen_symbol_chars", null)?.takeIf { it.isNotEmpty() } ?: defaults.symbolChars,
            avoidAmbiguous = prefs.getBoolean("gen_ambiguous", defaults.avoidAmbiguous),
        )
    }

    fun save(options: PasswordOptions) {
        Session.prefs().edit()
            .putInt("gen_length", options.length.toInt())
            .putBoolean("gen_lower", options.lowercase)
            .putBoolean("gen_upper", options.uppercase)
            .putBoolean("gen_digits", options.digits)
            .putBoolean("gen_symbols", options.symbols)
            .putString("gen_symbol_chars", options.symbolChars)
            .putBoolean("gen_ambiguous", options.avoidAmbiguous)
            .apply()
    }
}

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
    var options by remember { mutableStateOf(GeneratorPrefs.load()) }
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
        val next = edit(options).let { it.copy(length = it.length.toInt().coerceIn(MIN_LENGTH, MAX_LENGTH).toUInt()) }
        // At least one kind of character, and at least one symbol when symbols are on.
        if (!(next.lowercase || next.uppercase || next.digits || next.symbols)) return
        if (next.symbols && next.symbolChars.isEmpty()) return
        if (next == options) return
        options = next
        GeneratorPrefs.save(next)
        regenerate()
    }

    FormScreen(stringResource(R.string.tools_gen_title), onBack) {
        // The password, decoding out of random glyphs after each change.
        Panel {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                ScrambledPassword(password, scrambleStart, options, symbols)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Meter(rating.fraction, scoreColor(rating.score.toInt()), Modifier.weight(1f))
                    Text(rating.label, color = scoreColor(rating.score.toInt()), style = MaterialTheme.typography.labelMedium)
                    Text(
                        pluralStringResource(R.plurals.tools_gen_bits, rating.bits.roundToInt(), rating.bits.roundToInt()),
                        color = Palette.Mute,
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = GeistMono,
                    )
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
                                copied = true
                            }
                        },
                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                    )
                }
            }
        }

        SectionLabel(stringResource(R.string.tools_gen_length))
        Panel {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { change { it.copy(length = it.length - 1u) } }, enabled = options.length.toInt() > MIN_LENGTH) {
                        Icon(Icons.Outlined.Remove, stringResource(R.string.tools_gen_shorter), tint = Palette.Dim)
                    }
                    Text(
                        options.length.toString(),
                        modifier = Modifier.width(40.dp),
                        fontFamily = GeistMono,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 20.sp,
                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    )
                    IconButton(onClick = { change { it.copy(length = it.length + 1u) } }, enabled = options.length.toInt() < MAX_LENGTH) {
                        Icon(Icons.Outlined.Add, stringResource(R.string.tools_gen_longer), tint = Palette.Dim)
                    }
                    Box(Modifier.weight(1f))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for (preset in listOf(16, 20, 32)) {
                            Choice(preset.toString(), options.length.toInt() == preset, { change { it.copy(length = preset.toUInt()) } }, mono = true)
                        }
                    }
                }
                Slider(
                    value = options.length.toFloat(),
                    onValueChange = { value ->
                        val length = value.roundToInt()
                        if (length != options.length.toInt()) change { it.copy(length = length.toUInt()) }
                    },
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
            }
        }

        SectionLabel(stringResource(R.string.tools_gen_characters))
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

        if (options.symbols) {
            SectionLabel(stringResource(R.string.tools_gen_special))
            Panel {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    val chosen = options.symbolChars.toSet()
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
            }
        }

        SectionLabel(stringResource(R.string.tools_gen_check_title))
        PasswordChecker()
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
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 64.dp)
            .clip(FieldShape)
            .background(Palette.Background.copy(alpha = 0.6f))
            .border(1.dp, Palette.Line, FieldShape)
            .padding(horizontal = 14.dp, vertical = 14.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(text, fontFamily = GeistMono, fontWeight = FontWeight.Medium, fontSize = 21.sp, lineHeight = 30.sp, letterSpacing = 0.5.sp)
    }
}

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

/** Rates a password typed in, the way the vault rates saved ones. */
@Composable
private fun PasswordChecker() {
    var typed by remember { mutableStateOf("") }
    var rating by remember { mutableStateOf<Rating?>(null) }
    LaunchedEffect(typed) {
        if (typed.isEmpty()) {
            rating = null
            return@LaunchedEffect
        }
        delay(120)
        rating = withContext(Dispatchers.Default) { passwordRating(typed) }
    }
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(stringResource(R.string.tools_gen_check_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            KcField(typed, { typed = it }, stringResource(R.string.tools_gen_check_field), secret = true, imeAction = androidx.compose.ui.text.input.ImeAction.Done)
            val shown = rating
            if (shown != null) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Meter(shown.fraction, scoreColor(shown.score.toInt()), Modifier.weight(1f))
                    if (shown.score >= 3u) Icon(Icons.Outlined.Check, null, tint = Palette.Success, modifier = Modifier.size(16.dp))
                    Text(shown.label, color = scoreColor(shown.score.toInt()), style = MaterialTheme.typography.labelMedium)
                }
            }
        }
    }
}
