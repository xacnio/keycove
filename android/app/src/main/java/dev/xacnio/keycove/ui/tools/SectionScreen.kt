// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.tools

import android.content.Context
import android.content.ContextWrapper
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
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.Shield
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.Biometric
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.FormScreen
import dev.xacnio.keycove.ui.ItemTile
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.SectionLabel
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.changeSectionPassword
import uniffi.keycove_mobile.checkNewSectionPassword
import uniffi.keycove_mobile.createSection
import uniffi.keycove_mobile.kinds
import uniffi.keycove_mobile.lockedCount
import uniffi.keycove_mobile.removeSection
import uniffi.keycove_mobile.sectionKey
import uniffi.keycove_mobile.sectionState
import uniffi.keycove_mobile.unlockSection
import uniffi.keycove_mobile.unlockSectionWithKey
import uniffi.keycove_mobile.vaultId

private fun Context.fragmentActivity(): FragmentActivity? {
    var context: Context? = this
    while (context is ContextWrapper) {
        if (context is FragmentActivity) return context
        context = context.baseContext
    }
    return null
}

/** Seals the section key for biometrics. Only after the master password, or for the same fingers. */
private fun armFingerprint(context: Context) {
    if (!SectionLock.wanted || !Biometric.available(context)) return
    val id = vaultId() ?: return
    val key = sectionKey() ?: return
    SectionLock.seal(key, id)
}

