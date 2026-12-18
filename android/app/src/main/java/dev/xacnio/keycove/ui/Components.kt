package dev.xacnio.keycove.ui

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.widget.Toast
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R

val CardShape = RoundedCornerShape(16.dp)
val FieldShape = RoundedCornerShape(12.dp)

/** The gradient button for the one main action of a screen. */
@Composable
fun PrimaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    busy: Boolean = false,
) {
    val active = enabled && !busy
    Box(
        modifier
            .height(52.dp)
            // Not ready yet: a pane of glass like the fields around it.
            .then(if (active) Modifier.clip(FieldShape).background(AccentBrush) else Modifier.glass(FieldShape))
            .clickable(enabled = active, onClick = onClick)
            .padding(horizontal = 20.dp),
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(Modifier.size(22.dp), color = Color.White, strokeWidth = 2.5.dp)
        } else {
            Text(text, color = if (active) Color.White else Palette.Dim, style = MaterialTheme.typography.labelLarge, fontSize = 16.sp)
        }
    }
}

@Composable
fun QuietButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, color: Color = Palette.AccentText) {
    TextButton(onClick = onClick, modifier = modifier) {
        Text(text, color = color, style = MaterialTheme.typography.labelLarge)
    }
}

@Composable
fun fieldColors() = OutlinedTextFieldDefaults.colors(
    focusedContainerColor = Palette.Field,
    unfocusedContainerColor = Palette.Field,
    focusedBorderColor = Palette.Accent,
    unfocusedBorderColor = Palette.Line,
    focusedLabelColor = Palette.AccentText,
    unfocusedLabelColor = Palette.Mute,
    cursorColor = Palette.Accent,
)

/** A [KcField]'s colours: see-through, over the glass pane drawn behind it, with its edge. */
@Composable
private fun glassFieldColors() = OutlinedTextFieldDefaults.colors(
    focusedContainerColor = Color.Transparent,
    unfocusedContainerColor = Color.Transparent,
    errorContainerColor = Color.Transparent,
    focusedBorderColor = Palette.Accent,
    unfocusedBorderColor = Color.Transparent,
    focusedLabelColor = Palette.AccentText,
    unfocusedLabelColor = Palette.Dim,
    cursorColor = Palette.Accent,
)

@Composable
fun KcField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    secret: Boolean = false,
    mono: Boolean = false,
    singleLine: Boolean = true,
    minLines: Int = 1,
    keyboardType: KeyboardType = KeyboardType.Text,
    imeAction: ImeAction = ImeAction.Next,
    onDone: (() -> Unit)? = null,
    trailing: @Composable (() -> Unit)? = null,
    error: String? = null,
) {
    var shown by rememberSaveable { mutableStateOf(false) }
    // A pane of glass like the cards behind the outline, which sits below the floating label's
    // room; the error goes under the field, outside the pane.
    Column(modifier.fillMaxWidth()) {
    Box(Modifier.fillMaxWidth()) {
    Box(Modifier.matchParentSize().padding(top = 8.dp).glass(FieldShape))
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        label = { Text(label) },
        modifier = Modifier.fillMaxWidth(),
        singleLine = singleLine,
        minLines = minLines,
        shape = FieldShape,
        colors = glassFieldColors(),
        isError = error != null,
        textStyle = if (mono) TextStyle(fontFamily = GeistMono, fontSize = 16.sp) else MaterialTheme.typography.bodyLarge,
        visualTransformation = if (secret && !shown) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            keyboardType = if (secret) KeyboardType.Password else keyboardType,
            imeAction = imeAction,
            autoCorrectEnabled = false,
        ),
        keyboardActions = KeyboardActions(onDone = { onDone?.invoke() }, onGo = { onDone?.invoke() }),
        trailingIcon = when {
            trailing != null -> trailing
            secret -> {
                {
                    IconButton(onClick = { shown = !shown }) {
                        Icon(
                            if (shown) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                            contentDescription = stringResource(if (shown) R.string.hide else R.string.show),
                            tint = Palette.Dim,
                        )
                    }
                }
            }
            else -> null
        },
    )
    }
    if (error != null) {
        Text(error, color = Palette.Danger, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(start = 16.dp, top = 4.dp))
    }
    }
}

/** A rounded panel holding related rows. */
@Composable
fun Panel(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier
            .fillMaxWidth()
            .glass(CardShape),
        content = content,
    )
}

@Composable
fun SectionLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text.uppercase(java.util.Locale.getDefault()),
        modifier = modifier.padding(start = 4.dp, bottom = 8.dp, top = 4.dp),
        color = Palette.Dim,
        style = MaterialTheme.typography.labelSmall.copy(shadow = TextLift),
        letterSpacing = 1.sp,
    )
}

