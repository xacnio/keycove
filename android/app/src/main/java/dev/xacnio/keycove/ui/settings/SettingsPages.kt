package dev.xacnio.keycove.ui.settings

import dev.xacnio.keycove.autofill.NeverSave
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.outlined.Screenshot
import androidx.compose.material.icons.outlined.FilterListOff
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.Icon
import androidx.compose.runtime.LaunchedEffect
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.ScreenCapture
import dev.xacnio.keycove.ui.rememberToast
import uniffi.keycove_mobile.checkMasterPassword
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ExitToApp
import androidx.compose.material.icons.outlined.Accessibility
import androidx.compose.material.icons.outlined.AccountTree
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.Checklist
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.DeleteSweep
import androidx.compose.material.icons.outlined.Translate
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material.icons.outlined.GppGood
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.Password
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.ScreenLockPortrait
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Speed
import androidx.compose.material.icons.outlined.Watch
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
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
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.SectionLabel
import dev.xacnio.keycove.ui.SyncPanel
import dev.xacnio.keycove.ui.rememberAccessibilitySetup
import kotlinx.coroutines.delay
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.lockedCount
import uniffi.keycove_mobile.sectionState
import uniffi.keycove_mobile.UnlockCost
import uniffi.keycove_mobile.setUnlockCost
import uniffi.keycove_mobile.siteIconStatus
import uniffi.keycove_mobile.unlockCost
import uniffi.keycove_mobile.trashedItems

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
internal fun AutofillPage(autofill: Boolean, accessibility: Boolean, onExcluded: () -> Unit) {
    val context = LocalContext.current
    var bubble by remember { mutableStateOf(Features.bubble) }
    var onlyLogins by remember { mutableStateOf(Features.bubbleOnlyLogins) }
    val setUpAccessibility = rememberAccessibilitySetup()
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
            onClick = setUpAccessibility,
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
    ExcludedAppsGroup(onExcluded)
    NeverSaveGroup()
    SiteIconsGroup()
}

/** The way to Excluded apps: the apps Keycove stays out of, with how many there are. */
@Composable
private fun ExcludedAppsGroup(onOpen: () -> Unit) {
    androidx.compose.runtime.LaunchedEffect(Unit) { dev.xacnio.keycove.autofill.ExcludedApps.refresh() }
    val count = dev.xacnio.keycove.autofill.ExcludedApps.apps.size
    SettingsGroup(null) {
        SettingRow(
            stringResource(R.string.excluded_apps),
            stringResource(R.string.excluded_apps_intro),
            Icons.Outlined.Block,
            Hue.Autofill,
            onClick = onOpen,
        ) {
            if (count > 0) {
                Text(
                    pluralStringResource(R.plurals.excluded_apps_count, count, count),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1,
                    modifier = Modifier.padding(end = 2.dp),
                )
            }
            Chevron()
        }
    }
}

/** Whether site icons are fetched, with the download's progress under it. */
@Composable
private fun SiteIconsGroup() {
    var siteIcons by remember { mutableStateOf(Session.fetchSiteIcons) }
    // The download's progress, read again every second while the page is open.
    val iconStatus by produceState<String?>(null, siteIcons) {
        while (true) {
            value = if (siteIcons) siteIconStatus() else null
            delay(1_000)
        }
    }
    SettingsGroup(stringResource(R.string.site_icons), note = iconStatus) {
        SwitchSettingRow(
            stringResource(R.string.fetch_site_icons),
            siteIcons,
            Icons.Outlined.Public,
            Hue.Autofill,
            stringResource(R.string.fetch_site_icons_text),
        ) {
            siteIcons = it
            Session.fetchSiteIcons = it
        }
    }
}

