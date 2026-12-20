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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session

/**
 * The vault just unlocked has fewer changes than the last time it was open on this phone: a
 * backup put back, a copy that went back in time, or a file swapped for an old one (the
 * desktop's "This vault is older than before").
 */
@Composable
fun OlderVaultDialog() {
    val notice by Session.olderVault.collectAsState()
    val older = notice ?: return
    AlertDialog(
        onDismissRequest = {},
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.older_vault_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.older_vault_text))
                Text(
                    stringResource(R.string.older_vault_counts, older.now.toString(), older.was.toString()),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodySmall,
                )
                Text(stringResource(R.string.older_vault_advice))
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.older_vault_dismiss), { Session.dismissOlderVault() }) },
    )
}
