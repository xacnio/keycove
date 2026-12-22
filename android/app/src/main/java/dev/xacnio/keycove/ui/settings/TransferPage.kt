// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.settings

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.TableChart
import androidx.compose.material.icons.outlined.Upload
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.Problems
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.ImportPreview
import uniffi.keycove_mobile.ImportStep
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.checkMasterPassword
import uniffi.keycove_mobile.exportBackup
import uniffi.keycove_mobile.exportCsv
import uniffi.keycove_mobile.importCancel
import uniffi.keycove_mobile.importCommit
import uniffi.keycove_mobile.importOpen
import uniffi.keycove_mobile.mergeBackup
import java.io.File
import java.util.Arrays
import uniffi.keycove_mobile.csvFileName
import uniffi.keycove_mobile.shredFile

private val ImportHue = Color(0xFF14B8A6)
private val ExportHue = Color(0xFFF59E0B)
private val BackupHue = Color(0xFF22C55E)

private sealed interface ImportUi {
    data object Reading : ImportUi
    data class Password(val prompt: String, val label: String, val wrong: Boolean, val busy: Boolean = false) : ImportUi
    data class Preview(val preview: ImportPreview, val busy: Boolean = false) : ImportUi
}

/** The picked export is copied into the cache for the library, then shredded once read. */
@Composable
internal fun ImportPage(toast: (String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var ui by remember { mutableStateOf<ImportUi?>(null) }
    var source by remember { mutableStateOf<Uri?>(null) }
    var copy by remember { mutableStateOf<File?>(null) }
    var offerDelete by remember { mutableStateOf(false) }

    fun cleanUp() {
        copy?.let { shred(it) }
        copy = null
    }

    fun finish() {
        importCancel()
        cleanUp()
        ui = null
    }

    // Left half way, or the vault locked: neither the copy nor what was read of it stays.
    DisposableEffect(Unit) {
        onDispose {
            importCancel()
            clearImports(context)
        }
    }

    fun open(password: ByteArray?) {
        val file = copy ?: return
        scope.launch {
            val step = try {
                Session.work { importOpen(file.path, password) }
            } catch (failed: KeycoveException) {
                finish()
                toast(failed.message.orEmpty())
                return@launch
            } finally {
                password?.let { Arrays.fill(it, 0) }
            }
            when (step) {
                is ImportStep.NeedsPassword -> ui = ImportUi.Password(step.prompt, step.label, step.wrong)
                is ImportStep.Ready -> {
                    // Read into memory: the plaintext copy can go.
                    cleanUp()
                    ui = ImportUi.Preview(step.preview)
                }
            }
        }
    }

    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        source = uri
        ui = ImportUi.Reading
        scope.launch {
            try {
                copy = Session.work { copyToCache(context, uri) }
                open(null)
            } catch (failed: Exception) {
                finish()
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

    SettingsGroup(stringResource(R.string.import_title), note = stringResource(R.string.import_note)) {
        SettingRow(
            stringResource(R.string.import_from_file),
            stringResource(R.string.import_from_file_text),
            Icons.Outlined.FileDownload,
            ImportHue,
            onClick = { pick.launch(arrayOf("*/*")) },
        ) { if (ui == ImportUi.Reading) Spinner() else Chevron() }
    }
    SettingsGroup(stringResource(R.string.settings_backup_files), note = stringResource(R.string.settings_backup_note)) {
        SettingRow(
            stringResource(R.string.merge_backup),
            stringResource(R.string.merge_backup_text),
            Icons.Outlined.Upload,
            BackupHue,
            onClick = { merge.launch(arrayOf("*/*")) },
        ) { Chevron() }
    }

    when (val shown = ui) {
        is ImportUi.Password -> FilePasswordDialog(
            prompt = shown.prompt,
            label = shown.label,
            wrong = shown.wrong,
            busy = shown.busy,
            onOpen = { password ->
                ui = shown.copy(busy = true, wrong = false)
                open(password)
            },
            onDismiss = ::finish,
        )
        is ImportUi.Preview -> PreviewDialog(
            preview = shown.preview,
            busy = shown.busy,
            onImport = { skip ->
                ui = shown.copy(busy = true)
                scope.launch {
                    try {
                        val result = Session.work { importCommit(skip) }
                        Session.reload()
                        val added = result.added.toInt()
                        var text = context.resources.getQuantityString(R.plurals.import_done, added, added)
                        val failed = result.failedFiles.toInt()
                        if (failed > 0) text += " · " + context.resources.getQuantityString(R.plurals.import_files_failed, failed, failed)
                        toast(text)
                        ui = null
                        offerDelete = shown.preview.plaintext && source != null
                    } catch (failed: KeycoveException) {
                        toast(failed.message.orEmpty())
                        finish()
                    }
                }
            },
            onDismiss = ::finish,
        )
        else -> {}
    }

    if (offerDelete) {
        AlertDialog(
            onDismissRequest = { offerDelete = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.import_delete_title)) },
            text = { Text(stringResource(R.string.import_delete_text), color = Palette.Dim) },
            confirmButton = {
                QuietButton(stringResource(R.string.import_delete), {
                    offerDelete = false
                    val uri = source ?: return@QuietButton
                    val deleted = runCatching { DocumentsContract.deleteDocument(context.contentResolver, uri) }.getOrDefault(false)
                    toast(context.getString(if (deleted) R.string.import_deleted else R.string.import_delete_failed))
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.import_keep), { offerDelete = false }, color = Palette.Dim) },
        )
    }
}

@Composable
internal fun ExportPage(toast: (String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    // The CSV waits here while the user picks a location; wiped either way.
    var exporting by remember { mutableStateOf(false) }
    var csv by remember { mutableStateOf<ByteArray?>(null) }
    var csvCount by remember { mutableStateOf(0) }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/csv")) { uri: Uri? ->
        val bytes = csv
        csv = null
        if (bytes == null) return@rememberLauncherForActivityResult
        if (uri == null) {
            Arrays.fill(bytes, 0)
            return@rememberLauncherForActivityResult
        }
        scope.launch {
            try {
                Session.work { context.contentResolver.openOutputStream(uri, "wt")?.use { it.write(bytes) } }
                toast(context.resources.getQuantityString(R.plurals.export_csv_done, csvCount, csvCount))
            } catch (failed: Exception) {
                Problems.note("backup", "export", failed)
                toast(failed.message.orEmpty())
            } finally {
                Arrays.fill(bytes, 0)
            }
        }
    }

    // Encrypted backup: asks the master password, made once the location is picked.
    var backingUp by remember { mutableStateOf(false) }
    val saveBackup = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            try {
                val bytes = Session.work { exportBackup() }
                Session.work { context.contentResolver.openOutputStream(uri, "wt")?.use { it.write(bytes) } }
                toast(context.getString(R.string.backup_saved))
            } catch (failed: Exception) {
                Problems.note("backup", "save", failed)
                toast(failed.message.orEmpty())
            }
        }
    }

    SettingsGroup(stringResource(R.string.export_title), note = stringResource(R.string.export_note)) {
        SettingRow(
            stringResource(R.string.save_backup),
            stringResource(R.string.save_backup_text),
            Icons.Outlined.Lock,
            BackupHue,
            onClick = { backingUp = true },
        ) { Chevron() }
        RowDivider()
        SettingRow(
            stringResource(R.string.export_csv),
            stringResource(R.string.export_csv_text),
            Icons.Outlined.TableChart,
            ExportHue,
            onClick = { exporting = true },
        ) { Chevron() }
    }

    if (backingUp) {
        BackupPasswordDialog(
            onDismiss = { backingUp = false },
            onDone = {
                backingUp = false
                saveBackup.launch(backupFileName())
            },
        )
    }

    if (exporting) {
        MasterPasswordDialog(
            title = stringResource(R.string.export_password_title),
            text = stringResource(R.string.export_password_text),
            action = stringResource(R.string.export_next),
            onDismiss = { exporting = false },
            check = { password ->
                val export = exportCsv(password, Keys.secretKey() ?: "")
                csv = export.bytes
                csvCount = export.count.toInt()
            },
            onDone = {
                exporting = false
                val now = System.currentTimeMillis()
                save.launch(csvFileName(now, offsetMinutes(now)))
            },
        )
    }
}

