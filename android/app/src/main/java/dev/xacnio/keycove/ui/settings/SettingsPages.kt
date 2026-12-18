package dev.xacnio.keycove.ui.settings

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Accessibility
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material.icons.outlined.GppGood
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.Password
import androidx.compose.material.icons.outlined.ScreenLockPortrait
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material.icons.outlined.Upload
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.Watch
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Biometric
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.WatchSync
import dev.xacnio.keycove.ui.AccentPanel
import dev.xacnio.keycove.ui.AppIconPanel
import dev.xacnio.keycove.ui.BackgroundPanel
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.LookSyncPanel
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.SectionLabel
import dev.xacnio.keycove.ui.SyncPanel
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.exportBackup
import uniffi.keycove_mobile.lockedCount
import uniffi.keycove_mobile.mergeBackup
import uniffi.keycove_mobile.sectionState
import uniffi.keycove_mobile.trashedItems
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** The protected section (`off`, `locked`, `open`, with how many items it holds) and the trash. */
internal data class ToolsState(val section: String, val locked: Int, val trash: Int)

/** The last one read, shown at once the next time while it is read again (off the main thread). */
private var lastTools = ToolsState("off", 0, 0)

@Composable
internal fun rememberToolsState(refresh: Int): ToolsState {
    val all by Session.itemList.collectAsState()
    val state by produceState(lastTools, all, refresh) {
        value = Session.work {
            val (section, locked) = try {
                sectionState() to lockedCount().toInt()
            } catch (_: KeycoveException) {
                "off" to 0
            }
            val trash = try {
                trashedItems().size
            } catch (_: KeycoveException) {
                0
            }
            ToolsState(section, locked, trash)
        }
        lastTools = value
    }
    return state
}

@Composable
internal fun sectionText(tools: ToolsState): String = when (tools.section) {
    "locked" -> pluralStringResource(R.plurals.home_section_locked_text, tools.locked, tools.locked)
    "open" -> stringResource(R.string.home_section_open_text)
    else -> stringResource(R.string.home_section_off_text)
}

@Composable
internal fun lockLabel(minutes: Int): String = when (minutes) {
    0 -> stringResource(R.string.lock_never)
    60 -> stringResource(R.string.lock_hour)
    else -> stringResource(R.string.lock_minutes, minutes)
}

/* ---------- Autofill ---------- */

@Composable
internal fun AutofillPage(autofill: Boolean, accessibility: Boolean) {
    val context = LocalContext.current
    var bubble by remember { mutableStateOf(Features.bubble) }
    var onlyLogins by remember { mutableStateOf(Features.bubbleOnlyLogins) }
    PageIntro(stringResource(R.string.settings_autofill_intro))
    SettingsGroup(
        stringResource(R.string.autofill_service),
        note = stringResource(if (autofill) R.string.chrome_hint else R.string.settings_autofill_note),
    ) {
        SettingRow(
            stringResource(R.string.autofill_service),
            stringResource(if (autofill) R.string.autofill_on_text else R.string.autofill_off_text),
            Icons.Outlined.Keyboard,
            Hue.Autofill,
            onClick = { Features.openAutofillSettings(context) },
        ) { StatusTrailing(autofill) }
    }
    SettingsGroup(stringResource(R.string.floating_button), note = stringResource(R.string.settings_floating_note)) {
        SettingRow(
            stringResource(R.string.floating_button),
            stringResource(if (accessibility) R.string.floating_on_text else R.string.floating_off_text),
            Icons.Outlined.Accessibility,
            Hue.Autofill,
            onClick = { Features.openAccessibilitySettings(context) },
        ) { StatusTrailing(accessibility) }
        if (accessibility) {
            RowDivider()
            SwitchSettingRow(stringResource(R.string.show_floating_button), bubble, Icons.Outlined.Visibility, Hue.Autofill) {
                bubble = it
                Features.bubble = it
            }
            RowDivider()
            SwitchSettingRow(
                stringResource(R.string.only_sign_in_forms),
                onlyLogins,
                Icons.Outlined.Password,
                Hue.Autofill,
                stringResource(R.string.only_sign_in_forms_text),
            ) {
                onlyLogins = it
                Features.bubbleOnlyLogins = it
            }
        }
    }
}

