package dev.xacnio.keycove.ui

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material.icons.outlined.SyncProblem
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.sync.CloudSync

/**
 * Sync at a glance, next to the lock (the desktop's status pill): a cloud that is ticked, turning,
 * or warning. Its menu says where and when the vault last synced and syncs now; without a sync
 * provider it opens the sync settings.
 */
@Composable
fun SyncButton(onSettings: () -> Unit) {
    val status by CloudSync.status.collectAsState()
    val progress by CloudSync.progress.collectAsState()
    val summary = syncSummary()
    var open by remember { mutableStateOf(false) }
    val trouble = status.error != null || status.needsSignIn || status.conflict.isNotEmpty()
    Box {
        IconButton(onClick = { if (status.connected) open = true else onSettings() }) {
            when {
                !status.connected -> Icon(Icons.Outlined.CloudOff, summary, tint = Palette.Mute)
                status.busy -> {
                    val turn by rememberInfiniteTransition(label = "sync").animateFloat(
                        0f,
                        360f,
                        infiniteRepeatable(tween(1000, easing = LinearEasing), RepeatMode.Restart),
                        label = "sync turn",
                    )
                    // Turns the other way round, as the arrows point.
                    Icon(Icons.Outlined.Sync, summary, tint = Palette.Dim, modifier = Modifier.rotate(-turn))
                }
                trouble -> Icon(Icons.Outlined.SyncProblem, summary, tint = Palette.Warn)
                else -> Icon(Icons.Outlined.CloudDone, summary, tint = Palette.Dim)
            }
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, containerColor = Palette.Raised, shape = RoundedCornerShape(14.dp)) {
            // Attachments moving: how far (the summary's), not an earlier round's error.
            val moving = progress != null
            Text(
                if (moving) summary else status.error ?: summary,
                color = if (trouble && !moving) Palette.Warn else Palette.Mute,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.drive_sync_now), color = Palette.Text) },
                leadingIcon = { Icon(Icons.Outlined.Sync, null, tint = Palette.Dim) },
                enabled = !status.busy && status.conflict.isEmpty(),
                onClick = {
                    open = false
                    CloudSync.now()
                },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.settings_sync_backup), color = Palette.Text) },
                leadingIcon = { Icon(Icons.Outlined.Settings, null, tint = Palette.Dim) },
                onClick = {
                    open = false
                    onSettings()
                },
            )
        }
    }
}
