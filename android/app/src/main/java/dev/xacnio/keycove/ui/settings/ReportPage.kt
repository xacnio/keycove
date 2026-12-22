// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.settings

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DeleteSweep
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Problems
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.clearProblemLog
import uniffi.keycove_mobile.problemCount

/** Settings > About > Report a problem: the report as it would be sent, and the email. */
@Composable
internal fun ColumnScope.ReportPage(toast: (String) -> Unit) {
    val context = LocalContext.current
    var cleared by remember { mutableIntStateOf(0) }
    val report = remember(cleared) { Problems.report(context) }
    val problems = remember(cleared) { problemCount() > 0u }
    val label = stringResource(R.string.report_title)
    val copied = stringResource(R.string.report_copied)
    val noMail = stringResource(R.string.report_no_mail)
    val clearedText = stringResource(R.string.report_cleared)

    PageIntro(stringResource(R.string.report_intro))
    SettingsGroup(null) {
        SettingRow(stringResource(R.string.report_send), AppInfo.EMAIL, Icons.Outlined.Email, onClick = {
            if (!Problems.send(context)) toast(noMail)
        }) { Chevron() }
        RowDivider()
        SettingRow(stringResource(R.string.report_copy), icon = Icons.Outlined.ContentCopy, onClick = {
            Clipboard.copy(context, label, report, secret = false)
            toast(copied)
        })
        if (problems) {
            RowDivider()
            SettingRow(stringResource(R.string.report_clear), icon = Icons.Outlined.DeleteSweep, onClick = {
                clearProblemLog()
                cleared++
                toast(clearedText)
            })
        }
    }
    SettingsGroup(stringResource(R.string.report_contents)) {
        SelectionContainer {
            Text(
                report,
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontFamily.Monospace,
                color = Palette.Dim,
                modifier = Modifier.padding(16.dp),
            )
        }
    }
}
