package dev.xacnio.keycove.ui

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.SystemClock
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
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import dev.xacnio.keycove.R
import java.util.UUID
import uniffi.keycove_mobile.Rating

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
    /** A secret field's own buttons, after its eye (a generator's, say). */
    actions: @Composable (() -> Unit)? = null,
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
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = { shown = !shown }) {
                            Icon(
                                if (shown) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                                contentDescription = stringResource(if (shown) R.string.hide else R.string.show),
                                tint = Palette.Dim,
                            )
                        }
                        actions?.invoke()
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

/**
 * The item's tile: a coloured square with its initial or an icon. The colour and the letter are
 * the library's ([Item.tileColor], [Item.initial]), the same on every device and both watches.
 */
@Composable
fun ItemTile(item: uniffi.keycove_mobile.Item, size: Dp = 42.dp, icon: ImageVector? = null) {
    val hue = tileColor(item.tileColor)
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
                item.initial ?: "?",
                color = Color.White,
                fontWeight = FontWeight.SemiBold,
                fontSize = (size.value * 0.42f).sp,
            )
        }
    }
}

/** A tile colour the library gives as 0xRRGGBB ([Item.tileColor]), opaque. */
fun tileColor(rgb: UInt): Color = Color(0xFF000000.toInt() or rgb.toInt())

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
fun StrengthBar(rating: Rating, modifier: Modifier = Modifier) {
    // The library's label ("Very common" too), in the app's language.
    val level = rating.score.toInt()
    val label = rating.label
    val color = when (level) {
        0, 1 -> Palette.Danger
        2 -> Palette.Warn
        else -> Palette.Success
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
        Text(label, color = color, style = MaterialTheme.typography.labelMedium)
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
    { text -> if (Toaster.hosted) Toaster.show(text) else Toast.makeText(context, text, Toast.LENGTH_SHORT).show() }
}

/**
 * Every copy in the app goes through here. A secret is marked sensitive and taken off the
 * clipboard again after [dev.xacnio.keycove.Session.clipboardSeconds] if it is still ours.
 *
 * "Still ours" is read from the clip's description only, never the clip itself: on Android 12+
 * reading another app's clip makes the system say "Keycove pasted from your clipboard", while a
 * description read is only checked, not noted (ClipboardService.getPrimaryClipDescription). Our
 * copy carries a random token in its description's extras (with the system's timestamp and the
 * label as a fallback should a device drop the extras).
 *
 * The wipe runs twice over: a main-thread timer while the process lives, and an alarm a little
 * later that survives the process being killed ([ClipboardClearReceiver]). Whichever comes first
 * cancels the other. "Clipboard cleared" is said only when it really cleared.
 */
object Clipboard {
    private val handler = Handler(Looper.getMainLooper())
    private var clear: Runnable? = null

    private const val TOKEN = "dev.xacnio.keycove.clip_token"
    private const val EXTRA_TOKEN = "token"
    private const val EXTRA_STAMP = "stamp"
    private const val EXTRA_LABEL = "label"
    private const val ALARM_REQUEST = 0x434C

    /** The alarm's lead over the timer, which normally fires first and cancels it. */
    private const val ALARM_SLACK_MS = 3_000L

    /**
     * Copies; a secret is marked sensitive (kept out of the clipboard preview on Android 13+ and
     * out of Gboard's clipboard history, which reads the same key on older versions too) and
     * cleared later.
     */
    fun copy(context: Context, label: String, text: String, secret: Boolean) {
        val app = context.applicationContext
        val manager = app.getSystemService(ClipboardManager::class.java) ?: return
        val token = if (secret) UUID.randomUUID().toString() else null
        val clip = ClipData.newPlainText(label, text)
        if (token != null) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE", true)
                putString(TOKEN, token)
            }
        }
        // Whatever was waiting to be cleared is replaced by this copy.
        cancel(app)
        manager.setPrimaryClip(clip)
        val seconds = dev.xacnio.keycove.Session.clipboardSeconds
        if (token != null) {
            // The time the system stamped on it (0 when it can't be read from here).
            val stamp = description(manager)?.timestamp ?: 0L
            val task = Runnable {
                clear = null
                cancelAlarm(app)
                wipe(app, token, stamp, label)
            }
            clear = task
            handler.postDelayed(task, seconds * 1000L)
            scheduleAlarm(app, token, stamp, label, seconds * 1000L + ALARM_SLACK_MS)
        }
        // Android 13+ confirms a copy itself; the app adds when a secret goes, inside the app only.
        when {
            secret && Build.VERSION.SDK_INT >= 33 -> if (inApp()) Toaster.show(app.getString(R.string.copied_clears_in, seconds), top = true)
            secret -> say(app, app.getString(R.string.copied_clears_in, seconds))
            Build.VERSION.SDK_INT < 33 -> say(app, app.getString(R.string.copied))
        }
    }

    /** The alarm went off ([ClipboardClearReceiver]): perhaps in a new process. [done] once it is over. */
    internal fun alarm(context: Context, intent: Intent, done: () -> Unit = {}) {
        val token = intent.getStringExtra(EXTRA_TOKEN) ?: return done()
        clear?.let(handler::removeCallbacks)
        clear = null
        wipe(context.applicationContext, token, intent.getLongExtra(EXTRA_STAMP, 0L), intent.getStringExtra(EXTRA_LABEL).orEmpty(), done)
    }

    private const val FLUSH_GAP_MS = 150L
    private const val FLUSH_MARK = "dev.xacnio.keycove.clip_flush"

    /** The flush going on, so a new copy stops it, and what to call when it is over. */
    private var flushing: Runnable? = null
    private var flushDone: (() -> Unit)? = null

    /**
     * Pushes what keyboards' clipboard histories keep (Samsung Keyboard keeps even copies marked
     * sensitive, and no app can delete them) out with [entries] blank entries, each a little
     * different so none is merged with the one before; then clears the clipboard. Stops when
     * something else is copied meanwhile. The entries are not marked sensitive: they must be kept.
     */
    private fun flush(app: Context, manager: ClipboardManager, entries: Int, done: () -> Unit) {
        var step = 0
        val task = object : Runnable {
            override fun run() {
                val current = description(manager)
                // Copied over by someone else (only readable while in the foreground): leave it.
                if (step > 0 && current != null && current.extras?.getBoolean(FLUSH_MARK) != true) return finish(false)
                if (step == entries) return finish(true)
                val clip = ClipData.newPlainText("", "​".repeat(step + 1))
                clip.description.extras = PersistableBundle().apply { putBoolean(FLUSH_MARK, true) }
                try {
                    manager.setPrimaryClip(clip)
                } catch (_: RuntimeException) {
                    return finish(true)
                }
                step++
                handler.postDelayed(this, FLUSH_GAP_MS)
            }

            fun finish(clear: Boolean) {
                if (flushing === this) {
                    flushing = null
                    flushDone = null
                }
                if (clear) {
                    try {
                        if (Build.VERSION.SDK_INT >= 28) manager.clearPrimaryClip() else manager.setPrimaryClip(ClipData.newPlainText("", ""))
                    } catch (_: RuntimeException) {
                    }
                    say(app, app.getString(R.string.clipboard_cleared))
                }
                done()
            }
        }
        flushing = task
        flushDone = done
        handler.post(task)
    }

    /** Clears the clipboard if it still holds the copy [token], and says so. */
    private fun wipe(app: Context, token: String, stamp: Long, label: String, done: () -> Unit = {}) {
        val manager = app.getSystemService(ClipboardManager::class.java) ?: return
        val current = description(manager)
        // In the background (or with the device locked) Android hides the clipboard: null. It may
        // still be ours, so it is cleared then too.
        val ours = when {
            current == null -> true
            current.extras?.getString(TOKEN) != null -> current.extras?.getString(TOKEN) == token
            else -> stamp != 0L && current.timestamp == stamp && current.label?.toString() == label
        }
        if (!ours) return done()
        val entries = dev.xacnio.keycove.Session.clipboardHistoryEntries
        if (entries > 0) return flush(app, manager, entries, done)
        try {
            if (Build.VERSION.SDK_INT >= 28) manager.clearPrimaryClip() else manager.setPrimaryClip(ClipData.newPlainText("", ""))
        } catch (_: RuntimeException) {
            return done()
        }
        say(app, app.getString(R.string.clipboard_cleared))
        done()
    }

    private fun description(manager: ClipboardManager): ClipDescription? = try {
        manager.primaryClipDescription
    } catch (_: RuntimeException) {
        null
    }

    private fun cancel(app: Context) {
        clear?.let(handler::removeCallbacks)
        clear = null
        flushing?.let(handler::removeCallbacks)
        flushing = null
        flushDone?.invoke()
        flushDone = null
        cancelAlarm(app)
    }

    private fun alarmIntent(app: Context, token: String?, stamp: Long, label: String?, create: Boolean): PendingIntent? {
        val intent = Intent(app, ClipboardClearReceiver::class.java)
        if (token != null) intent.putExtra(EXTRA_TOKEN, token).putExtra(EXTRA_STAMP, stamp).putExtra(EXTRA_LABEL, label)
        val flags = PendingIntent.FLAG_IMMUTABLE or if (create) PendingIntent.FLAG_UPDATE_CURRENT else PendingIntent.FLAG_NO_CREATE
        return PendingIntent.getBroadcast(app, ALARM_REQUEST, intent, flags)
    }

    /** Inexact, so no exact-alarm permission; allowed while idle so Doze doesn't hold it for long. */
    private fun scheduleAlarm(app: Context, token: String, stamp: Long, label: String, delay: Long) {
        val pending = alarmIntent(app, token, stamp, label, create = true) ?: return
        val alarms = app.getSystemService(AlarmManager::class.java) ?: return
        alarms.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + delay, pending)
    }

    private fun cancelAlarm(app: Context) {
        val pending = alarmIntent(app, null, 0L, null, create = false) ?: return
        app.getSystemService(AlarmManager::class.java)?.cancel(pending)
        pending.cancel()
    }

    /** A Keycove screen is showing and draws [Toaster]'s messages. */
    private fun inApp(): Boolean =
        Toaster.hosted && ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    /** In the app's own toast when a screen of it shows, else the system's (text toasts may come from the background). */
    private fun say(app: Context, text: String) {
        if (inApp()) Toaster.show(text, top = true) else Toast.makeText(app, text, Toast.LENGTH_SHORT).show()
    }
}

/** [Clipboard]'s wipe when the app's process is gone by then (registered in the manifest, not exported). */
class ClipboardClearReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // The history flush takes a few seconds: the process is kept for it.
        val pending = goAsync()
        Clipboard.alarm(context, intent) { pending.finish() }
    }
}