@Composable
internal fun autofillSummary(autofill: Boolean, accessibility: Boolean): String {
    val on = stringResource(R.string.settings_state_on)
    val off = stringResource(R.string.settings_state_off)
    // The row's title already says "Autofill": the line starts with its state, capitalised.
    val state = stringResource(R.string.settings_sum_autofill, if (autofill) on else off).replaceFirstChar { it.titlecase() }
    return state + " · " + stringResource(R.string.settings_sum_floating, if (accessibility) on else off)
}

/* ---------- Security ---------- */

@Composable
internal fun SecurityPage(tools: ToolsState, onOpen: (String) -> Unit) {
    val context = LocalContext.current
    var lockMinutes by remember { mutableIntStateOf(Session.lockMinutes) }
    var lockWithScreen by remember { mutableStateOf(Session.lockWithScreen) }
    var choosing by remember { mutableStateOf(false) }
    var showingKey by remember { mutableStateOf(false) }
    var changingPassword by remember { mutableStateOf(false) }
    val biometric = remember { Biometric.available(context) }

    PageIntro(stringResource(R.string.settings_security_intro))
    SettingsGroup(stringResource(R.string.settings_locking)) {
        SettingRow(
            stringResource(R.string.settings_auto_lock),
            lockLabel(lockMinutes),
            Icons.Outlined.Timer,
            Hue.Security,
            onClick = { choosing = true },
        ) { Chevron() }
        RowDivider()
        SwitchSettingRow(
            stringResource(R.string.lock_with_screen),
            lockWithScreen,
            Icons.Outlined.ScreenLockPortrait,
            Hue.Security,
            stringResource(R.string.settings_lock_with_screen_text),
        ) {
            lockWithScreen = it
            Session.lockWithScreen = it
        }
    }
    SettingsGroup(stringResource(R.string.settings_unlocking), note = stringResource(R.string.settings_master_note)) {
        SettingRow(
            stringResource(R.string.settings_fingerprint),
            stringResource(if (biometric) R.string.settings_fingerprint_on_text else R.string.settings_fingerprint_off_text),
            Icons.Outlined.Fingerprint,
            Hue.Security,
            onClick = if (biometric) null else {
                { runCatching { context.startActivity(Intent(Settings.ACTION_SECURITY_SETTINGS)) } }
            },
        ) { if (biometric) StatusTrailing(true, chevron = false) else Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.show_secret_key),
            stringResource(R.string.show_secret_key_text),
            Icons.Outlined.Key,
            Hue.Security,
            onClick = { showingKey = true },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.change_master_password),
            stringResource(R.string.change_master_password_text),
            Icons.Outlined.Password,
            Hue.Security,
            onClick = { changingPassword = true },
        ) { Chevron() }
    }
    if (showingKey) dev.xacnio.keycove.ui.SecretKeyDialog { showingKey = false }
    if (changingPassword) dev.xacnio.keycove.ui.ChangePasswordDialog { changingPassword = false }
    SettingsGroup(stringResource(R.string.home_protected_section)) {
        SettingRow(
            stringResource(R.string.home_protected_section),
            sectionText(tools),
            if (tools.section == "open") Icons.Outlined.LockOpen else Icons.Outlined.Lock,
            Hue.Language,
            onClick = { onOpen("section") },
        ) { Chevron() }
    }

    if (choosing) {
        AlertDialog(
            onDismissRequest = { choosing = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.settings_auto_lock)) },
            text = {
                Column {
                    listOf(1, 5, 15, 60, 0).forEach { minutes ->
                        Row(
                            Modifier.fillMaxWidth().clip(FieldShape).clickable {
                                lockMinutes = minutes
                                Session.lockMinutes = minutes
                                choosing = false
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
}

@Composable
internal fun securitySummary(): String {
    val context = LocalContext.current
    val minutes = Session.lockMinutes
    val lock = when (minutes) {
        0 -> stringResource(R.string.settings_sum_lock_never)
        60 -> stringResource(R.string.settings_sum_lock_hour)
        else -> stringResource(R.string.settings_sum_lock_minutes, minutes)
    }
    val biometric = remember { Biometric.available(context) }
    return if (biometric) lock + " · " + stringResource(R.string.settings_sum_fingerprint) else lock
}

/* ---------- Sync & backup ---------- */

@Composable
internal fun SyncPage(toast: (String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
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

    PageIntro(stringResource(R.string.settings_sync_intro))
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.cloud_choose_title))
        SyncPanel(toast)
        Note(stringResource(R.string.settings_sync_note))
    }
    SettingsGroup(stringResource(R.string.settings_backup_files), note = stringResource(R.string.settings_backup_note)) {
        SettingRow(
            stringResource(R.string.save_backup),
            stringResource(R.string.save_backup_text),
            Icons.Outlined.Download,
            Hue.Sync,
            onClick = {
                val day = SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).format(Date())
                save.launch("Keycove-backup-$day.kcbackup")
            },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.merge_backup),
            stringResource(R.string.merge_backup_text),
            Icons.Outlined.Upload,
            Hue.Sync,
            onClick = { merge.launch(arrayOf("*/*")) },
        ) { Chevron() }
    }
    var watch by remember { mutableStateOf(WatchSync.enabled) }
    SettingsGroup(stringResource(R.string.settings_watch), note = stringResource(R.string.settings_watch_note)) {
        SwitchSettingRow(stringResource(R.string.settings_watch_codes), watch, Icons.Outlined.Watch, Hue.Sync) {
            watch = it
            WatchSync.enabled = it
        }
    }
}