@Composable
private fun FilePasswordDialog(prompt: String, label: String, wrong: Boolean, busy: Boolean, onOpen: (ByteArray) -> Unit, onDismiss: () -> Unit) {
    var password by remember { mutableStateOf("") }
    val wrongText = stringResource(R.string.import_wrong_password)
    val submit = {
        if (password.isNotEmpty() && !busy) {
            onOpen(password.toByteArray())
            password = ""
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.import_password_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(prompt, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                KcField(
                    password, { password = it }, label,
                    secret = true, imeAction = ImeAction.Go, onDone = submit,
                    error = if (wrong) wrongText else null,
                )
            }
        },
        confirmButton = { PrimaryButton(stringResource(R.string.import_open), submit, enabled = password.isNotEmpty(), busy = busy) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onDismiss, color = Palette.Dim) },
    )
}

@Composable
private fun PreviewDialog(preview: ImportPreview, busy: Boolean, onImport: (Boolean) -> Unit, onDismiss: () -> Unit) {
    var skip by remember { mutableStateOf(true) }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.import_preview_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(stringResource(R.string.import_preview_from, preview.format), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    CountRow(stringResource(R.string.import_total), preview.total, strong = true)
                    CountRow(stringResource(R.string.import_logins), preview.logins)
                    CountRow(stringResource(R.string.import_with_totp), preview.withTotp)
                    CountRow(stringResource(R.string.import_notes), preview.notes)
                    CountRow(stringResource(R.string.import_cards), preview.cards)
                    CountRow(stringResource(R.string.import_identities), preview.identities)
                    CountRow(stringResource(R.string.import_authenticators), preview.authenticators)
                    CountRow(stringResource(R.string.import_passkeys), preview.passkeys)
                    CountRow(stringResource(R.string.import_documents), preview.documents)
                    CountRow(stringResource(R.string.import_attachments), preview.attachments)
                    CountRow(stringResource(R.string.import_duplicates), preview.duplicates)
                    CountRow(stringResource(R.string.import_skipped), preview.skipped, warn = true)
                    CountRow(stringResource(R.string.import_lost_files), preview.lostFiles, warn = true)
                }
                if (preview.duplicates > 0u) {
                    Row(Modifier.fillMaxWidth().padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.import_skip_duplicates), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                        Switch(
                            checked = skip,
                            onCheckedChange = { skip = it },
                            colors = SwitchDefaults.colors(checkedTrackColor = Palette.Accent, checkedThumbColor = Color.White),
                        )
                    }
                }
            }
        },
        confirmButton = { PrimaryButton(stringResource(R.string.import_button), { onImport(skip) }, busy = busy) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onDismiss, color = Palette.Dim) },
    )
}