@Composable
fun SectionScreen(onBack: () -> Unit, onOpen: (String) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val items by Session.itemList.collectAsState()
    val lockChanges by SectionLock.changes.collectAsState()
    var state by remember { mutableStateOf<String?>(null) }
    var hidden by remember { mutableIntStateOf(0) }
    var refreshes by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Pair<String, Boolean>?>(null) }
    // Passkeys too, though the menus list them as everyday.
    val held = remember { kinds().filter { it.goesInSection }.associate { it.kind to it.name } }

    LaunchedEffect(items, lockChanges, refreshes) {
        state = try {
            sectionState()
        } catch (_: KeycoveException) {
            null
        }
        hidden = try {
            lockedCount().toInt()
        } catch (_: KeycoveException) {
            0
        }
    }
    // Being here counts as use: restarts the lock timer.
    LaunchedEffect(state) { if (state == "open") SectionLock.touch() }

    val unlocked = stringResource(R.string.tools_section_unlocked_toast)
    val lockedToast = stringResource(R.string.tools_section_locked_toast)
    val fingerprintChanged = stringResource(R.string.tools_section_fingerprint_changed)

    fun opened() {
        // Fingers or faces added since turn it off; it isn't sealed for them unasked.
        val changed = SectionLock.wanted && SectionLock.opener() == null
        if (changed) SectionLock.wanted = false
        SectionLock.opened()
        Session.reload(quiet = true)
        message = if (changed) fingerprintChanged to false else null
        toast(unlocked)
        refreshes++
    }

    fun unlockWithPassword(password: String, done: () -> Unit) {
        if (busy) return
        busy = true
        message = null
        scope.launch {
            try {
                Session.work { unlockSection(password.toByteArray(), Keys.secretKey().orEmpty()) }
                done()
                opened()
            } catch (failed: KeycoveException) {
                message = failed.message.orEmpty() to false
            } finally {
                busy = false
            }
        }
    }

    val promptTitle = stringResource(R.string.tools_section_fingerprint_prompt)
    val promptNegative = stringResource(R.string.tools_section_use_password)
    val lockedOut = stringResource(R.string.tools_section_fingerprint_lockout)

    fun unlockWithFingerprint() {
        val activity = context.fragmentActivity() ?: return
        if (busy) return
        val cipher = SectionLock.opener()
        if (cipher == null) {
            message = fingerprintChanged to false
            refreshes++
            return
        }
        SectionLock.prompt(activity, promptTitle, promptNegative, lockedOut, cipher, onFallback = { text ->
            if (text != null) message = text to false
        }) { ready ->
            busy = true
            scope.launch {
                try {
                    Session.work { unlockSectionWithKey(SectionLock.open(ready)) }
                    opened()
                } catch (failed: KeycoveException) {
                    SectionLock.wanted = false
                    message = failed.message.orEmpty() to false
                } catch (_: Exception) {
                    SectionLock.wanted = false
                    message = fingerprintChanged to false
                } finally {
                    busy = false
                    refreshes++
                }
            }
        }
    }

    val canFingerprint = state == "locked" && Biometric.available(context) && SectionLock.ready(vaultId())
    // Like the vault lock screen: prompt for biometrics once, at first.
    var prompted by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(canFingerprint) {
        if (canFingerprint && !prompted) {
            prompted = true
            unlockWithFingerprint()
        }
    }

    FormScreen(stringResource(R.string.tools_section_title), onBack) {
        when (state) {
            "off" -> CreateSection(busy, message, onCreate = { password, confirm, done ->
                busy = true
                message = null
                scope.launch {
                    try {
                        val moved = Session.work {
                            createSection(password.toByteArray(), confirm.toByteArray(), Keys.secretKey().orEmpty()).toInt()
                        }
                        done()
                        SectionLock.opened()
                        Session.reload()
                        val text = context.resources.getQuantityString(R.plurals.tools_section_created, moved, moved)
                        message = text to true
                        toast(text)
                        refreshes++
                    } catch (failed: KeycoveException) {
                        message = failed.message.orEmpty() to false
                    } finally {
                        busy = false
                    }
                }
            }, onError = { message = it to false })

            "locked" -> UnlockSection(
                hidden = hidden,
                busy = busy,
                error = message?.takeIf { !it.second }?.first,
                canFingerprint = canFingerprint,
                onUnlock = ::unlockWithPassword,
                onFingerprint = ::unlockWithFingerprint,
                onTyping = { message = null },
            )

            "open" -> OpenSection(
                items = items.filter { it.kind in held && !it.trashed },
                kindNames = held,
                busy = busy,
                message = message,
                onOpen = { id ->
                    SectionLock.touch()
                    onOpen(id)
                },
                onLock = {
                    message = null
                    SectionLock.lockNow()
                    toast(lockedToast)
                },
                onFingerprint = { on ->
                    SectionLock.touch()
                    if (on) {
                        SectionLock.wanted = true
                        scope.launch {
                            message = try {
                                Session.work { armFingerprint(context) }
                                context.getString(R.string.tools_section_fingerprint_on) to true
                            } catch (_: Exception) {
                                SectionLock.wanted = false
                                context.getString(R.string.tools_section_fingerprint_failed) to false
                            }
                            refreshes++
                        }
                    } else {
                        SectionLock.wanted = false
                        message = context.getString(R.string.tools_section_fingerprint_off) to true
                        refreshes++
                    }
                },
                onChange = { password, confirm, done ->
                    SectionLock.touch()
                    busy = true
                    message = null
                    scope.launch {
                        try {
                            Session.work {
                                changeSectionPassword(password.toByteArray(), confirm.toByteArray(), Keys.secretKey().orEmpty())
                                // Seal the new key for the same fingers.
                                try {
                                    if (SectionLock.wanted && SectionLock.opener() != null) armFingerprint(context) else SectionLock.wanted = false
                                } catch (_: Exception) {
                                    SectionLock.wanted = false
                                }
                            }
                            done()
                            Session.reload()
                            message = context.getString(R.string.tools_section_changed) to true
                        } catch (failed: KeycoveException) {
                            message = failed.message.orEmpty() to false
                        } finally {
                            busy = false
                        }
                    }
                },
                onRemove = {
                    busy = true
                    message = null
                    scope.launch {
                        try {
                            val moved = Session.work { removeSection().toInt() }
                            SectionLock.wanted = false
                            Session.reload()
                            val text = context.resources.getQuantityString(R.plurals.tools_section_removed, moved, moved)
                            message = text to true
                            toast(text)
                            refreshes++
                        } catch (failed: KeycoveException) {
                            message = failed.message.orEmpty() to false
                        } finally {
                            busy = false
                        }
                    }
                },
                onError = { message = it to false },
            )

            else -> Box(Modifier.fillMaxWidth().padding(top = 60.dp), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(color = Palette.Accent)
            }
        }
    }
}

/** Quick check before the slow work (library rule); null if fine. */
private fun passwordProblem(password: String, confirm: String): String? =
    checkNewSectionPassword(password.toByteArray(), confirm.toByteArray())?.message

