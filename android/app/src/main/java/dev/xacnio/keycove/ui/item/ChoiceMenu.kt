package dev.xacnio.keycove.ui.item

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.DesktopWindows
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Storage
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.UnfoldMore
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.EditorField

private enum class ChoiceGroup(val label: Int, val icon: ImageVector) {
    Cli(R.string.choice_group_cli, Icons.Outlined.Terminal),
    Files(R.string.choice_group_files, Icons.Outlined.Folder),
    Desktop(R.string.choice_group_desktop, Icons.Outlined.DesktopWindows),
    Database(R.string.choice_group_database, Icons.Outlined.Storage),
    Other(R.string.choice_group_other, Icons.Outlined.Dns),
}

private fun groupOf(key: String, option: String): ChoiceGroup =
    if (key != "protocol") {
        ChoiceGroup.Other
    } else {
        when (option) {
            "ssh", "telnet" -> ChoiceGroup.Cli
            "sftp", "ftp", "ftps", "smb" -> ChoiceGroup.Files
            "rdp", "vnc" -> ChoiceGroup.Desktop
            "mysql", "postgresql", "mongodb", "redis", "mssql" -> ChoiceGroup.Database
            else -> ChoiceGroup.Other
        }
    }

/**
 * A choice with many options as one field that opens a menu, its options in groups with an icon
 * each (a server's protocol: command line, file transfer, remote desktop, databases), as the
 * desktop's editor shows it. (iOS's `ChoiceMenu`.)
 */
@Composable
internal fun ChoiceMenu(field: EditorField, selected: String, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(12.dp)
    val current = field.options.firstOrNull { it.key == selected }
    Box {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 52.dp)
                .clip(shape)
                .background(Palette.Raised)
                .border(BorderStroke(1.dp, Palette.Line), shape)
                .clickable { open = true }
                .padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(groupOf(field.key, selected).icon, null, tint = Palette.AccentText, modifier = Modifier.size(20.dp))
            Text(current?.label ?: "—", color = Palette.Text, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            Icon(Icons.Outlined.UnfoldMore, null, tint = Palette.Mute, modifier = Modifier.size(18.dp))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            var first = true
            ChoiceGroup.entries.forEach { group ->
                val members = field.options.filter { groupOf(field.key, it.key) == group }
                if (members.isEmpty()) return@forEach
                if (!first) HorizontalDivider(color = Palette.Line)
                first = false
                if (field.key == "protocol") {
                    Text(
                        stringResource(group.label),
                        color = Palette.Mute,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 2.dp),
                    )
                }
                members.forEach { option ->
                    DropdownMenuItem(
                        text = { Text(option.label, color = Palette.Text) },
                        leadingIcon = { Icon(group.icon, null, tint = Palette.Dim) },
                        trailingIcon = if (option.key == selected) {
                            { Icon(Icons.Outlined.Check, null, tint = Palette.AccentText) }
                        } else {
                            null
                        },
                        onClick = {
                            open = false
                            onPick(option.key)
                        },
                    )
                }
            }
        }
    }
}
