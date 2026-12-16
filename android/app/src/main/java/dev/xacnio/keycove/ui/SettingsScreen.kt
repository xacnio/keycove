package dev.xacnio.keycove.ui

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Accessibility
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.Upload
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.BuildConfig
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.deleteVault
import uniffi.keycove_mobile.exportBackup
import uniffi.keycove_mobile.mergeBackup
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.res.pluralStringResource
import dev.xacnio.keycove.ui.home.glyphIcon
import uniffi.keycove_mobile.lockedCount
import uniffi.keycove_mobile.sectionState
import uniffi.keycove_mobile.trashedItems
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@Composable
/** [onOpen] opens a tool by its route: `generator`, `audit`, `section`, `trash`. */
fun SettingsScreen(onBack: () -> Unit, onOpen: (String) -> Unit = {}) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    var refresh by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        refresh++
        onPauseOrDispose { }
    }
    val autofill = remember(refresh) { Features.autofillOn(context) }
    val accessibility = remember(refresh) { Features.accessibilityOn(context) }
    var bubble by remember { mutableStateOf(Features.bubble) }
    var bubbleOnlyLogins by remember { mutableStateOf(Features.bubbleOnlyLogins) }
    var lockMinutes by remember { mutableIntStateOf(Session.lockMinutes) }
    var lockWithScreen by remember { mutableStateOf(Session.lockWithScreen) }
    var choosingLock by remember { mutableStateOf(false) }
    var confirmRemove by remember { mutableStateOf(false) }

    val saved = stringResource(R.string.backup_saved)
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            try {
                val bytes = Session.work { exportBackup() }
                context.contentResolver.openOutputStream(uri)?.use { it.write(bytes) }
                toast(saved)
            } catch (failed: Exception) {
                toast(failed.message.orEmpty())
            }
        }
    }
    val merged = stringResource(R.string.merge_done)
    val merge = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            try {
                val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return@launch
                val summary = Session.work { mergeBackup(bytes) }
                Session.reload()
                toast(String.format(merged, summary.added.toInt(), summary.updated.toInt(), summary.removed.toInt()))
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            }
        }
    }

    FormScreen(stringResource(R.string.settings), onBack) {
        SectionLabel(stringResource(R.string.section_autofill))
        Panel {
            StatusRow(
                Icons.Outlined.Keyboard,
                stringResource(R.string.autofill_service),
                stringResource(if (autofill) R.string.autofill_on_text else R.string.autofill_off_text),
                autofill,
            ) { Features.openAutofillSettings(context) }
            HorizontalDivider(color = Palette.Line)
            StatusRow(
                Icons.Outlined.Accessibility,
                stringResource(R.string.floating_button),
                stringResource(if (accessibility) R.string.floating_on_text else R.string.floating_off_text),
                accessibility,
            ) { Features.openAccessibilitySettings(context) }
            if (accessibility) {
                HorizontalDivider(color = Palette.Line)
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    SwitchRow(stringResource(R.string.show_floating_button), bubble) {
                        bubble = it
                        Features.bubble = it
                    }
                    SwitchRow(stringResource(R.string.only_sign_in_forms), bubbleOnlyLogins, stringResource(R.string.only_sign_in_forms_text)) {
                        bubbleOnlyLogins = it
                        Features.bubbleOnlyLogins = it
                    }
                }
            }
        }
        if (autofill) {
            Text(stringResource(R.string.chrome_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 4.dp))
        }

        SyncSection(toast)

        AppearanceSection(toast)

        SectionLabel(stringResource(R.string.section_security))
        Panel {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                SwitchRow(stringResource(R.string.lock_with_screen), lockWithScreen) {
                    lockWithScreen = it
                    Session.lockWithScreen = it
                }
            }
            HorizontalDivider(color = Palette.Line)
            LinkRow(null, stringResource(R.string.auto_lock), lockLabel(lockMinutes)) { choosingLock = true }
        }

        ToolsSection(refresh, onOpen)

        SectionLabel(stringResource(R.string.section_backup))
        Panel {
            LinkRow(Icons.Outlined.Download, stringResource(R.string.save_backup), stringResource(R.string.save_backup_text)) {
                val day = SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).format(Date())
                save.launch("Keycove-backup-$day.kcbackup")
            }
            HorizontalDivider(color = Palette.Line)
            LinkRow(Icons.Outlined.Upload, stringResource(R.string.merge_backup), stringResource(R.string.merge_backup_text)) {
                merge.launch(arrayOf("*/*"))
            }
        }

        SectionLabel(stringResource(R.string.section_phone))
        Panel {
            LinkRow(null, stringResource(R.string.remove_vault), stringResource(R.string.remove_vault_text), danger = true) { confirmRemove = true }
        }
        Text("Keycove ${BuildConfig.VERSION_NAME}", color = Palette.Mute, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(4.dp))
    }

    if (choosingLock) {
        AlertDialog(
            onDismissRequest = { choosingLock = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.auto_lock)) },
            text = {
                Column {
                    listOf(1, 5, 15, 60, 0).forEach { minutes ->
                        Row(
                            Modifier.fillMaxWidth().clip(FieldShape).clickable {
                                lockMinutes = minutes
                                Session.lockMinutes = minutes
                                choosingLock = false
                            }.padding(vertical = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = minutes == lockMinutes, onClick = null,
                                colors = RadioButtonDefaults.colors(selectedColor = Palette.Accent),
                                modifier = Modifier.padding(12.dp),
                            )
                            Text(lockLabel(minutes))
                        }
                    }
                }
            },
            confirmButton = {},
        )
    }
    if (confirmRemove) {
        AlertDialog(
            onDismissRequest = { confirmRemove = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.remove_vault_q)) },
            text = { Text(stringResource(R.string.remove_vault_warning)) },
            confirmButton = {
                QuietButton(stringResource(R.string.remove), {
                    deleteVault()
                    Keys.clearAll()
                    confirmRemove = false
                    Session.refresh()
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { confirmRemove = false }, color = Palette.Dim) },
        )
    }
}

