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
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.SwitchRow
import uniffi.keycove_mobile.PasswordOptions
import uniffi.keycove_mobile.generatePasswordWith
import uniffi.keycove_mobile.optionsRating
import uniffi.keycove_mobile.passwordOptions
import uniffi.keycove_mobile.symbolPresets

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

/** The options last used, for this process: the generator opens as it was left. */
private var lastOptions: PasswordOptions? = null

/**
 * The password generator as a bottom sheet: length, character sets, symbols and a strength
 * rating of the settings, as on the desktop.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun PasswordGeneratorSheet(onDismiss: () -> Unit, onUse: (String) -> Unit) {
    val context = LocalContext.current
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var options by remember { mutableStateOf(lastOptions ?: passwordOptions()) }
    var seed by remember { mutableIntStateOf(0) }
    val password = remember(options, seed) { runCatching { generatePasswordWith(options) }.getOrDefault("") }
    val rating = remember(options) { optionsRating(options) }
    val presets = remember { symbolPresets() }
    fun change(next: PasswordOptions) {
        // At least one kind of character stays on.
        if (!next.lowercase && !next.uppercase && !next.digits && !next.symbols) return
        options = next
        lastOptions = next
    }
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
                IconButton(onClick = { Clipboard.copy(context, "Password", password, secret = true) }) {
                    Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy), tint = Palette.AccentText)
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Meter(rating.fraction, ratingColor(rating.level))
                Text(
                    stringResource(R.string.itm_bits, rating.label, rating.bits.toInt()),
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
                valueRange = 8f..64f,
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
                PrimaryButton(stringResource(R.string.use_password_this), { onUse(password) }, Modifier.weight(1f), enabled = password.isNotEmpty())
            }
        }
    }
}