/** The sites where autofill never offers to save a new login: the vault's list, synced with the items. */
@Composable
private fun NeverSaveGroup() {
    androidx.compose.runtime.LaunchedEffect(Unit) { NeverSave.refresh() }
    val sites = NeverSave.sites
    SettingsGroup(stringResource(R.string.never_save_title), note = stringResource(R.string.never_save_note)) {
        if (sites.isEmpty()) {
            Text(
                stringResource(R.string.never_save_empty),
                color = Palette.Dim,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
            )
        } else {
            sites.forEachIndexed { index, site ->
                if (index > 0) RowDivider()
                SettingRow(site, icon = Icons.Outlined.Public, tint = Hue.Autofill) {
                    QuietButton(stringResource(R.string.never_save_remove), { NeverSave.set(site, false) })
                }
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
internal fun SecurityPage() {
    val context = LocalContext.current
    var lockMinutes by remember { mutableIntStateOf(Session.lockMinutes) }
    var lockWithScreen by remember { mutableStateOf(Session.lockWithScreen) }
    var leaveSeconds by remember { mutableIntStateOf(Session.lockOnLeaveSeconds) }
    var choosing by remember { mutableStateOf(false) }
    var choosingLeave by remember { mutableStateOf(false) }
    var clipboardSeconds by remember { mutableIntStateOf(Session.clipboardSeconds) }
    var revealSeconds by remember { mutableIntStateOf(Session.revealSeconds) }
    var choosingClipboard by remember { mutableStateOf(false) }
    var historyEntries by remember { mutableIntStateOf(Session.clipboardHistoryEntries) }
    var choosingHistory by remember { mutableStateOf(false) }
    var choosingReveal by remember { mutableStateOf(false) }
    val biometric = remember { Biometric.available(context) }
    var biometricOn by remember { mutableStateOf(Biometric.enabled) }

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
        SettingRow(
            stringResource(R.string.lock_on_leave),
            leaveLabel(leaveSeconds),
            Icons.AutoMirrored.Outlined.ExitToApp,
            Hue.Security,
            onClick = { choosingLeave = true },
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
        RowDivider()
        SettingRow(
            stringResource(R.string.settings_clipboard),
            secondsLabel(clipboardSeconds),
            Icons.Outlined.ContentPaste,
            Hue.Security,
            onClick = { choosingClipboard = true },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.settings_clipboard_history),
            historyLabel(historyEntries),
            Icons.Outlined.History,
            Hue.Security,
            onClick = { choosingHistory = true },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.settings_reveal),
            secondsLabel(revealSeconds),
            Icons.Outlined.VisibilityOff,
            Hue.Security,
            onClick = { choosingReveal = true },
        ) { Chevron() }
    }
    SettingsGroup(stringResource(R.string.settings_unlocking), note = stringResource(R.string.settings_master_note)) {
        if (biometric) {
            // Off deletes the sealed key (Biometric.setEnabled); on seals it again while the vault is open.
            SwitchSettingRow(
                stringResource(R.string.settings_fingerprint),
                biometricOn,
                Icons.Outlined.Fingerprint,
                Hue.Security,
                stringResource(if (biometricOn) R.string.settings_fingerprint_on_text else R.string.settings_fingerprint_switched_off_text),
            ) {
                biometricOn = it
                Biometric.setEnabled(context, it)
            }
        } else {
            // Greyed out: the phone has none yet. A tap still leads to Android's settings to add one.
            SettingRow(
                stringResource(R.string.settings_fingerprint),
                stringResource(R.string.settings_fingerprint_off_text),
                Icons.Outlined.Fingerprint,
                Hue.Security,
                titleColor = Palette.Mute,
                onClick = { runCatching { context.startActivity(Intent(Settings.ACTION_SECURITY_SETTINGS)) } },
            ) {
                Switch(
                    checked = false,
                    onCheckedChange = null,
                    enabled = false,
                    colors = SwitchDefaults.colors(checkedTrackColor = Palette.Accent, checkedThumbColor = Color.White),
                )
            }
        }
    }
    CaptureGroup()
    if (choosingClipboard) {
        SecondsDialog(stringResource(R.string.settings_clipboard), stringResource(R.string.settings_clipboard_text), Session.defaults.clipboardChoices.map { it.toInt() }, clipboardSeconds, {
            clipboardSeconds = it
            Session.clipboardSeconds = it
        }) { choosingClipboard = false }
    }
    if (choosingHistory) {
        SecondsDialog(
            stringResource(R.string.settings_clipboard_history),
            stringResource(R.string.settings_clipboard_history_text),
            Session.CLIPBOARD_HISTORY_CHOICES,
            historyEntries,
            {
                historyEntries = it
                Session.clipboardHistoryEntries = it
            },
            label = { historyLabel(it) },
        ) { choosingHistory = false }
    }
    if (choosingReveal) {
        SecondsDialog(stringResource(R.string.settings_reveal), stringResource(R.string.settings_reveal_text), Session.defaults.revealChoices.map { it.toInt() }, revealSeconds, {
            revealSeconds = it
            Session.revealSeconds = it
        }) { choosingReveal = false }
    }

    if (choosingLeave) {
        AlertDialog(
            onDismissRequest = { choosingLeave = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.lock_on_leave)) },
            text = {
                Column {
                    Text(stringResource(R.string.lock_on_leave_text), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(bottom = 8.dp))
                    Session.defaults.lockOnLeaveChoices.forEach { seconds ->
                        Row(
                            Modifier.fillMaxWidth().clip(FieldShape).clickable {
                                leaveSeconds = seconds
                                Session.lockOnLeaveSeconds = seconds
                                choosingLeave = false
                            }.padding(vertical = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = seconds == leaveSeconds, onClick = null,
                                colors = RadioButtonDefaults.colors(selectedColor = Palette.Accent),
                                modifier = Modifier.padding(12.dp),
                            )
                            Text(leaveLabel(seconds))
                        }
                    }
                }
            },
            confirmButton = {},
        )
    }

    if (choosing) {
        AlertDialog(
            onDismissRequest = { choosing = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.settings_auto_lock)) },
            text = {
                Column {
                    Session.defaults.autoLockChoices.map { it.toInt() }.forEach { minutes ->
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

/* ---------- Screenshot protection ---------- */

/** The screenshot protection's state for its row: "On", "Off · 12 min left", "Off until lock", "Off". */
@Composable
internal fun captureLabel(status: ScreenCapture.Status): String {
    // Counts down while shown.
    var now by remember { mutableStateOf(System.currentTimeMillis()) }
    LaunchedEffect(status) {
        while (status is ScreenCapture.Status.Timed) {
            now = System.currentTimeMillis()
            delay(10_000)
        }
    }
    return when (status) {
        ScreenCapture.Status.On -> stringResource(R.string.capture_on)
        is ScreenCapture.Status.Timed -> {
            val minutes = ((status.untilMs - now + 59_999) / 60_000).coerceAtLeast(1).toInt()
            stringResource(R.string.capture_off_left, minutes)
        }
        ScreenCapture.Status.UntilLock -> stringResource(R.string.capture_off_until_lock)
        ScreenCapture.Status.Permanent -> stringResource(R.string.capture_off_always)
    }
}

private fun Context.fragmentActivity(): FragmentActivity? {
    var context: Context? = this
    while (context is ContextWrapper) {
        if (context is FragmentActivity) return context
        context = context.baseContext
    }
    return null
}

/**
 * Screenshot protection: on (the default), or off for 15 minutes, an hour, until the vault locks
 * or for good. Turning it off asks for the fingerprint or the master password first; on is one tap.
 * Below Android 13 it stays on (greyed out, with why).
 */
@Composable
private fun CaptureGroup() {
    val context = LocalContext.current
    val status by ScreenCapture.status.collectAsState()
    var choosing by remember { mutableStateOf(false) }
    // The Off choice waiting for the master password, and why the fingerprint couldn't do (if it tried).
    var askingPassword by remember { mutableStateOf<ScreenCapture.Choice?>(null) }
    var passwordNote by remember { mutableStateOf<String?>(null) }
    val toast = rememberToast(context)
    val title = stringResource(R.string.capture_protection)
    fun set(choice: ScreenCapture.Choice) {
        try {
            ScreenCapture.choose(choice)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }
    fun pick(choice: ScreenCapture.Choice) {
        choosing = false
        if (choice == ScreenCapture.Choice.On) return set(choice)
        val activity = context.fragmentActivity()
        val password = { note: String? ->
            passwordNote = note
            askingPassword = choice
        }
        if (activity == null) return password(null)
        Biometric.confirm(activity, title, onConfirmed = { set(choice) }, onPassword = password, onCancel = {})
    }
    val supported = ScreenCapture.supported
    SettingsGroup(null, note = stringResource(if (supported) R.string.capture_protection_text else R.string.capture_needs_android13)) {
        SettingRow(
            title,
            if (supported) captureLabel(status) else stringResource(R.string.capture_on),
            Icons.Outlined.Screenshot,
            Hue.Security,
            enabled = supported,
            onClick = { choosing = true },
        ) {
            if (status != ScreenCapture.Status.On) Icon(Icons.Outlined.WarningAmber, null, tint = Palette.Warn, modifier = Modifier.size(20.dp))
            Chevron()
        }
    }
    if (choosing) {
        val choices = listOf(
            ScreenCapture.Choice.On to R.string.capture_on,
            ScreenCapture.Choice.Minutes15 to R.string.capture_off_15m,
            ScreenCapture.Choice.Hour to R.string.capture_off_1h,
            ScreenCapture.Choice.UntilLock to R.string.capture_off_lock,
            ScreenCapture.Choice.Permanent to R.string.capture_off_always,
        )
        // A timed allowance doesn't say which of the two it was: neither is marked then (the row says how long is left).
        val current = when (status) {
            ScreenCapture.Status.On -> ScreenCapture.Choice.On
            ScreenCapture.Status.UntilLock -> ScreenCapture.Choice.UntilLock
            ScreenCapture.Status.Permanent -> ScreenCapture.Choice.Permanent
            is ScreenCapture.Status.Timed -> null
        }
        AlertDialog(
            onDismissRequest = { choosing = false },
            containerColor = Palette.Surface,
            title = { Text(title) },
            text = {
                Column {
                    Text(stringResource(R.string.capture_protection_text), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(bottom = 8.dp))
                    choices.forEach { (choice, label) ->
                        Row(
                            Modifier.fillMaxWidth().clip(FieldShape).clickable { pick(choice) }.padding(vertical = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = choice == current, onClick = null,
                                colors = RadioButtonDefaults.colors(selectedColor = Palette.Accent),
                                modifier = Modifier.padding(12.dp),
                            )
                            Text(stringResource(label))
                        }
                    }
                }
            },
            confirmButton = {},
        )
    }
    askingPassword?.let { choice ->
        MasterPasswordDialog(
            title = title,
            text = stringResource(R.string.capture_confirm_text),
            action = stringResource(R.string.export_next),
            onDismiss = { askingPassword = null },
            check = { password ->
                if (!checkMasterPassword(password, Keys.secretKey() ?: "")) throw KeycoveException.WrongCredentials("")
            },
            onDone = {
                askingPassword = null
                set(choice)
            },
            above = passwordNote?.let { note -> @Composable { Text(note, color = Palette.Warn, style = MaterialTheme.typography.bodySmall) } },
        )
    }
}

/** A thin warning on the settings home while screenshot protection is off; a tap opens Security. */
@Composable
internal fun CaptureWarning(onClick: () -> Unit) {
    val status by ScreenCapture.status.collectAsState()
    if (status == ScreenCapture.Status.On) return
    Row(
        Modifier
            .fillMaxWidth()
            .clip(FieldShape)
            .background(Palette.Warn.copy(alpha = 0.12f))
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(Icons.Outlined.WarningAmber, null, tint = Palette.Warn, modifier = Modifier.size(18.dp))
        Text(stringResource(R.string.capture_off_warning), color = Palette.Warn, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        Text(captureLabel(status), color = Palette.Warn.copy(alpha = 0.8f), style = MaterialTheme.typography.bodySmall)
    }
}

/* ---------- Master password ---------- */

/** Changing the master password, how costly guessing it is, and the Secret Key. */
@Composable
internal fun MasterPasswordPage() {
    var choosingCost by remember { mutableStateOf(false) }
    var showingKey by remember { mutableStateOf(false) }
    var changingPassword by remember { mutableStateOf(false) }
    SettingsGroup(null) {
        SettingRow(
            stringResource(R.string.change_master_password),
            stringResource(R.string.change_master_password_text),
            Icons.Outlined.Password,
            Hue.Security,
            onClick = { changingPassword = true },
        ) { Chevron() }
        RowDivider()
        val cost = rememberUnlockCost(choosingCost)
        SettingRow(
            stringResource(R.string.settings_unlock_cost),
            cost?.let { it.current?.let { level -> it.levels.getOrNull(level.toInt())?.name } ?: it.summary },
            Icons.Outlined.Speed,
            Hue.Security,
            onClick = { choosingCost = true },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.show_secret_key),
            stringResource(R.string.show_secret_key_text),
            Icons.Outlined.Key,
            Hue.Security,
            onClick = { showingKey = true },
        ) { Chevron() }
    }
    if (choosingCost) UnlockCostDialog { choosingCost = false }
    if (showingKey) dev.xacnio.keycove.ui.SecretKeyDialog { showingKey = false }
    if (changingPassword) dev.xacnio.keycove.ui.ChangePasswordDialog { changingPassword = false }
}

/* ---------- Protected and technical ---------- */

/** The protected section, and whether the technical kinds show in the lists. */
@Composable
internal fun ProtectedPage(tools: ToolsState, onOpen: (String) -> Unit) {
    SettingsGroup(stringResource(R.string.home_protected_section)) {
        SettingRow(
            stringResource(R.string.home_protected_section),
            sectionText(tools),
            if (tools.section == "open") Icons.Outlined.LockOpen else Icons.Outlined.Lock,
            Hue.Language,
            onClick = { onOpen("section") },
        ) { Chevron() }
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

@Composable
internal fun protectedSummary(tools: ToolsState): String? = when (tools.section) {
    "locked" -> stringResource(R.string.settings_sum_section_locked)
    "open" -> stringResource(R.string.settings_sum_section_open)
    else -> null
}

/** "Immediately", "After 30 seconds", "After 1 minute", "After 5 minutes", "Never". */
@Composable
private fun leaveLabel(seconds: Int): String = when {
    seconds == 0 -> stringResource(R.string.lock_leave_now)
    seconds < 0 -> stringResource(R.string.lock_leave_never)
    seconds == 60 -> stringResource(R.string.lock_leave_minute)
    seconds < 60 -> stringResource(R.string.lock_leave_seconds, seconds)
    else -> stringResource(R.string.lock_leave_minutes, seconds / 60)
}

/** How many blank entries clear the clipboard history, or Off. */
@Composable
private fun historyLabel(entries: Int): String =
    if (entries <= 0) stringResource(R.string.off) else stringResource(R.string.settings_clipboard_history_n, entries)

@Composable
private fun secondsLabel(seconds: Int): String =
    if (seconds == 60) stringResource(R.string.one_minute) else stringResource(R.string.seconds_n, seconds)

/** Picks one of a few times, as the auto-lock choice does. */
@Composable
private fun SecondsDialog(
    title: String,
    text: String,
    options: List<Int>,
    selected: Int,
    onPick: (Int) -> Unit,
    label: @Composable (Int) -> String = { secondsLabel(it) },
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(title) },
        text = {
            Column {
                Text(text, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(bottom = 8.dp))
                options.forEach { seconds ->
                    Row(
                        Modifier.fillMaxWidth().clip(FieldShape).clickable {
                            onPick(seconds)
                            onDismiss()
                        }.padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = seconds == selected, onClick = null,
                            colors = RadioButtonDefaults.colors(selectedColor = Palette.Accent),
                            modifier = Modifier.padding(12.dp),
                        )
                        Text(label(seconds))
                    }
                }
            }
        },
        confirmButton = {},
    )
}

/** The vault's cost of guessing, read again whenever [refresh] changes. */
@Composable
private fun rememberUnlockCost(refresh: Boolean): UnlockCost? {
    val cost by produceState<UnlockCost?>(null, refresh) {
        value = try {
            Session.work { unlockCost() }
        } catch (_: KeycoveException) {
            null
        }
    }
    return cost
}

/** Chooses how costly guessing the master password is; applying it asks for the password. */
@Composable
private fun UnlockCostDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val cost = rememberUnlockCost(true) ?: return
    var chosen by remember { mutableIntStateOf(cost.current?.toInt() ?: -1) }
    MasterPasswordDialog(
        title = stringResource(R.string.settings_unlock_cost),
        text = stringResource(R.string.unlock_cost_intro),
        action = stringResource(R.string.unlock_cost_apply),
        onDismiss = onDismiss,
        check = { password ->
            if (chosen >= 0) setUnlockCost(chosen.toUInt(), password, dev.xacnio.keycove.Keys.secretKey() ?: "")
        },
        onDone = {
            android.widget.Toast.makeText(context, context.getString(R.string.unlock_cost_done), android.widget.Toast.LENGTH_SHORT).show()
            onDismiss()
        },
        above = {
            Column {
                Text(cost.summary, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                if (cost.current == null) {
                    Text(stringResource(R.string.unlock_cost_custom), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                }
                cost.levels.forEachIndexed { index, level ->
                    Row(
                        Modifier.fillMaxWidth().clip(FieldShape).clickable { chosen = index }.padding(vertical = 4.dp),
                        verticalAlignment = Alignment.Top,
                    ) {
                        RadioButton(
                            selected = index == chosen, onClick = null,
                            colors = RadioButtonDefaults.colors(selectedColor = Palette.Accent),
                            modifier = Modifier.padding(start = 4.dp, end = 12.dp, top = 2.dp),
                        )
                        Column {
                            Text(level.name, style = MaterialTheme.typography.titleSmall)
                            Text(level.about, color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }
            }
        },
    )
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
    val biometric = remember { Biometric.available(context) && Biometric.enabled }
    return if (biometric) lock + " · " + stringResource(R.string.settings_sum_fingerprint) else lock
}

/* ---------- Sync & backup ---------- */

@Composable
internal fun SyncPage(toast: (String) -> Unit) {
    PageIntro(stringResource(R.string.settings_sync_intro))
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.cloud_choose_title))
        SyncPanel(toast)
        Note(stringResource(R.string.settings_sync_note))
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
        SectionLabel(stringResource(R.string.theme))
        dev.xacnio.keycove.ui.ThemePanel()
    }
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
        SectionLabel(stringResource(R.string.list_settings))
        dev.xacnio.keycove.ui.Panel {
            SwitchSettingRow(
                stringResource(R.string.list_group_sites),
                dev.xacnio.keycove.Look.groupSites,
                Icons.Outlined.AccountTree,
                Hue.Appearance,
                stringResource(R.string.list_group_sites_text),
            ) { dev.xacnio.keycove.Look.chooseGroupSites(it) }
            RowDivider()
            SwitchSettingRow(
                stringResource(R.string.settings_hide_empty_kinds),
                dev.xacnio.keycove.Look.hideEmptyKinds,
                Icons.Outlined.FilterListOff,
                Hue.Appearance,
                stringResource(R.string.settings_hide_empty_kinds_text),
            ) { dev.xacnio.keycove.Look.chooseHideEmptyKinds(it) }
        }
    }
    Column(Modifier.fillMaxWidth()) {
        SectionLabel(stringResource(R.string.settings_other_devices))
        LookSyncPanel()
    }
}

/* ---------- General ---------- */

private val TrashHue = Color(0xFFF97316)

/**
 * The language, renewal notifications, the vault-wide tools (the security check, emails, the
 * trash) and Manage data ([onManage]), which opens under this page.
 */
@Composable
internal fun GeneralPage(tools: ToolsState, onOpen: (String) -> Unit, onManage: () -> Unit) {
    val context = LocalContext.current
    SettingsGroup(null) {
        // Android 13+ keeps a language per app in its own settings (res/xml/locales_config.xml).
        val perApp = Build.VERSION.SDK_INT >= 33
        val language = languageName()
        SettingRow(
            stringResource(R.string.settings_language),
            if (perApp) language else stringResource(R.string.settings_language_system, language),
            Icons.Outlined.Translate,
            Hue.Language,
            onClick = {
                val intent = if (perApp) {
                    Intent(Settings.ACTION_APP_LOCALE_SETTINGS, Uri.parse("package:${context.packageName}"))
                } else {
                    Intent(Settings.ACTION_LOCALE_SETTINGS)
                }
                runCatching { context.startActivity(intent) }
            },
        ) { Chevron() }
        RowDivider()
        // The first-run screen again: autofill, the floating button, notifications, passkeys.
        SettingRow(
            stringResource(R.string.onboard_reopen),
            icon = Icons.Outlined.Checklist,
            tint = Hue.Autofill,
            onClick = { onOpen("onboard") },
        ) { Chevron() }
    }
    RenewalNotificationsGroup()
    // The generator is on the floating bar.
    SettingsGroup(stringResource(R.string.home_tools), note = stringResource(R.string.settings_tools_intro)) {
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
            stringResource(R.string.home_trash),
            if (tools.trash == 0) stringResource(R.string.home_trash_empty_short) else pluralStringResource(R.plurals.home_trash_text, tools.trash, tools.trash),
            Icons.Outlined.DeleteOutline,
            TrashHue,
            onClick = { onOpen("trash") },
        ) { Chevron() }
    }
    SettingsGroup(null) {
        SettingRow(
            stringResource(R.string.manage_title),
            icon = Icons.Outlined.DeleteSweep,
            tint = Palette.Danger,
            onClick = onManage,
        ) { Chevron() }
    }
}

/** The language the app shows, for the General row on the home. */
@Composable
internal fun languageName(): String {
    val locale = LocalConfiguration.current.locales[0]
    return locale.getDisplayLanguage(locale).replaceFirstChar { it.titlecase(locale) }
}