/** Hidden when zero; the total always shows. */
@Composable
private fun CountRow(label: String, count: UInt, strong: Boolean = false, warn: Boolean = false) {
    if (count == 0u && !strong) return
    Row(Modifier.fillMaxWidth()) {
        Text(
            label,
            Modifier.weight(1f),
            color = if (strong) Palette.Text else Palette.Dim,
            style = if (strong) MaterialTheme.typography.titleSmall else MaterialTheme.typography.bodyMedium,
        )
        Text(
            count.toString(),
            color = if (warn) Palette.Danger else Palette.Text,
            style = if (strong) MaterialTheme.typography.titleSmall else MaterialTheme.typography.bodyMedium,
        )
    }
}

/** Runs [check] off the main thread; it throws [KeycoveException] on a wrong password. */
@Composable
internal fun MasterPasswordDialog(
    title: String,
    text: String,
    action: String,
    onDismiss: () -> Unit,
    check: (ByteArray) -> Unit,
    onDone: () -> Unit,
    above: (@Composable () -> Unit)? = null,
) {
    val scope = rememberCoroutineScope()
    var password by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val wrong = stringResource(R.string.wrong_master_password)
    val submit = submit@{
        if (password.isEmpty() || busy) return@submit
        busy = true
        val bytes = password.toByteArray()
        scope.launch {
            try {
                Session.work { check(bytes) }
                password = ""
                onDone()
            } catch (failed: KeycoveException) {
                error = if (failed is KeycoveException.WrongCredentials) wrong else failed.message
            } finally {
                Arrays.fill(bytes, 0)
                busy = false
            }
        }
    }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        containerColor = Palette.Surface,
        title = { Text(title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(text, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                above?.invoke()
                KcField(
                    password, { password = it; error = null }, stringResource(R.string.master_password),
                    secret = true, imeAction = ImeAction.Go, onDone = submit, error = error,
                )
            }
        },
        confirmButton = { PrimaryButton(action, submit, enabled = password.isNotEmpty(), busy = busy) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onDismiss, color = Palette.Dim) },
    )
}