/** The item's tile: a coloured square with its initial or an icon. */
@Composable
fun ItemTile(title: String, kind: String, size: Dp = 42.dp, icon: ImageVector? = null) {
    val hue = tileHue(kind, title)
    Box(
        Modifier
            .size(size)
            .clip(RoundedCornerShape(size * 0.28f))
            .background(Brush.linearGradient(listOf(hue, hue.copy(alpha = 0.65f)))),
        contentAlignment = Alignment.Center,
    ) {
        if (icon != null) {
            Icon(icon, contentDescription = null, tint = Color.White, modifier = Modifier.size(size * 0.5f))
        } else {
            Text(
                title.trim().firstOrNull()?.toString()?.uppercase(java.util.Locale.getDefault()) ?: "?",
                color = Color.White,
                fontWeight = FontWeight.SemiBold,
                fontSize = (size.value * 0.42f).sp,
            )
        }
    }
}

private val hues = listOf(
    Color(0xFF7262FF), Color(0xFF2E9BFF), Color(0xFF14B8A6), Color(0xFF22C55E),
    Color(0xFFF59E0B), Color(0xFFF97316), Color(0xFFEC4899), Color(0xFFEF4444), Color(0xFF8B5CF6),
)

fun tileHue(kind: String, title: String): Color = when (kind) {
    "card" -> Color(0xFF2E9BFF)
    "identity" -> Color(0xFF14B8A6)
    "note" -> Color(0xFFF59E0B)
    "authenticator" -> Color(0xFF22C55E)
    "wifi" -> Color(0xFF06B6D4)
    else -> hues[(title.lowercase().hashCode() and 0x7fffffff) % hues.size]
}

/**
 * The countdown around a one-time code. It drains smoothly with the clock: the share of the
 * [period] (seconds) left is worked out from the wall-clock time on every frame, and only the
 * drawing reads it, so the ring redraws without recomposing what is around it.
 */
@Composable
fun CountdownRing(period: Int, low: Boolean, size: Dp = 22.dp) {
    val color = if (low) Palette.Danger else Palette.Accent
    val length = period.coerceAtLeast(1) * 1000L
    val fraction = remember(length) { mutableStateOf(countdownFraction(length)) }
    LaunchedEffect(length) {
        while (true) {
            withFrameMillis { fraction.value = countdownFraction(length) }
        }
    }
    Canvas(Modifier.size(size)) {
        val stroke = 2.5.dp.toPx()
        val inset = stroke / 2
        drawArc(Palette.Line, 0f, 360f, false, Offset(inset, inset), Size(this.size.width - stroke, this.size.height - stroke), style = Stroke(stroke))
        drawArc(
            color, -90f, 360f * fraction.value, false, Offset(inset, inset),
            Size(this.size.width - stroke, this.size.height - stroke), style = Stroke(stroke, cap = StrokeCap.Round),
        )
    }
}

/** The share of a code's period of [length] milliseconds still left now, 1 → 0. */
private fun countdownFraction(length: Long): Float =
    (length - System.currentTimeMillis() % length).toFloat() / length

/** 0 – 4, as the vault rates passwords. */
@Composable
fun StrengthBar(level: Int, modifier: Modifier = Modifier) {
    val (color, label) = when (level) {
        0 -> Palette.Danger to R.string.strength_very_weak
        1 -> Palette.Danger to R.string.strength_weak
        2 -> Palette.Warn to R.string.strength_fair
        3 -> Palette.Success to R.string.strength_strong
        else -> Palette.Success to R.string.strength_very_strong
    }
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            repeat(5) { step ->
                Box(
                    Modifier
                        .weight(1f)
                        .height(4.dp)
                        .clip(RoundedCornerShape(2.dp))
                        .background(if (step <= level) color else Palette.Line),
                )
            }
        }
        Text(stringResource(label), color = color, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
fun Centered(modifier: Modifier = Modifier, padding: PaddingValues = PaddingValues(24.dp), content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.padding(padding),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
        content = content,
    )
}

@Composable
fun rememberToast(context: Context): (String) -> Unit = remember(context) {
    { text -> Toast.makeText(context, text, Toast.LENGTH_SHORT).show() }
}

object Clipboard {
    private val handler = Handler(Looper.getMainLooper())
    private var clear: Runnable? = null

    /**
     * Copies; a secret is marked sensitive (kept out of the clipboard preview and history on
     * Android 13+) and cleared after 30 seconds if it is still ours.
     */
    fun copy(context: Context, label: String, text: String, secret: Boolean) {
        val manager = context.getSystemService(ClipboardManager::class.java)
        val clip = ClipData.newPlainText(label, text)
        if (secret) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE", true)
            }
        }
        manager.setPrimaryClip(clip)
        clear?.let(handler::removeCallbacks)
        if (secret) {
            val task = Runnable {
                // In the background Android hides the clipboard (null): clear it then too.
                val current = try {
                    manager.primaryClip
                } catch (_: SecurityException) {
                    null
                }
                val ours = current == null || (current.itemCount > 0 && current.getItemAt(0).text?.toString() == text)
                if (ours) {
                    if (Build.VERSION.SDK_INT >= 28) manager.clearPrimaryClip() else manager.setPrimaryClip(ClipData.newPlainText("", ""))
                }
            }
            clear = task
            handler.postDelayed(task, 30_000)
        }
        // Android 13+ shows its own confirmation.
        if (Build.VERSION.SDK_INT < 33) Toast.makeText(context, context.getString(dev.xacnio.keycove.R.string.copied), Toast.LENGTH_SHORT).show()
    }
}