/* ---------- Appearance ---------- */

@Composable
internal fun AppearancePage(toast: (String) -> Unit) {
    PageIntro(stringResource(R.string.settings_appearance_intro))
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.accent_colour))
        AccentPanel()
    }
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.app_icon))
        AppIconPanel()
    }
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.background))
        BackgroundPanel(toast)
    }
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.settings_other_devices))
        LookSyncPanel()
    }
    var hideTechnical by remember { mutableStateOf(dev.xacnio.keycove.Look.hideTechnical) }
    SettingsGroup(null) {
        SwitchSettingRow(
            stringResource(R.string.hide_technical),
            hideTechnical,
            Icons.Outlined.Dns,
            Hue.Security,
            stringResource(R.string.hide_technical_text),
        ) {
            hideTechnical = it
            dev.xacnio.keycove.Look.setHideTechnical(it)
        }
    }
}

/* ---------- Tools ---------- */

private val TrashHue = Color(0xFFF97316)

@Composable
internal fun ToolsPage(tools: ToolsState, onOpen: (String) -> Unit) {
    PageIntro(stringResource(R.string.settings_tools_intro))
    // The generator is on the floating bar.
    SettingsGroup(null) {
        SettingRow(
            stringResource(R.string.home_audit),
            stringResource(R.string.home_audit_text),
            Icons.Outlined.GppGood,
            Hue.Security,
            onClick = { onOpen("audit") },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.home_emails),
            stringResource(R.string.home_emails_text),
            Icons.Outlined.Email,
            Hue.Autofill,
            onClick = { onOpen("emails") },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.home_protected_section),
            sectionText(tools),
            if (tools.section == "open") Icons.Outlined.LockOpen else Icons.Outlined.Lock,
            Hue.Language,
            onClick = { onOpen("section") },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.home_trash),
            if (tools.trash == 0) stringResource(R.string.home_trash_empty_short) else pluralStringResource(R.plurals.home_trash_text, tools.trash, tools.trash),
            Icons.Outlined.DeleteOutline,
            TrashHue,
            onClick = { onOpen("trash") },
        ) { Chevron() }
    }
}

@Composable
internal fun toolsSummary(tools: ToolsState): String {
    val section = when (tools.section) {
        "locked" -> stringResource(R.string.settings_sum_section_locked)
        "open" -> stringResource(R.string.settings_sum_section_open)
        else -> null
    }
    val trash = if (tools.trash == 0) {
        stringResource(R.string.settings_sum_trash_empty)
    } else {
        pluralStringResource(R.plurals.settings_sum_trash, tools.trash, tools.trash)
    }
    return listOfNotNull(stringResource(R.string.settings_sum_tools), section, trash).joinToString(" · ")
}