/** Before a fingerprint or face may open the vault or its section. */
@Composable
internal fun BiometricPasswordDialog(onDismiss: () -> Unit, onDone: () -> Unit) {
    MasterPasswordDialog(
        title = stringResource(R.string.settings_fingerprint),
        text = stringResource(R.string.biometric_on_text),
        action = stringResource(R.string.export_next),
        onDismiss = onDismiss,
        check = { password ->
            if (!checkMasterPassword(password, Keys.secretKey() ?: "")) throw KeycoveException.WrongCredentials("")
        },
        onDone = onDone,
    )
}

@Composable
internal fun BackupPasswordDialog(onDismiss: () -> Unit, onDone: () -> Unit) {
    MasterPasswordDialog(
        title = stringResource(R.string.save_backup),
        text = stringResource(R.string.backup_password_text),
        action = stringResource(R.string.export_next),
        onDismiss = onDismiss,
        check = { password ->
            if (!checkMasterPassword(password, Keys.secretKey() ?: "")) throw KeycoveException.WrongCredentials("")
        },
        onDone = onDone,
    )
}

/** Localized backup file name with today's local date. */
internal fun backupFileName(): String {
    val now = System.currentTimeMillis()
    return uniffi.keycove_mobile.backupFileName(now, offsetMinutes(now))
}

/** Minutes east of UTC. */
private fun offsetMinutes(now: Long): Int = java.util.TimeZone.getDefault().getOffset(now) / 60_000

/** Keeps the extension: a Kaspersky `.edb` is detected by it. */
private fun copyToCache(context: Context, uri: Uri): File {
    val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) cursor.getString(0) else null
    }
    val extension = name?.substringAfterLast('.', "")?.takeIf { it.isNotEmpty() && it.length <= 8 }?.let { ".$it" } ?: ""
    clearImports(context)
    val file = File(importDir(context).apply { mkdirs() }, "export$extension")
    try {
        context.contentResolver.openInputStream(uri)?.use { input -> file.outputStream().use { input.copyTo(it) } }
            ?: throw IllegalStateException(context.getString(R.string.import_cant_read))
    } catch (failed: Exception) {
        Problems.note("import", "copy", failed)
        shred(file)
        throw failed
    }
    return file
}

private fun importDir(context: Context) = File(context.cacheDir, "import")

/** Plaintext copies of picked exports, whatever left them. */
internal fun clearImports(context: Context) {
    importDir(context).listFiles()?.forEach { shred(it) }
}

/** Overwrites the plaintext copy, then deletes it. */
private fun shred(file: File) {
    runCatching { shredFile(file.path) }
    // Delete even if the library couldn't.
    if (file.exists()) file.delete()
}
