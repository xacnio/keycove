// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui.settings

import android.Manifest
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Renewals
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import dev.xacnio.keycove.ui.Palette
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.util.Locale

internal fun hourLabel(context: Context, hour: Int): String {
    val pattern = if (android.text.format.DateFormat.is24HourFormat(context)) "HH:mm" else "h:mm a"
    return LocalTime.of(hour, 0).format(DateTimeFormatter.ofPattern(pattern, Locale.getDefault()))
}

internal fun openNotificationSettings(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
        )
    }
}

/** Android 13 notification permission request. The system prompt doesn't count as leaving the app. */
@Composable
fun rememberNotificationAsk(onAnswer: (Boolean) -> Unit = {}): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        Session.awaitingResult = false
        onAnswer(it)
    }
    return {
        Renewals.noteAsked()
        Session.awaitingResult = true
        launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
}

@Composable
internal fun RenewalNotificationsGroup() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(Renewals.enabled) }
    var hour by remember { mutableIntStateOf(Renewals.hour) }
    var choosing by remember { mutableStateOf(false) }
    var allowed by remember { mutableStateOf(Renewals.allowed(context)) }
    // Re-read on resume (back from Android's settings).
    LifecycleResumeEffect(Unit) {
        allowed = Renewals.allowed(context)
        onPauseOrDispose { }
    }
    val ask = rememberNotificationAsk { allowed = Renewals.allowed(context) }

    SettingsGroup(stringResource(R.string.notifications_group), note = stringResource(R.string.renewal_notifications_text)) {
        SwitchSettingRow(
            stringResource(R.string.renewal_notifications),
            on,
            Icons.Outlined.NotificationsActive,
            Hue.Security,
        ) {
            on = it
            Renewals.enabled = it
            if (it && Renewals.needsAsking(context)) ask()
        }
        if (on && !allowed) {
            RowDivider()
            SettingRow(
                stringResource(R.string.renewal_notify_blocked),
                icon = Icons.Outlined.NotificationsOff,
                tint = Palette.Danger,
                titleColor = Palette.Warn,
                onClick = { openNotificationSettings(context) },
            ) { Chevron() }
        }
        RowDivider()
        SettingRow(
            stringResource(R.string.renewal_notify_time),
            hourLabel(context, hour),
            Icons.Outlined.Schedule,
            Hue.Security,
            enabled = on,
            onClick = { choosing = true },
        ) { Chevron() }
    }

    if (choosing) {
        AlertDialog(
            onDismissRequest = { choosing = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.renewal_notify_time)) },
            text = {
                Column {
                    Renewals.hourChoices.forEach { choice ->
                        Row(
                            Modifier.fillMaxWidth().clip(FieldShape).clickable {
                                hour = choice
                                Renewals.hour = choice
                                choosing = false
                            }.padding(vertical = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = choice == hour, onClick = null,
                                colors = RadioButtonDefaults.colors(selectedColor = Palette.Accent),
                                modifier = Modifier.padding(12.dp),
                            )
                            Text(hourLabel(context, choice), style = MaterialTheme.typography.bodyLarge)
                        }
                    }
                }
            },
            confirmButton = {},
        )
    }
}