/** The desktop's sidebar tools, which have no room of their own on the phone's home. */
@Composable
private fun ToolsSection(refresh: Int, onOpen: (String) -> Unit) {
    val all by Session.itemList.collectAsState()
    val section = remember(all, refresh) {
        try {
            sectionState() to lockedCount().toInt()
        } catch (_: KeycoveException) {
            "off" to 0
        }
    }
    val trash = remember(all, refresh) {
        try {
            trashedItems().size
        } catch (_: KeycoveException) {
            0
        }
    }
    SectionLabel(stringResource(R.string.home_tools))
    Panel {
        LinkRow(glyphIcon("Sparkle"), stringResource(R.string.home_generator), stringResource(R.string.home_generator_text)) { onOpen("generator") }
        HorizontalDivider(color = Palette.Line)
        LinkRow(glyphIcon("ShieldCheck"), stringResource(R.string.home_audit), stringResource(R.string.home_audit_text)) { onOpen("audit") }
        HorizontalDivider(color = Palette.Line)
        LinkRow(
            if (section.first == "open") Icons.Outlined.LockOpen else Icons.Outlined.Lock,
            stringResource(R.string.home_protected_section),
            when (section.first) {
                "locked" -> pluralStringResource(R.plurals.home_section_locked_text, section.second, section.second)
                "open" -> stringResource(R.string.home_section_open_text)
                else -> stringResource(R.string.home_section_off_text)
            },
        ) { onOpen("section") }
        HorizontalDivider(color = Palette.Line)
        LinkRow(
            glyphIcon("Trash"),
            stringResource(R.string.home_trash),
            if (trash == 0) stringResource(R.string.home_trash_empty_short) else pluralStringResource(R.plurals.home_trash_text, trash, trash),
        ) { onOpen("trash") }
    }
}

@Composable
private fun lockLabel(minutes: Int): String = when (minutes) {
    0 -> stringResource(R.string.lock_never)
    60 -> stringResource(R.string.lock_hour)
    else -> stringResource(R.string.lock_minutes, minutes)
}

@Composable
private fun StatusRow(icon: ImageVector, title: String, text: String, on: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Icon(icon, null, tint = if (on) Palette.AccentText else Palette.Dim)
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(title, style = MaterialTheme.typography.titleSmall)
                Box(Modifier.size(8.dp).clip(CircleShape).background(if (on) Palette.Success else Palette.Mute))
                Text(
                    stringResource(if (on) R.string.on else R.string.off),
                    color = if (on) Palette.Success else Palette.Mute,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            Spacer(Modifier.height(2.dp))
            Text(text, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute)
    }
}

@Composable
private fun LinkRow(icon: ImageVector?, title: String, text: String, danger: Boolean = false, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = Palette.Dim)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall, color = if (danger) Palette.Danger else Palette.Text)
            Text(text, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute)
    }
}
