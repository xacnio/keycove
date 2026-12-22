// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.SystemUpdate
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.BuildConfig
import dev.xacnio.keycove.R
import dev.xacnio.keycove.update.Updates
import dev.xacnio.keycove.update.plainNotes
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog

/** A newer GitHub release: offers it, then shows the download and install. Inert in Play builds. */
@Composable
fun UpdateDialog() {
    if (!BuildConfig.SELF_UPDATE) return
    val context = LocalContext.current
    LaunchedEffect(Unit) { Updates.checkOnStart(context) }
    LifecycleResumeEffect(Unit) {
        Updates.resumed(context)
        onPauseOrDispose { }
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        Updates.permissionAnswered(context)
    }
    val release by Updates.release.collectAsState()
    val step by Updates.step.collectAsState()
    val shown = release ?: return
    val notes = remember(shown.notes) { plainNotes(shown.notes) }

    AlertDialog(
        onDismissRequest = { if (step == Updates.Step.Offered) Updates.later() },
        containerColor = Palette.Surface,
        icon = { Icon(Icons.Outlined.SystemUpdate, null) },
        title = {
            Text(
                stringResource(
                    when (step) {
                        is Updates.Step.Failed -> R.string.update_failed_title
                        Updates.Step.Permission -> R.string.update_permission_title
                        else -> R.string.update_available_title
                    },
                ),
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                when (val now = step) {
                    Updates.Step.Offered -> {
                        Text(stringResource(R.string.update_available_text, shown.version, BuildConfig.VERSION_NAME))
                        if (notes.isNotEmpty()) {
                            Text(stringResource(R.string.update_whats_new), color = Palette.Text, style = MaterialTheme.typography.titleSmall)
                            Text(
                                notes,
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.heightIn(max = 240.dp).verticalScroll(rememberScrollState()),
                            )
                        }
                        QuietButton(stringResource(R.string.update_skip), { Updates.skip(context) }, color = Palette.Dim)
                    }
                    Updates.Step.Permission -> Text(stringResource(R.string.update_permission_text))
                    is Updates.Step.Downloading -> {
                        Text(stringResource(R.string.update_downloading, shown.version))
                        LinearProgressIndicator(
                            progress = { now.percent / 100f },
                            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                            color = Palette.Accent,
                            trackColor = Palette.Line,
                        )
                        Text(stringResource(R.string.update_percent, now.percent), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                    }
                    Updates.Step.Installing -> {
                        Text(stringResource(R.string.update_installing))
                        LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 4.dp), color = Palette.Accent, trackColor = Palette.Line)
                    }
                    is Updates.Step.Failed -> {
                        Text(stringResource(now.message))
                        if (shown.page.startsWith("https://")) {
                            QuietButton(stringResource(R.string.update_release_page), {
                                runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(shown.page))) }
                            })
                        }
                    }
                }
            }
        },
        dismissButton = {
            when (step) {
                Updates.Step.Offered, Updates.Step.Permission -> QuietButton(stringResource(R.string.update_later), { Updates.later() }, color = Palette.Dim)
                is Updates.Step.Failed -> QuietButton(stringResource(R.string.close), { Updates.cancel(); Updates.later() }, color = Palette.Dim)
                else -> {}
            }
        },
        confirmButton = {
            when (step) {
                Updates.Step.Offered -> QuietButton(stringResource(R.string.update_install), { Updates.update(context) })
                Updates.Step.Permission -> QuietButton(stringResource(R.string.update_open_settings), {
                    Updates.awaitPermission(context)
                    val intent = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
                    runCatching { permission.launch(intent) }.onFailure { Updates.permissionAnswered(context) }
                })
                is Updates.Step.Downloading -> QuietButton(stringResource(R.string.cancel), { Updates.cancel() }, color = Palette.Dim)
                Updates.Step.Installing -> QuietButton(stringResource(R.string.close), { Updates.later() }, color = Palette.Dim)
                is Updates.Step.Failed -> QuietButton(stringResource(R.string.update_retry), { Updates.update(context) })
            }
        },
    )
}
