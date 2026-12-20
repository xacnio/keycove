package dev.xacnio.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.automirrored.outlined.CallSplit
import androidx.compose.material.icons.outlined.CloudDownload
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.LinkOff
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogProperties
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.ui.item.relativeTime
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.changeMasterPassword
import uniffi.keycove_mobile.checkMasterPassword
import uniffi.keycove_mobile.checkNewMasterPassword
import uniffi.keycove_mobile.deleteVault
import uniffi.keycove_mobile.normalizeSecretKey
import uniffi.keycove_mobile.sizeText
import uniffi.keycove_mobile.vaultNeedsSecretKey

private enum class ConflictStep { Choose, Keep, TakeOver }

/**
 * Drive holds a different vault than this phone's: sync stops until the person picks one.
 * Keeping this vault deletes the other one from Drive; using the other vault opens it with its
 * master password and Secret Key and puts it in this one's place.
 */
@Composable
fun VaultConflictDialog() {
    val status by CloudSync.status.collectAsState()
    val other = status.conflict.firstOrNull() ?: return
    var step by remember(other.id) { mutableStateOf(ConflictStep.Choose) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var secretKey by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    val badKey = stringResource(R.string.bad_secret_key)
    val context = LocalContext.current
    val replaced = stringResource(R.string.vault_replaced)
    val back = { step = ConflictStep.Choose; error = null }

    val keep = {
        busy = true
        error = null
        CloudSync.keepThisVault { failed ->
            busy = false
            error = failed
        }
    }
    val takeOver = takeOver@{
        // A two-secret vault needs its key; a password-only one opens with the password alone.
        val key = if (other.needsSecretKey) {
            val parsed = normalizeSecretKey(secretKey)
            if (parsed == null) {
                error = badKey
                return@takeOver
            }
            parsed
        } else {
            null
        }
        busy = true
        error = null
        CloudSync.useOtherVault(password.toByteArray(), key) { failed ->
            busy = false
            error = failed
            if (failed == null) {
                password = ""
                secretKey = ""
                android.widget.Toast.makeText(context, replaced, android.widget.Toast.LENGTH_SHORT).show()
            }
        }
    }

    AlertDialog(
        onDismissRequest = {},
        properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false),
        containerColor = Palette.Surface,
        title = {
            Text(
                stringResource(
                    when (step) {
                        ConflictStep.Choose -> R.string.conflict_title
                        ConflictStep.Keep -> R.string.conflict_keep_q
                        ConflictStep.TakeOver -> R.string.conflict_take_title
                    },
                ),
            )
        },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                when (step) {
                    ConflictStep.Choose -> {
                        val when_ = runCatching { relativeTime(java.time.Instant.parse(other.modified).toEpochMilli()) }.getOrDefault("")
                        Text(
                            stringResource(R.string.conflict_text, pluralStringResource(R.plurals.conflict_devices, other.devices, other.devices), when_),
                            color = Palette.Dim,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Text(
                            stringResource(R.string.conflict_size, sizeText(other.size.coerceAtLeast(0).toULong())) + "\n" +
                                stringResource(if (other.needsSecretKey) R.string.conflict_type_secret else R.string.conflict_type_password),
                            color = Palette.Dim,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Text(
                            stringResource(R.string.conflict_contents_hidden),
                            color = Palette.Mute,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        ChoiceRow(Icons.Outlined.CloudDone, Palette.Success, stringResource(R.string.conflict_keep), stringResource(R.string.conflict_keep_text), !busy) {
                            step = ConflictStep.Keep
                            error = null
                        }
                        // The other vault may be another profile's (here or on another phone): both stay.
                        ChoiceRow(Icons.AutoMirrored.Outlined.CallSplit, Palette.AccentText, stringResource(R.string.sync_keep_both), stringResource(R.string.sync_keep_both_text), !busy) {
                            busy = true
                            error = null
                            CloudSync.keepBoth { failed ->
                                busy = false
                                error = failed
                            }
                        }
                        ChoiceRow(Icons.Outlined.CloudDownload, Palette.AccentText, stringResource(R.string.conflict_take), stringResource(R.string.conflict_take_text), !busy) {
                            step = ConflictStep.TakeOver
                            error = null
                        }
                        ChoiceRow(Icons.Outlined.LinkOff, Palette.Danger, stringResource(R.string.conflict_stop), stringResource(R.string.conflict_stop_text), !busy) {
                            CloudSync.disconnect()
                        }
                    }
                    ConflictStep.Keep -> Text(stringResource(R.string.conflict_keep_warning), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                    ConflictStep.TakeOver -> {
                        Text(
                            stringResource(if (other.needsSecretKey) R.string.conflict_take_warning else R.string.conflict_take_warning_simple),
                            color = Palette.Dim, style = MaterialTheme.typography.bodyMedium,
                        )
                        if (other.needsSecretKey) {
                            KcField(secretKey, { secretKey = it; error = null }, stringResource(R.string.secret_key), mono = true)
                        }
                        KcField(
                            password, { password = it; error = null }, stringResource(R.string.master_password),
                            secret = true, imeAction = ImeAction.Go, onDone = { if (!busy && password.isNotEmpty()) takeOver() },
                        )
                    }
                }
                error?.let { Text(it, color = Palette.Danger, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            when (step) {
                ConflictStep.Choose -> {}
                ConflictStep.Keep -> PrimaryButton(stringResource(R.string.conflict_keep_confirm), keep, busy = busy)
                ConflictStep.TakeOver -> PrimaryButton(
                    stringResource(R.string.conflict_take_confirm), { takeOver() },
                    enabled = password.isNotEmpty() && (!other.needsSecretKey || secretKey.isNotBlank()), busy = busy,
                )
            }
        },
        dismissButton = {
            if (step != ConflictStep.Choose && !busy) QuietButton(stringResource(R.string.back), back, color = Palette.Dim)
        },
    )
}

@Composable
private fun ChoiceRow(icon: ImageVector, tint: Color, title: String, text: String, enabled: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(FieldShape)
            .background(Palette.Raised)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(icon, null, tint = tint, modifier = Modifier.size(22.dp))
        Column(Modifier.weight(1f)) {
            Text(title, color = if (tint == Palette.Danger) Palette.Danger else Palette.Text, fontWeight = FontWeight.SemiBold)
            Text(text, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/**
 * Forgot the master password or the Secret Key: deletes Keycove's vault on this phone (after
 * typing the confirmation word) and starts over from setup. Other devices and Drive keep theirs.
 */
@Composable
fun ResetDialog(onDismiss: () -> Unit) {
    var typed by remember { mutableStateOf("") }
    val word = stringResource(R.string.reset_word)
    val ready = typed.trim().equals(word, ignoreCase = true)
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.reset_q)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.reset_warning), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                Text(stringResource(R.string.reset_type, word), color = Palette.Text, style = MaterialTheme.typography.bodyMedium)
                KcField(typed, { typed = it }, word, imeAction = ImeAction.Done)
            }
        },
        confirmButton = {
            QuietButton(stringResource(R.string.reset), {
                if (!ready) return@QuietButton
                CloudSync.disconnect()
                deleteVault()
                Keys.clearAll()
                onDismiss()
                Session.refresh()
            }, color = if (ready) Palette.Danger else Palette.Mute)
        },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onDismiss, color = Palette.Dim) },
    )
}

/** Shows the Secret Key again (for a new device) after the master password checks out. */
@Composable
fun SecretKeyDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var password by remember { mutableStateOf("") }
    var shown by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val wrong = stringResource(R.string.wrong_master_password)
    val missing = stringResource(R.string.secret_key_missing)
    val check = check@{
        if (password.isEmpty() || busy) return@check
        val key = Keys.secretKey()
        if (key == null) {
            error = missing
            return@check
        }
        busy = true
        scope.launch {
            try {
                val right = Session.work { checkMasterPassword(password.toByteArray(), key) }
                if (right) shown = key else error = wrong
            } catch (failed: KeycoveException) {
                error = failed.message
            }
            password = ""
            busy = false
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.show_secret_key)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                val key = shown
                if (key == null) {
                    Text(stringResource(R.string.show_secret_key_ask), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                    KcField(
                        password, { password = it; error = null }, stringResource(R.string.master_password),
                        secret = true, imeAction = ImeAction.Go, onDone = check, error = error,
                    )
                } else {
                    Text(stringResource(R.string.show_secret_key_shown), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                    Panel {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            Text(key, fontFamily = GeistMono, fontSize = 16.sp, lineHeight = 24.sp, color = Palette.Text)
                            Row(
                                Modifier
                                    .clip(FieldShape)
                                    .clickable { Clipboard.copy(context, "Secret Key", key, secret = true) }
                                    .padding(vertical = 6.dp, horizontal = 2.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Icon(Icons.Outlined.ContentCopy, null, tint = Palette.AccentText, modifier = Modifier.size(18.dp))
                                Text(stringResource(R.string.copy), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (shown == null) {
                PrimaryButton(stringResource(R.string.show), check, enabled = password.isNotEmpty(), busy = busy)
            } else {
                QuietButton(stringResource(R.string.close), onDismiss)
            }
        },
        dismissButton = { if (shown == null) QuietButton(stringResource(R.string.cancel), onDismiss, color = Palette.Dim) },
    )
}

/**
 * Changes the vault's master password. Asks for the current one and the new one twice; the Secret
 * Key (for a two-secret vault) comes from this device, so it is not asked for. The new password
 * reaches the other devices on the next sync.
 */
@Composable
fun ChangePasswordDialog(onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var current by remember { mutableStateOf("") }
    var next by remember { mutableStateOf("") }
    var confirm by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val wrong = stringResource(R.string.wrong_master_password)
    val done = stringResource(R.string.master_password_changed)
    val context = LocalContext.current
    val submit = submit@{
        if (current.isEmpty() || next.isEmpty() || busy) return@submit
        // The library's rules for a new master password (at least 10 characters, a fair one without
        // a Secret Key, both entries the same) in its words; changing checks them again.
        val problem = checkNewMasterPassword(next.toByteArray(), confirm.toByteArray(), !vaultNeedsSecretKey())
        if (problem != null) {
            error = problem.message
            return@submit
        }
        busy = true
        scope.launch {
            try {
                Session.work { changeMasterPassword(current.toByteArray(), next.toByteArray(), Keys.secretKey() ?: "") }
                android.widget.Toast.makeText(context, done, android.widget.Toast.LENGTH_SHORT).show()
                onDismiss()
            } catch (failed: KeycoveException) {
                error = if (failed is KeycoveException.WrongCredentials) wrong else failed.message
                busy = false
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.change_master_password)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    stringResource(R.string.change_master_password_text),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodyMedium,
                )
                KcField(
                    current, { current = it; error = null }, stringResource(R.string.current_password),
                    secret = true, imeAction = ImeAction.Next,
                )
                KcField(
                    next, { next = it; error = null }, stringResource(R.string.new_password),
                    secret = true, imeAction = ImeAction.Next,
                )
                KcField(
                    confirm, { confirm = it; error = null }, stringResource(R.string.confirm_password),
                    secret = true, imeAction = ImeAction.Go, onDone = submit, error = error,
                )
            }
        },
        confirmButton = {
            PrimaryButton(
                stringResource(R.string.change),
                submit,
                enabled = current.isNotEmpty() && next.isNotEmpty() && confirm.isNotEmpty(),
                busy = busy,
            )
        },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onDismiss, color = Palette.Dim) },
    )
}