@Composable
private fun PasswordPair(
    busy: Boolean,
    button: String,
    busyButton: String,
    onSubmit: (String, String, () -> Unit) -> Unit,
    onError: (String) -> Unit,
) {
    var password by remember { mutableStateOf("") }
    var confirm by remember { mutableStateOf("") }
    val problem = remember(password, confirm) { passwordProblem(password, confirm) }
    val submit = {
        if (!busy) {
            if (problem != null) {
                onError(problem)
            } else {
                onSubmit(password, confirm) {
                    password = ""
                    confirm = ""
                }
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        KcField(password, { password = it }, stringResource(R.string.tools_section_new_password), secret = true)
        KcField(
            confirm,
            { confirm = it },
            stringResource(R.string.tools_section_confirm_password),
            secret = true,
            imeAction = ImeAction.Done,
            onDone = submit,
            error = if (confirm.isNotEmpty() && confirm != password && confirm.length >= password.length) stringResource(R.string.tools_section_mismatch) else null,
        )
        PrimaryButton(
            if (busy) busyButton else button,
            onClick = submit,
            modifier = Modifier.fillMaxWidth(),
            enabled = password.isNotEmpty() && confirm.isNotEmpty(),
            busy = busy,
        )
    }
}

@Composable
private fun MessageNote(message: Pair<String, Boolean>?) {
    message?.let { (text, good) -> Note(text, if (good) Palette.Success else Palette.Danger) }
}

@Composable
private fun CreateSection(
    busy: Boolean,
    message: Pair<String, Boolean>?,
    onCreate: (String, String, () -> Unit) -> Unit,
    onError: (String) -> Unit,
) {
    Hero(Icons.Outlined.Shield, Palette.AccentText, stringResource(R.string.tools_section_off_title), stringResource(R.string.tools_section_off_text))
    Note(stringResource(R.string.tools_section_forget_warning), Palette.Warn, Icons.Outlined.Shield)
    PasswordPair(busy, stringResource(R.string.tools_section_create), stringResource(R.string.tools_section_creating), onCreate, onError)
    MessageNote(message)
}

@Composable
private fun UnlockSection(
    hidden: Int,
    busy: Boolean,
    error: String?,
    canFingerprint: Boolean,
    onUnlock: (String, () -> Unit) -> Unit,
    onFingerprint: () -> Unit,
    onTyping: () -> Unit,
) {
    var password by remember { mutableStateOf("") }
    val submit = { if (password.isNotEmpty()) onUnlock(password) { password = "" } }
    Hero(
        Icons.Outlined.Lock,
        Palette.AccentText,
        stringResource(R.string.tools_section_locked_title),
        pluralStringResource(R.plurals.tools_section_locked_text, hidden, hidden),
    )
    KcField(
        password,
        {
            password = it
            onTyping()
        },
        stringResource(R.string.tools_section_password),
        secret = true,
        imeAction = ImeAction.Done,
        onDone = submit,
        error = error,
    )
    PrimaryButton(
        stringResource(if (busy) R.string.tools_section_unlocking else R.string.tools_section_unlock),
        onClick = submit,
        modifier = Modifier.fillMaxWidth(),
        enabled = password.isNotEmpty(),
        busy = busy,
    )
    if (canFingerprint) {
        SecondaryButton(
            stringResource(R.string.tools_section_unlock_fingerprint),
            onClick = onFingerprint,
            modifier = Modifier.fillMaxWidth(),
            icon = Icons.Outlined.Fingerprint,
            enabled = !busy,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OpenSection(
    items: List<Item>,
    kindNames: Map<String, String>,
    busy: Boolean,
    message: Pair<String, Boolean>?,
    onOpen: (String) -> Unit,
    onLock: () -> Unit,
    onFingerprint: (Boolean) -> Unit,
    onChange: (String, String, () -> Unit) -> Unit,
    onRemove: () -> Unit,
    onError: (String) -> Unit,
) {
    val context = LocalContext.current
    var confirmRemove by remember { mutableStateOf(false) }
    var minutes by remember { mutableIntStateOf(SectionLock.minutes) }
    var fingerprint by remember { mutableStateOf(SectionLock.wanted) }
    var askingPassword by remember { mutableStateOf(false) }
    if (askingPassword) {
        dev.xacnio.keycove.ui.settings.BiometricPasswordDialog(onDismiss = { askingPassword = false }) {
            askingPassword = false
            fingerprint = true
            onFingerprint(true)
        }
    }

    if (confirmRemove) {
        AlertDialog(
            onDismissRequest = { confirmRemove = false },
            containerColor = Palette.Surface,
            icon = { Icon(Icons.Outlined.DeleteOutline, null, tint = Palette.Danger) },
            title = { Text(stringResource(R.string.tools_section_remove_title)) },
            text = { Text(pluralStringResource(R.plurals.tools_section_remove_text, items.size, items.size), color = Palette.Dim) },
            confirmButton = {
                TextButton(onClick = {
                    confirmRemove = false
                    onRemove()
                }) { Text(stringResource(R.string.tools_section_remove), color = Palette.Danger) }
            },
            dismissButton = {
                TextButton(onClick = { confirmRemove = false }) { Text(stringResource(R.string.cancel), color = Palette.Dim) }
            },
        )
    }

    Panel {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(
                Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(Palette.Success.copy(alpha = 0.14f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Outlined.LockOpen, null, tint = Palette.Success, modifier = Modifier.size(20.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.tools_section_open_title), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.tools_section_open_text), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
        }
        Box(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
            SecondaryButton(stringResource(R.string.tools_section_lock_now), onClick = onLock, modifier = Modifier.fillMaxWidth(), icon = Icons.Outlined.Lock, enabled = !busy)
        }
    }
    MessageNote(message)

    SectionLabel(pluralStringResource(R.plurals.tools_section_items, items.size, items.size))
    Panel {
        if (items.isEmpty()) {
            Text(
                stringResource(R.string.tools_section_empty),
                modifier = Modifier.fillMaxWidth().padding(20.dp),
                color = Palette.Mute,
                style = MaterialTheme.typography.bodyMedium,
                textAlign = TextAlign.Center,
            )
        } else {
            items.forEachIndexed { index, item ->
                if (index > 0) Rule()
                SectionItemRow(item, kindNames[item.kind].orEmpty()) { onOpen(item.id) }
            }
        }
    }

    SectionLabel(stringResource(R.string.tools_section_settings))
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(stringResource(R.string.tools_section_autolock), style = MaterialTheme.typography.bodyLarge)
            Text(stringResource(R.string.tools_section_autolock_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                // The library's choices (0: lock with the vault).
                for (value in Session.defaults.sectionLockChoices.map { it.toInt() }) {
                    val label = when (value) {
                        0 -> stringResource(R.string.tools_section_lock_with_vault)
                        1 -> stringResource(R.string.tools_section_lock_1)
                        5 -> stringResource(R.string.tools_section_lock_5)
                        15 -> stringResource(R.string.tools_section_lock_15)
                        60 -> stringResource(R.string.tools_section_lock_60)
                        else -> stringResource(R.string.lock_leave_minutes, value)
                    }
                    Choice(label, minutes == value, {
                        minutes = value
                        SectionLock.minutes = value
                    })
                }
            }
        }
        if (Biometric.available(context)) {
            Rule()
            SwitchRow(
                stringResource(R.string.tools_section_fingerprint),
                fingerprint,
                { on ->
                    if (on) {
                        askingPassword = true
                    } else {
                        fingerprint = false
                        onFingerprint(false)
                    }
                },
                hint = stringResource(R.string.tools_section_fingerprint_hint),
                enabled = !busy,
            )
        }
    }

    SectionLabel(stringResource(R.string.tools_section_change_title))
    PasswordPair(busy, stringResource(R.string.tools_section_change), stringResource(R.string.tools_section_saving), onChange, onError)
    Text(stringResource(R.string.tools_section_change_note), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)

    Spacer(Modifier.height(4.dp))
    SecondaryButton(
        stringResource(R.string.tools_section_remove),
        onClick = { confirmRemove = true },
        modifier = Modifier.fillMaxWidth(),
        icon = Icons.Outlined.DeleteOutline,
        color = Palette.Danger,
        enabled = !busy,
    )
}

@Composable
private fun SectionItemRow(item: Item, kind: String, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ItemTile(item, size = 38.dp)
        Column(Modifier.weight(1f)) {
            Text(
                item.title.ifBlank { stringResource(R.string.untitled) },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val second = listOf(kind, item.subtitle).filter { it.isNotBlank() }.joinToString(" · ")
            if (second.isNotEmpty()) {
                Text(second, color = Palette.Mute, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute)
    }
}

@Composable
private fun Hero(icon: androidx.compose.ui.graphics.vector.ImageVector, tint: androidx.compose.ui.graphics.Color, title: String, text: String) {
    Column(
        Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier
                .size(56.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(Palette.Raised)
                .border(1.dp, Palette.Line, RoundedCornerShape(16.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, tint = tint, modifier = Modifier.size(26.dp))
        }
        Text(title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        Text(text, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
    }
}
