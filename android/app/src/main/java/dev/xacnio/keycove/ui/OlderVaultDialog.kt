// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Biometric
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session

/** The phone's fingerprints or faces aren't the ones the vault was sealed for ([Biometric.asking]). */
@Composable
fun BiometricQuestion() {
    val asking by Biometric.asking.collectAsState()
    if (!asking) return
    val context = LocalContext.current
    AlertDialog(
        onDismissRequest = {},
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.biometric_ask_title)) },
        text = { Text(stringResource(R.string.biometric_ask_text), color = Palette.Dim) },
        confirmButton = { QuietButton(stringResource(R.string.biometric_ask_yes), { Biometric.setEnabled(context, true) }) },
        dismissButton = { QuietButton(stringResource(R.string.biometric_ask_no), { Biometric.setEnabled(context, false) }, color = Palette.Dim) },
    )
}

/** The unlocked vault has fewer changes than last seen here (a restored backup or swapped file), or was changed outside Keycove. */
@Composable
fun OlderVaultDialog() {
    val notice by Session.olderVault.collectAsState()
    val older = notice ?: return
    // Both 0: changed outside Keycove rather than put back.
    val changed = older.was == 0uL && older.now == 0uL
    AlertDialog(
        onDismissRequest = {},
        containerColor = Palette.Surface,
        title = { Text(stringResource(if (changed) R.string.changed_vault_title else R.string.older_vault_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(if (changed) R.string.changed_vault_text else R.string.older_vault_text))
                if (!changed) {
                    Text(
                        stringResource(R.string.older_vault_counts, older.now.toString(), older.was.toString()),
                        color = Palette.Dim,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                Text(stringResource(R.string.older_vault_advice))
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.older_vault_dismiss), { Session.dismissOlderVault() }) },
    )
}
